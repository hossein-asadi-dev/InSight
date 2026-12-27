//! One notification icon per desktop window, owned by its UI thread.
use super::Raw;
use std::cell::Cell;
use windows_sys::{
    Win32::{
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    w,
};

const ICON_ID: u32 = 1;
const CALLBACK: u32 = WM_APP + 5;
pub(super) const RESTORE: u32 = WM_APP + 6;
const KEY_SELECT: u32 = NIN_SELECT + 1;
thread_local! { static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) }; }

fn data(hwnd: Raw) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    }
}

pub(super) fn install(hwnd: Raw) -> bool {
    // SAFETY: the icon comes from this executable and is shared for the
    // process lifetime. Shell copies the tooltip and notification data.
    unsafe {
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        let mut d = data(hwnd);
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        d.uCallbackMessage = CALLBACK;
        d.hIcon = LoadImageW(
            GetModuleHandleW(std::ptr::null()),
            1 as *const u16,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_SHARED,
        );
        for (c, v) in d
            .szTip
            .iter_mut()
            .zip("InSight — Every File in Sight".encode_utf16())
        {
            *c = v;
        }
        if d.hIcon.is_null()
            || (Shell_NotifyIconW(NIM_MODIFY, &d) == 0 && Shell_NotifyIconW(NIM_ADD, &d) == 0)
        {
            return false;
        }
        d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        if Shell_NotifyIconW(NIM_SETVERSION, &d) == 0 {
            Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
            return false;
        }
        true
    }
}

fn show(hwnd: Raw) {
    // SAFETY: the owner is the live top-level window receiving this message.
    unsafe {
        ShowWindow(
            hwnd,
            if IsIconic(hwnd) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        SetForegroundWindow(hwnd);
    }
}

fn popup(hwnd: Raw, coords: usize) {
    // SAFETY: TrackPopupMenuEx returns synchronously. All strings are static
    // and the menu is destroyed before executing the selected action.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        AppendMenuW(menu, MF_STRING, 1, w!("Open InSight"));
        SetMenuDefaultItem(menu, 1, 0);
        if IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 {
            AppendMenuW(menu, MF_STRING, 2, w!("Hide window"));
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_STRING, 3, w!("Exit InSight"));
        SetForegroundWindow(hwnd);
        let id = TrackPopupMenuEx(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            coords as i16 as i32,
            (coords >> 16) as i16 as i32,
            hwnd,
            std::ptr::null(),
        );
        DestroyMenu(menu);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        match id {
            1 => show(hwnd),
            2 => {
                ShowWindow(hwnd, SW_HIDE);
            }
            3 => {
                DestroyWindow(hwnd);
            }
            _ => {
                Shell_NotifyIconW(NIM_SETFOCUS, &data(hwnd));
            }
        }
    }
}

pub(super) fn handle(hwnd: Raw, msg: u32, w: usize, l: isize) -> bool {
    // SAFETY: all calls use the live owner from the window procedure.
    unsafe {
        match msg {
            RESTORE => show(hwnd),
            CALLBACK if (l as u32 >> 16) == ICON_ID => match l as u16 as u32 {
                NIN_SELECT | KEY_SELECT => show(hwnd),
                WM_CONTEXTMENU => popup(hwnd, w),
                _ => {}
            },
            // Never strand a hidden window if Explorer is unavailable.
            WM_CLOSE if install(hwnd) => {
                ShowWindow(hwnd, SW_HIDE);
            }
            WM_DESTROY => {
                Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
                return false;
            }
            _ if msg != 0 && msg == TASKBAR_CREATED.get() => {
                if !install(hwnd) && IsWindowVisible(hwnd) == 0 {
                    show(hwnd);
                }
            }
            _ => return false,
        }
    }
    true
}
