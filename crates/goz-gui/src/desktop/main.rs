//! PathLens desktop. The embedded page has no external content or file API.
//! Folder reads and queries run on a worker; COM objects stay on the STA thread.
#![windows_subsystem = "windows"]
#[path = "../../../goz-cli/src/client.rs"]
mod client;
#[path = "../pathlens.rs"]
mod pathlens;
#[path = "../../../goz-cli/src/reply.rs"]
mod reply;
mod search;
use search::{Engine, Search};
use serde_json::{Value, json};
use std::{cell::RefCell, path::PathBuf, ptr::null_mut, sync::mpsc};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{
        Foundation::{HWND, RECT},
        System::Com::*,
        UI::Shell::*,
    },
    core::{HSTRING, PCWSTR, PWSTR},
};
use windows_sys::Win32::{System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

thread_local! {static CONTROLLER:RefCell<Option<ICoreWebView2Controller>>=const{RefCell::new(None)};}
type Raw = windows_sys::Win32::Foundation::HWND;
fn resize(hwnd: Raw, c: &ICoreWebView2Controller) {
    // SAFETY: hwnd and controller belong to the current thread.
    unsafe {
        let mut r = RECT::default();
        if windows::Win32::UI::WindowsAndMessaging::GetClientRect(HWND(hwnd), &mut r).is_ok() {
            let _ = c.SetBounds(r);
        }
    }
}
unsafe extern "system" fn proc(hwnd: Raw, msg: u32, w: usize, l: isize) -> isize {
    // SAFETY: called by the window manager with a live HWND.
    unsafe {
        match msg {
            WM_SIZE => {
                CONTROLLER.with(|slot| {
                    if let Some(c) = slot.borrow().as_ref() {
                        resize(hwnd, c)
                    }
                });
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}
fn pick_folder(hwnd: HWND) -> windows::core::Result<PathBuf> {
    // SAFETY: invoked on the initialized UI apartment outside WebView callbacks.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR,
        )?;
        dialog.Show(Some(hwnd))?;
        let path = CoTaskMemPWSTR::from(dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?);
        Ok(PathBuf::from(path.to_string()))
    }
}
fn controller(parent: HWND, profile: PathBuf) -> Result<ICoreWebView2Controller> {
    let (tx, rx) = mpsc::channel();
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                &HSTRING::from(profile.as_os_str()),
                None,
                &handler,
            )
            .map_err(Into::into)
        }),
        Box::new(move |hr, env| {
            hr?;
            let _ = tx.send(env);
            Ok(())
        }),
    )?;
    let env = rx.recv()?.ok_or("WebView2 runtime unavailable")?;
    let (tx, rx) = mpsc::channel();
    CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            env.CreateCoreWebView2Controller(parent, &handler)
                .map_err(Into::into)
        }),
        Box::new(move |hr, c| {
            hr?;
            let _ = tx.send(c);
            Ok(())
        }),
    )?;
    Ok(rx.recv()?.ok_or("Cannot create WebView2 controller")?)
}
fn post(web: &ICoreWebView2, value: Value) {
    unsafe {
        let _ = web.PostWebMessageAsJson(&HSTRING::from(value.to_string()));
    }
}
struct Task {
    folder: PathBuf,
    daemon: bool,
    search: Search,
}
fn worker(rx: mpsc::Receiver<Task>, tx: mpsc::Sender<Value>, hwnd: usize) {
    let mut engine = Engine::new(PathBuf::new(), false);
    while let Ok(mut task) = rx.recv() {
        while let Ok(new) = rx.try_recv() {
            let refresh = task.search.refresh && task.folder == new.folder;
            task = new;
            task.search.refresh |= refresh;
        }
        if engine.folder != task.folder || engine.daemon != task.daemon {
            engine = Engine::new(task.folder, task.daemon)
        }
        let mut out = engine
            .execute(&task.search)
            .unwrap_or_else(|e| json!({"error":e}));
        out["id"] = json!(task.search.id);
        if tx.send(out).is_err() {
            break;
        }
        unsafe {
            PostMessageW(hwnd as Raw, WM_APP + 1, 0, 0);
        }
    }
}
fn main() {
    if let Err(e) = run() {
        let msg = HSTRING::from(e.to_string());
        unsafe {
            MessageBoxW(
                null_mut(),
                msg.as_ptr(),
                windows_sys::w!("PathLens"),
                MB_ICONERROR,
            );
        }
    }
}
fn run() -> Result<()> {
    let mut root = None;
    let mut initial = String::new();
    let mut args = std::env::args_os().skip(1);
    while let Some(k) = args.next() {
        if k == "--root" {
            root = args.next().map(PathBuf::from)
        } else if k == "--query" {
            initial = args
                .next()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        }
    }
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Missing LOCALAPPDATA")?)
        .join("PathLens");
    std::fs::create_dir_all(&base)?;
    let prefs = base.join("preferences.json");
    let settings: Value = std::fs::read(&prefs)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(json!({}));
    let service = root.is_none() && search::available();
    let mut daemon = service && root.is_none();
    let mut folder = root
        .and_then(|path| std::path::absolute(path).ok())
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Documents")
        });
    let (send, requests) = mpsc::channel();
    let (tasks, rx) = mpsc::channel();
    let (tx, answers) = mpsc::channel();
    // SAFETY: single-threaded Win32 message loop. Controller closes before COM shutdown.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let class = windows_sys::w!("PathLens.Desktop");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(std::ptr::null()),
            lpszClassName: class,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let hwnd = CreateWindowExW(
            0,
            class,
            windows_sys::w!("PathLens"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1186,
            831,
            null_mut(),
            null_mut(),
            wc.hInstance,
            null_mut(),
        );
        if hwnd.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        let handle = hwnd as usize;
        let c = controller(HWND(hwnd), base.join("WebView"))?;
        resize(hwnd, &c);
        c.SetIsVisible(true)?;
        CONTROLLER.with(|slot| slot.replace(Some(c.clone())));
        let web = c.CoreWebView2()?;
        let options = web.Settings()?;
        options.SetAreDevToolsEnabled(false)?;
        options.SetIsStatusBarEnabled(false)?;
        options.SetAreDefaultContextMenusEnabled(false)?;
        let mut token = 0;
        let first = std::cell::Cell::new(true);
        web.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    let mut url = PWSTR::null();
                    a.Uri(&mut url)?;
                    let uri = CoTaskMemPWSTR::from(url).to_string();
                    if !first.replace(false)
                        || !(uri == "about:blank" || uri.starts_with("data:text/html"))
                    {
                        a.SetCancel(true)?
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        web.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    let mut raw = PWSTR::null();
                    a.WebMessageAsJson(&mut raw)?;
                    if let Ok(v) =
                        serde_json::from_str::<Value>(&CoTaskMemPWSTR::from(raw).to_string())
                    {
                        let _ = send.send(v);
                        PostMessageW(handle as Raw, WM_APP + 1, 0, 0);
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        std::thread::spawn(move || worker(rx, tx, handle));
        web.NavigateToString(&HSTRING::from(
            include_str!("index.html").replace("/* PATHLENS_UI */", include_str!("ui.js")),
        ))?;
        ShowWindow(hwnd, SW_SHOW);
        let mut msg = MSG::default();
        let mut displayed = Vec::<PathBuf>::new();
        let mut current_id = None;
        let drives: Vec<_> = (b'A'..=b'Z')
            .map(|c| format!("{}:\\", c as char))
            .filter(|d| {
                windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(HSTRING::from(d).as_ptr())
                    == 3
            })
            .collect();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            for v in requests.try_iter() {
                match v["action"].as_str() {
                    Some("start") => post(
                        &web,
                        json!({"start":true,"settings":settings,"query":initial,"daemon":daemon,"service":service,"folder":folder,"drives":drives}),
                    ),
                    Some("browse") => {
                        if let Ok(dir) = pick_folder(HWND(hwnd)) {
                            folder = dir;
                            daemon = false;
                            post(&web, json!({"folder":folder}));
                        }
                    }
                    Some("reveal") if current_id.is_some() && current_id == v["id"].as_u64() => {
                        if let Some(path) =
                            v["index"].as_u64().and_then(|n| displayed.get(n as usize))
                        {
                            if path.is_absolute() && path.exists() {
                                let _ = std::process::Command::new("explorer.exe")
                                    .arg("/select,")
                                    .arg(path)
                                    .spawn();
                            }
                        }
                    }
                    Some("prefs") => {
                        if let Some(obj) = v.get("settings").filter(|o| o.is_object()) {
                            let _ = std::fs::write(&prefs, obj.to_string());
                        }
                    }
                    Some("search") => {
                        daemon = service && v["daemon"] == true;
                        if let Ok(s) = serde_json::from_value::<Search>(v) {
                            if s.offset == 0 {
                                current_id = Some(s.id);
                                displayed.clear();
                            }
                            let _ = tasks.send(Task {
                                folder: folder.clone(),
                                daemon,
                                search: s,
                            });
                        }
                    }
                    _ => {}
                }
            }
            for answer in answers.try_iter() {
                if current_id != answer["id"].as_u64() {
                    continue;
                }
                if let Some(rows) = answer["rows"].as_array() {
                    if answer["offset"].as_u64() != Some(displayed.len() as u64) {
                        continue;
                    }
                    for row in rows {
                        displayed.push(
                            PathBuf::from(row[1].as_str().unwrap_or_default())
                                .join(row[0].as_str().unwrap_or_default()),
                        );
                    }
                }
                post(&web, answer);
            }
        }
        CONTROLLER.with(|slot| slot.take());
        c.Close()?;
        drop(options);
        drop(web);
        drop(c);
        CoUninitialize();
    }
    Ok(())
}
