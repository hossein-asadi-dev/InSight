//! Native controls for the simple path search. Advanced expressions stay editable as text.
use super::App;
use crate::dialog::{Class, Template, apply_theme, center_on_owner, common};
use crate::pathlens::Pattern;
use crate::win::{self, combo, dlg};
use std::cell::{Cell, RefCell};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const FIELDS: [&str; 3] = ["Folder", "Name", "Extension"];
const OPS: [&str; 5] = ["is", "starts with", "ends with", "contains", "pattern"];
fn split(v: &str) -> (usize, &str) {
    let core = v.trim_matches('*');
    if v.contains('?') || core.contains('*') || v.contains("**") {
        return (4, v);
    }
    if core.is_empty() {
        return (0, "");
    }
    (
        (v.ends_with('*') as usize) + 2 * (v.starts_with('*') as usize),
        core,
    )
}
fn compose(op: i32, v: &str) -> String {
    if v.is_empty() {
        return String::new();
    }
    match op {
        1 => format!("{v}*"),
        2 => format!("*{v}"),
        3 => format!("*{v}*"),
        _ => v.to_owned(),
    }
}
fn label(p: &Pattern) -> String {
    let mut parts = Vec::new();
    for (field, v) in FIELDS.iter().zip([&p.folder, &p.name, &p.extension]) {
        let (op, value) = split(v);
        if !value.is_empty() {
            let op = if *field == "Name" && p.folder.is_empty() && p.extension.is_empty() && op == 0
            {
                "contains"
            } else {
                OPS[op]
            };
            parts.push(format!("{field} {op} {value}"));
        }
    }
    if !p.folder.is_empty() {
        parts.push(
            if p.deep {
                "Include subfolders"
            } else {
                "Direct only"
            }
            .into(),
        )
    }
    if parts.is_empty() {
        "+  Add filters".into()
    } else {
        format!("Edit filters    ·    {}", parts.join("    ·    ")).replace('&', "&&")
    }
}
impl App {
    pub(super) fn refresh_visual(&self) {
        let p = Pattern::parse(&win::text(self.edit));
        win::enable(self.visual, p.is_some());
        win::set_text(
            self.visual,
            &p.as_ref()
                .map(label)
                .unwrap_or_else(|| "Advanced search   ·   Edit in search box".into()),
        );
    }
    pub(super) fn edit_visual(&self) {
        let Some(p) = Pattern::parse(&win::text(self.edit)) else {
            return;
        };
        let look = Cell::new(self.dialog_look());
        let result = RefCell::new(None);
        let mut t = Template::new("PathLens · Search filters", 0, 301, 145);
        for (i, name) in FIELDS.iter().enumerate() {
            let y = 10 + i as i16 * 23;
            t.control(Class::Static, name, 0xffff, 0, 0, (10, y + 2, 46, 12))
                .control(
                    Class::Named("ComboBox"),
                    "",
                    101 + i as u16,
                    WS_TABSTOP | CBS_DROPDOWNLIST as u32,
                    0,
                    (59, y, 85, 96),
                )
                .control(
                    Class::Edit,
                    "",
                    111 + i as u16,
                    WS_TABSTOP | ES_AUTOHSCROLL as u32,
                    WS_EX_CLIENTEDGE,
                    (149, y, 141, 15),
                );
        }
        t.control(
            Class::Button,
            "Include subfolders",
            120,
            WS_TABSTOP | BS_AUTOCHECKBOX as u32,
            0,
            (10, 81, 180, 13),
        )
        .control(
            Class::Static,
            "Leave a field blank to remove its filter.",
            121,
            0,
            0,
            (10, 99, 280, 12),
        )
        .control(
            Class::Button,
            "Apply",
            1,
            WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
            0,
            (178, 119, 53, 16),
        )
        .control(
            Class::Button,
            "Cancel",
            2,
            WS_TABSTOP,
            0,
            (237, 119, 53, 16),
        );
        t.show(self.hwnd, &|m| {
            if let Some(v) = common(m, &look) {
                return v;
            }
            let h = m.hwnd;
            match m.id {
                WM_INITDIALOG => {
                    for (i, v) in [&p.folder, &p.name, &p.extension].into_iter().enumerate() {
                        let c = dlg::item(h, 101 + i as u16);
                        for op in OPS {
                            combo::add(c, op);
                        }
                        let (op, value) = split(v);
                        let op = if i == 1
                            && !value.is_empty()
                            && op == 0
                            && p.folder.is_empty()
                            && p.extension.is_empty()
                        {
                            3
                        } else {
                            op
                        };
                        combo::set_cur_sel(c, op as i32);
                        dlg::set_item_text(h, 111 + i as u16, value);
                    }
                    dlg::set_checked(h, 120, p.deep);
                    apply_theme(h, look.get().dark);
                    center_on_owner(h);
                    1
                }
                WM_COMMAND => match win::loword(m.w) {
                    1 => {
                        let field = |i: u16| {
                            compose(
                                combo::cur_sel(dlg::item(h, 101 + i)),
                                dlg::item_text(h, 111 + i).trim(),
                            )
                        };
                        let next = Pattern {
                            folder: field(0),
                            name: field(1),
                            extension: field(2).trim_start_matches('.').into(),
                            deep: dlg::is_checked(h, 120),
                        };
                        let text = next.text();
                        if Pattern::parse(&text).is_none()
                            || next.name.contains('\\')
                            || next.extension.contains(['\\', '.'])
                            || (next.deep && next.folder.is_empty())
                        {
                            dlg::set_item_text(
                                h,
                                121,
                                "Use simple patterns without spaces. Subfolders need a folder.",
                            );
                            return 1;
                        }
                        *result.borrow_mut() = Some(text);
                        dlg::end(h, 1);
                        1
                    }
                    2 => {
                        dlg::end(h, 0);
                        1
                    }
                    _ => 0,
                },
                _ => 0,
            }
        });
        if let Some(text) = result.into_inner() {
            self.set_search_text(&text);
            win::set_focus(self.edit);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filter_roundtrip() {
        for value in ["abc", "abc*", "*abc", "*abc*", "a?c", "a*b"] {
            let (op, v) = split(value);
            assert_eq!(compose(op as i32, v), value);
        }
        assert!(label(&Pattern::parse(r"abc\*.pdf").unwrap()).contains("Folder is abc"));
        assert!(label(&Pattern::parse("abc*.pdf").unwrap()).contains("Name starts with abc"));
    }
}
