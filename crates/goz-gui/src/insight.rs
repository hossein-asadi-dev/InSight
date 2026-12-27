//! The editable subset of the search language. Leave advanced goz expressions alone.
#[derive(Debug, Default, PartialEq, Eq, Clone)]
pub(crate) struct Pattern {
    pub folder: String,
    pub name: String,
    pub extension: String,
    pub deep: bool,
}

impl Pattern {
    pub fn parse(text: &str) -> Option<Self> {
        if text.contains([':', '"', '|', '!', '<', '>', '/', '\t', '\n', ' '])
            || text.starts_with('\\')
        {
            return None;
        }
        let (folder, file) = text.rsplit_once('\\').unwrap_or(("", text));
        let deep = folder.ends_with(r"\**");
        let folder = folder.strip_suffix(r"\**").unwrap_or(folder);
        if (!folder.is_empty() && folder.split('\\').any(|p| p.is_empty() || p.contains("**")))
            || file.contains("**")
            || (!folder.is_empty() && file.is_empty())
        {
            return None;
        }
        let (name, extension) = file.rsplit_once('.').unwrap_or((file, ""));
        if file.ends_with('.') || file.starts_with('.') {
            return None;
        }
        Some(Self {
            folder: folder.into(),
            name: name.into(),
            extension: extension.into(),
            deep,
        })
    }

    pub fn text(&self) -> String {
        let mut s = String::new();
        if !self.folder.is_empty() {
            s.push_str(&self.folder);
            s.push('\\');
            if self.deep {
                s.push_str("**\\");
            }
        }
        if self.name.is_empty() && (!s.is_empty() || !self.extension.is_empty()) {
            s.push('*')
        } else {
            s.push_str(&self.name)
        }
        if !self.extension.is_empty() {
            s.push('.');
            s.push_str(&self.extension);
        }
        s
    }
}

// Encode punctuation so goz's lexer cannot interpret it as a query operator.
fn segment(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '*' => out.push_str(r"[^\\]*"),
            '?' => out.push_str(r"[^\\]"),
            c if c.is_ascii_punctuation() => write!(out, r"\x{:02x}", c as u32).unwrap(),
            c => out.push(c),
        }
    }
    out
}

pub fn translate(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains('\\') || !text.contains(['*', '?']) {
        return text.into();
    }
    let Some(p) = Pattern::parse(text) else {
        return text.into();
    };
    let path = p
        .folder
        .split('\\')
        .map(segment)
        .collect::<Vec<_>>()
        .join(r"\\");
    let canonical = p.text();
    let file = segment(canonical.rsplit('\\').next().unwrap());
    // A component boundary before the folder, no separator inside a file name.
    let middle = if p.deep { r"(?:[^\\]+\\)*" } else { "" };
    format!(r"file: path:regex:\\{path}\\{middle}{file}$").into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn path_boundaries() {
        for (q, yes, no) in [
            (
                r"abc\*.pdf",
                r"D:\Folder\abc\report.pdf",
                r"D:\abc\sub\test.pdf",
            ),
            (r"abc\*.pdf", r"D:\abc\a.pdf", r"D:\xyzabc\a.pdf"),
            (r"abc\**\*.pdf", r"C:\abc\a\b\foo.pdf", r"C:\abc\a.pdfx"),
            (r"abc\**\*.pdf", r"C:\abc\a.pdf", r"C:\abc2\a.pdf"),
            (r"abc\*\*.pdf", r"C:\abc\a\b.pdf", r"C:\abc\a\b\c.pdf"),
            (r"abc*\a?.pdf", r"C:\abc2\a1.pdf", r"C:\abc2\a12.pdf"),
            (r"a.b\*.pdf", r"C:\a.b\a.pdf", r"C:\axb\a.pdf"),
        ] {
            assert_eq!(Pattern::parse(q).unwrap().text(), q);
            let translated = translate(q);
            goz_core::query::parse_query(&translated).unwrap();
            let re =
                regex::Regex::new(translated.strip_prefix("file: path:regex:").unwrap()).unwrap();
            assert!(re.is_match(yes), "{q}");
            assert!(!re.is_match(no), "{q}");
        }
    }
    #[test]
    fn search_index() {
        use goz_core::index::{FrnMap, NTFS_ROOT_FRN, VolumeIndex};
        use goz_core::query::{parse_query, run_query};
        use goz_core::types::{Frn, SortSpec};
        use goz_core::usn::record::{
            FILE_ATTRIBUTE_DIRECTORY, ParsedUsnRecord, USN_REASON_FILE_CREATE,
        };
        let mut idx = VolumeIndex::new(NTFS_ROOT_FRN, FrnMap::sparse());
        let id = |n: u64| Frn(n | (1u64 << 48));
        for (n, parent, name, dir) in [
            (100, NTFS_ROOT_FRN, "abc", true),
            (101, id(100), "sub", true),
            (102, id(100), "Report.PDF", false),
            (103, id(101), "Draft.pdf", false),
            (104, NTFS_ROOT_FRN, "abc-old", true),
            (105, id(104), "backup.pdf", false),
            (106, id(100), "fake.pdf", true),
            (107, id(100), "note.txt", false),
        ] {
            idx.insert_enum(&ParsedUsnRecord {
                major_version: 2,
                frn: id(n),
                parent_frn: parent,
                usn: 0,
                timestamp_ft: 0,
                reason: USN_REASON_FILE_CREATE,
                attributes: if dir { FILE_ATTRIBUTE_DIRECTORY } else { 0 },
                name: name.as_bytes().to_vec(),
                name_lossy: false,
            });
        }
        let count = |q: &str| {
            let parsed = parse_query(&translate(q)).unwrap();
            run_query(&idx, r"C:\", &parsed, None, SortSpec::default(), 0, None)
                .hits
                .len()
        };
        assert_eq!(count(r"abc\*.pdf"), 1);
        assert_eq!(count(r"abc\**\*.pdf"), 2);
        assert_eq!(count(r"abc\*\*.pdf"), 1);
        assert_eq!(count(r"abc*\*.pdf"), 2);
        assert_eq!(count(r"abc\**\Dra??.pdf"), 1);
        assert_eq!(count(r"abc\**\raft.pdf"), 0);
    }
    #[test]
    fn preserve_native_queries() {
        for q in [
            "abc*.pdf",
            r"C:\abc\*.pdf",
            r"abc\*.pdf size:>1mb",
            r"regex:\d*",
            r"\\host\*.pdf",
            "abc",
        ] {
            assert_eq!(translate(q), q)
        }
    }
}
