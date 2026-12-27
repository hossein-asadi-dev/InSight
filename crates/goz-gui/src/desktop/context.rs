//! Native Explorer verbs. Only the UI thread owns the Shell objects and popup.
use super::{Raw, Result};
use std::{cell::RefCell, path::Path};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::Com::{CLSCTX_ALL, CoCreateInstance},
        UI::{
            Shell::*,
            WindowsAndMessaging::{CreatePopupMenu, DestroyMenu, HMENU},
        },
    },
    core::{HSTRING, Interface, PCSTR, PCWSTR, PSTR},
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

thread_local! {
    static ACTIVE: RefCell<Option<IContextMenu>> = const { RefCell::new(None) };
}

// Called only with the original window procedure parameters during TrackPopupMenuEx.
pub(super) unsafe fn forward(msg: u32, w: usize, l: isize) -> Option<isize> {
    if !matches!(
        msg,
        WM_INITMENUPOPUP | WM_MENUCHAR | WM_DRAWITEM | WM_MEASUREITEM
    ) || (matches!(msg, WM_DRAWITEM | WM_MEASUREITEM) && (w != 0 || l == 0))
    {
        return None;
    }
    let menu = ACTIVE.with(|m| m.borrow().clone())?;
    // SAFETY: user32's menu parameters are valid for this synchronous dispatch.
    unsafe {
        if let Ok(handler) = menu.cast::<IContextMenu3>() {
            let mut answer = LRESULT(0);
            handler
                .HandleMenuMsg2(msg, WPARAM(w), LPARAM(l), Some(&mut answer))
                .ok()?;
            return Some(answer.0);
        }
        let handler = menu.cast::<IContextMenu2>().ok()?;
        handler.HandleMenuMsg(msg, WPARAM(w), LPARAM(l)).ok()?;
        Some(0)
    }
}

struct Popup(HMENU);
impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: this wrapper owns the root menu and its attached submenus.
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

pub(super) enum Outcome {
    Cancel,
    Rename,
    Invoked,
    Changed,
}

fn item(path: &Path) -> Result<IShellItem> {
    if !path.is_absolute() || !path.try_exists()? {
        return Err("Item is no longer available".into());
    }
    // SAFETY: an absolute path from the current Rust result set, on the UI STA.
    Ok(unsafe { SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)? })
}

pub(super) fn show(
    hwnd: Raw,
    path: &Path,
    point: Option<(i32, i32)>,
    extended: bool,
) -> Result<Outcome> {
    let target = item(path)?;
    // SAFETY: the owner and Shell objects live throughout tracking and invocation.
    unsafe {
        let menu: IContextMenu = target.BindToHandler(None, &BHID_SFUIObject)?;
        let popup = Popup(CreatePopupMenu()?);
        let flags = CMF_CANRENAME | if extended { CMF_EXTENDEDVERBS } else { 0 };
        let hr = menu.QueryContextMenu(popup.0, 0, 1, 0x7fff, flags);
        hr.ok()?;
        let mut pt = windows_sys::Win32::Foundation::POINT::default();
        if let Some((x, y)) = point {
            pt.x = x;
            pt.y = y;
            windows_sys::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut pt);
        } else if GetCursorPos(&mut pt) == 0 {
            return Err("Cursor unavailable".into());
        }
        ACTIVE.with(|m| m.replace(Some(menu.clone())));
        let id = TrackPopupMenuEx(
            popup.0.0,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            hwnd,
            std::ptr::null(),
        );
        ACTIVE.with(|m| m.take());
        if id <= 0 || id > (hr.0 & 0xffff) {
            return Ok(Outcome::Cancel);
        }
        let offset = (id - 1) as usize;
        let mut buf = [0u16; 260];
        let mut changes_folder = false;
        if menu
            .GetCommandString(
                offset,
                GCS_VERBW,
                None,
                PSTR(buf.as_mut_ptr().cast()),
                buf.len() as u32,
            )
            .is_ok()
        {
            let verb = String::from_utf16_lossy(buf.split(|c| *c == 0).next().unwrap_or_default());
            changes_folder = ["delete", "paste", "pastelink", "link"]
                .iter()
                .any(|v| verb.eq_ignore_ascii_case(v));
            if verb.eq_ignore_ascii_case("rename") {
                return Ok(Outcome::Rename);
            }
        }
        let info = CMINVOKECOMMANDINFOEX {
            cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            hwnd: HWND(hwnd),
            fMask: SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE,
            lpVerb: PCSTR(std::ptr::without_provenance(offset)),
            lpVerbW: PCWSTR(std::ptr::without_provenance(offset)),
            nShow: SW_SHOWNORMAL,
            ptInvoke: POINT { x: pt.x, y: pt.y },
            ..Default::default()
        };
        menu.InvokeCommand((&raw const info).cast())?;
        Ok(if changes_folder || !path.exists() {
            Outcome::Changed
        } else {
            Outcome::Invoked
        })
    }
}

fn check_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.ends_with([' ', '.'])
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
    {
        return Err("Enter a valid file name".into());
    }
    Ok(())
}

pub(super) fn rename(hwnd: Raw, path: &Path, name: &str) -> Result<()> {
    check_name(name)?;
    let source = item(path)?;
    // SAFETY: the operation and its source stay on the owning STA. Windows
    // handles collision prompts and any filesystem permission errors.
    unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        op.SetOwnerWindow(HWND(hwnd))?;
        op.RenameItem(&source, &HSTRING::from(name), None)?;
        op.PerformOperations()?;
        if op.GetAnyOperationsAborted()?.as_bool() {
            return Err("Rename cancelled".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::check_name;

    #[test]
    fn rename_accepts_only_a_single_name() {
        for invalid in [
            "", ".", "..", "a.", "a ", "a/b", r"..\x", "c:x", "a\0b", "a*b",
        ] {
            assert!(check_name(invalid).is_err(), "{invalid:?}");
        }
        for valid in ["folder 1", ".gitignore", "سند.pdf", "résumé (1).txt"] {
            assert!(check_name(valid).is_ok(), "{valid:?}");
        }
    }
}
