//! InSight desktop. The embedded page has no external content or file API.
//! Folder reads and queries run on a worker; COM objects stay on the STA thread.
#![windows_subsystem = "windows"]
#[path = "../../../goz-cli/src/client.rs"]
mod client;
mod context;
#[path = "../insight.rs"]
mod insight;
#[path = "../../../goz-cli/src/reply.rs"]
mod reply;
mod search;
mod tray;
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
const DRIVES_CHANGED: u32 = WM_APP + 2;
const INDEX_CHANGED: u32 = WM_APP + 3;
const WATCH_LOST: u32 = WM_APP + 4;

fn watch_index(handle: usize) {
    // A disconnected service can be restarted without restarting InSight.
    loop {
        let _ = client::Client::watch(|| unsafe {
            PostMessageW(handle as Raw, INDEX_CHANGED, 0, 0);
        });
        unsafe {
            PostMessageW(handle as Raw, WATCH_LOST, 0, 0);
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
}

fn title_theme(hwnd: Raw, theme: Option<&str>) {
    use windows_sys::Win32::Graphics::Dwm::*;
    // WebView's --side and --ink as Windows COLORREF (BGR). Windows 10
    // can still use immersive dark mode when custom colors aren't supported.
    let (dark, bg, fg): (u32, u32, u32) = match theme {
        Some("Paper") => (0, 0xeef3f3, 0x2a2d24),
        Some("Arctic") => (0, 0xfaf6f2, 0x3d2a17),
        _ => (1, 0x171513, 0xedf1f2),
    };
    for (attr, value) in [
        (DWMWA_USE_IMMERSIVE_DARK_MODE, dark),
        (DWMWA_CAPTION_COLOR, bg),
        (DWMWA_TEXT_COLOR, fg),
    ] {
        // SAFETY: all three attributes expect a four-byte BOOL or COLORREF.
        unsafe {
            DwmSetWindowAttribute(hwnd, attr as u32, (&value as *const u32).cast(), 4);
        }
    }
}

fn drives(indexed: &[String]) -> Vec<Value> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    let mask = unsafe { GetLogicalDrives() };
    (b'A'..=b'Z')
        .filter(|letter| mask & (1u32 << (letter - b'A')) != 0)
        .map(|letter| {
            let root = format!("{}:\\", letter as char);
            let kind = match unsafe { GetDriveTypeW(HSTRING::from(&root).as_ptr()) } {
                2 => "Removable",
                3 => "Local disk",
                4 => "Network",
                5 => "Optical",
                6 => "RAM disk",
                _ => "Drive",
            };
            let available = indexed.iter().any(|d| d.eq_ignore_ascii_case(&root));
            json!({"root":root,"kind":kind,"indexed":available})
        })
        .collect()
}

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
        if tray::handle(hwnd, msg, w, l) {
            return 0;
        }
        if let Some(result) = context::forward(msg, w, l) {
            return result;
        }
        match msg {
            // Supply a large shell icon without adding a small caption icon.
            WM_GETICON if w == ICON_BIG as usize => {
                LoadIconW(GetModuleHandleW(std::ptr::null()), 1 as *const u16) as isize
            }
            WM_DEVICECHANGE => {
                PostMessageW(hwnd, DRIVES_CHANGED, 0, 0);
                DefWindowProcW(hwnd, msg, w, l)
            }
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
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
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
        engine.cancelled = task.cancelled;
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
                windows_sys::w!("InSight"),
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
    // Starting the app again should bring back its hidden window. Explicit
    // folder and query launches still get their own window.
    let primary = root.is_none() && initial.is_empty();
    let class = if primary {
        windows_sys::w!("InSight.Desktop.Main")
    } else {
        windows_sys::w!("InSight.Desktop")
    };
    if primary {
        // SAFETY: class name is static, and no data crosses the process boundary.
        unsafe {
            let previous = FindWindowW(class, std::ptr::null());
            if !previous.is_null() && PostMessageW(previous, tray::RESTORE, 0, 0) != 0 {
                return Ok(());
            }
        }
    }
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Missing LOCALAPPDATA")?)
        .join("InSight");
    std::fs::create_dir_all(&base)?;
    let prefs = base.join("preferences.json");
    // Only migrate preferences. Do not copy the WebView cache or overwrite an existing profile.
    if !prefs.exists() {
        let old = base.with_file_name("PathLens").join("preferences.json");
        if let Ok(bytes) = std::fs::read(old)
            && serde_json::from_slice::<Value>(&bytes).is_ok_and(|v| v.is_object())
            && let Ok(mut file) = std::fs::File::create_new(&prefs)
        {
            use std::io::Write;
            file.write_all(&bytes)?;
        }
    }
    let settings: Value = std::fs::read(&prefs)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(json!({}));
    let mounts = search::mounts();
    let service = mounts.is_some();
    let indexed = mounts.unwrap_or_default();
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
            WS_EX_DLGMODALFRAME,
            class,
            windows_sys::w!("InSight — Every File in Sight"),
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
        if service {
            std::thread::spawn(move || watch_index(handle));
        }
        web.NavigateToString(&HSTRING::from(
            include_str!("index.html").replace("/* INSIGHT_UI */", include_str!("ui.js")),
        ))?;
        title_theme(hwnd, settings["theme"].as_str());
        tray::install(hwnd);
        ShowWindow(hwnd, SW_SHOW);
        let mut msg = MSG::default();
        let mut displayed = Vec::<PathBuf>::new();
        let mut current_id = None;
        let mut rename_target = None;
        let mut disks = drives(&indexed);
        let mut scan = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut watching = false;
        let mut last_root = None;
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if msg.message == INDEX_CHANGED || msg.message == WATCH_LOST {
                watching = msg.message == INDEX_CHANGED;
                post(&web, json!({"live":watching}));
            }
            if msg.message == DRIVES_CHANGED || msg.message == WM_SETFOCUS {
                let fresh = drives(&indexed);
                if fresh != disks {
                    disks = fresh;
                    post(&web, json!({"drives":disks}));
                }
            }
            for v in requests.try_iter() {
                match v["action"].as_str() {
                    Some("start") => post(
                        &web,
                        json!({"start":true,"watching":watching,"settings":settings,"query":initial,"daemon":daemon,"service":service,"folder":folder,"drives":disks}),
                    ),
                    Some("browse") => {
                        if let Ok(dir) = pick_folder(HWND(hwnd)) {
                            folder = dir;
                            daemon = false;
                            post(&web, json!({"folder":folder}));
                        }
                    }
                    Some("context") => {
                        rename_target = None;
                        let path = v["index"]
                            .as_u64()
                            .and_then(|n| displayed.get(n as usize))
                            .filter(|p| {
                                current_id.is_some()
                                    && current_id == v["id"].as_u64()
                                    && p.file_name().and_then(|s| s.to_str()) == v["name"].as_str()
                                    && p.parent() == v["parent"].as_str().map(std::path::Path::new)
                            });
                        let point = serde_json::from_value(v["point"].clone()).ok();
                        let result = path
                            .ok_or_else(|| -> Box<dyn std::error::Error> {
                                "The results changed. Try again.".into()
                            })
                            .and_then(|p| context::show(hwnd, p, point, v["extended"] == true));
                        let reply = match result {
                            Ok(context::Outcome::Cancel) => json!({"menu":"cancel"}),
                            Ok(context::Outcome::Rename) => {
                                rename_target = path.cloned();
                                json!({"menu":"rename","name":v["name"],"index":v["index"]})
                            }
                            Ok(context::Outcome::Invoked) => json!({"menu":"done"}),
                            Ok(context::Outcome::Changed) => json!({"menu":"changed"}),
                            Err(e) => json!({"menu":"error","message":e.to_string()}),
                        };
                        post(&web, reply);
                    }
                    Some("rename") => {
                        if let Some(path) = rename_target.take() {
                            if let Some(name) = v["name"].as_str() {
                                match context::rename(hwnd, &path, name) {
                                    Ok(()) => post(&web, json!({"menu":"changed"})),
                                    Err(e) => {
                                        post(&web, json!({"menu":"error","message":e.to_string()}))
                                    }
                                }
                            }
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
                            title_theme(hwnd, obj["theme"].as_str());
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
                            let target =
                                if s.scope.is_empty() || folder == std::path::Path::new(&s.scope) {
                                    folder.clone()
                                } else if disks.iter().any(|d| d["root"] == s.scope) {
                                    PathBuf::from(&s.scope)
                                } else {
                                    post(&web, json!({"id":s.id,"error":"Drive disconnected"}));
                                    continue;
                                };
                            let key = (target.clone(), daemon);
                            if last_root.as_ref() != Some(&key) {
                                scan.store(true, std::sync::atomic::Ordering::Relaxed);
                                scan =
                                    std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                                last_root = Some(key);
                            }
                            let _ = tasks.send(Task {
                                cancelled: scan.clone(),
                                folder: target,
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
