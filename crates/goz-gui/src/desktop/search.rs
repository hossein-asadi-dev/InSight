use crate::{
    client::{Client, ClientError},
    pathlens,
};
use goz_core::{
    index::{FrnMap, NTFS_ROOT_FRN, VolumeIndex},
    proto::{QueryRequest, Request},
    query::{parse_query, run_query},
    types::{Frn, SortDir, SortKey, SortSpec},
    usn::record::{FILE_ATTRIBUTE_DIRECTORY, ParsedUsnRecord, USN_REASON_FILE_CREATE},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};

const PAGE: u32 = 256;
const CAP: u64 = 250_000;
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Search {
    pub id: u64,
    pub query: String,
    pub sort: usize,
    pub dir: i32,
    pub offset: u32,
    pub scope: String,
    pub refresh: bool,
}
pub struct Engine {
    pub folder: PathBuf,
    pub daemon: bool,
    local: Option<VolumeIndex>,
    skipped: u64,
    capped: bool,
    pub cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl Engine {
    pub fn new(folder: PathBuf, daemon: bool) -> Self {
        Self {
            folder,
            daemon,
            local: None,
            skipped: 0,
            capped: false,
            cancelled: Default::default(),
        }
    }
    fn scan(&mut self) -> Result<(), String> {
        let mut idx = VolumeIndex::new(NTFS_ROOT_FRN, FrnMap::sparse());
        let mut todo = vec![(self.folder.clone(), NTFS_ROOT_FRN)];
        let mut next = 0u64;
        self.skipped = 0;
        self.capped = false;
        'scan: while let Some((path, parent)) = todo.pop() {
            if self.cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                return Err("Location changed".into());
            }
            let entries = match fs::read_dir(&path) {
                Ok(v) => v,
                Err(e) if path == self.folder => return Err(e.to_string()),
                Err(_) => {
                    self.skipped += 1;
                    continue;
                }
            };
            for entry in entries {
                if self.cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err("Location changed".into());
                }
                if next >= CAP {
                    self.capped = true;
                    break 'scan;
                }
                let Ok(entry) = entry else {
                    self.skipped += 1;
                    continue;
                };
                let Ok(meta) = entry.metadata() else {
                    self.skipped += 1;
                    continue;
                };
                // Never recurse into junctions or symlinks outside the selected tree.
                if meta.file_attributes() & 0x400 != 0 {
                    self.skipped += 1;
                    continue;
                }
                let Ok(name) = entry.file_name().into_string() else {
                    self.skipped += 1;
                    continue;
                };
                next += 1;
                let frn = Frn((1u64 << 48) | (next + 100));
                idx.insert_enum(&ParsedUsnRecord {
                    major_version: 2,
                    frn,
                    parent_frn: parent,
                    usn: 0,
                    timestamp_ft: 0,
                    reason: USN_REASON_FILE_CREATE,
                    attributes: if meta.is_dir() {
                        FILE_ATTRIBUTE_DIRECTORY
                    } else {
                        0
                    },
                    name: name.into_bytes(),
                    name_lossy: false,
                });
                idx.set_stat(frn, meta.len(), meta.last_write_time() as i64);
                if meta.is_dir() {
                    todo.push((entry.path(), frn))
                }
            }
        }
        self.local = Some(idx);
        Ok(())
    }
    pub fn execute(&mut self, s: &Search) -> Result<Value, String> {
        let sort = SortSpec {
            key: match s.sort {
                1 => SortKey::Path,
                2 => SortKey::Size,
                3 => SortKey::DateModified,
                _ => SortKey::Name,
            },
            dir: if s.dir < 0 {
                SortDir::Desc
            } else {
                SortDir::Asc
            },
        };
        let query = pathlens::translate(s.query.trim());
        let mut rows = Vec::new();
        let mut total = 0;
        let mut note = String::new();
        if self.daemon {
            let mut client = Client::connect(false, false).map_err(reason)?;
            let req = QueryRequest {
                query: query.into_owned(),
                scope: (!s.scope.is_empty()).then(|| s.scope.clone()),
                sort,
                offset: s.offset,
                limit: Some(PAGE),
                want_size: true,
                want_mtime: true,
                ..Default::default()
            };
            client
                .query::<ClientError>(req, |p| {
                    total = p.total;
                    if p.volumes_incomplete {
                        note = "Indexing…".into()
                    }
                    for hit in p.items {
                        rows.push(row(
                            Path::new(&hit.path),
                            hit.size,
                            hit.mtime_ft,
                            hit.is_dir,
                        ));
                    }
                    Ok(())
                })
                .map_err(reason)?;
        } else {
            let parsed = parse_query(&query).map_err(|e| e.to_string())?;
            if self.local.is_none() || s.refresh {
                self.local = None;
                self.scan()?
            }
            let mut prefix = self.folder.to_string_lossy().to_string();
            if !prefix.ends_with('\\') {
                prefix.push('\\')
            }
            let out = run_query(
                self.local.as_ref().unwrap(),
                &prefix,
                &parsed,
                None,
                sort,
                s.offset,
                Some(PAGE),
            );
            total = out.total;
            if self.capped {
                note = format!("First {CAP} entries only")
            } else if self.skipped != 0 {
                note = format!("{} skipped", self.skipped)
            }
            for hit in out.hits {
                let path = self.folder.join(goz_core::wtf8::to_string_lossy(&hit.path));
                rows.push(row(&path, hit.size, hit.mtime, hit.is_dir));
            }
        }
        Ok(json!({"rows":rows,"total":total,"note":note,"offset":s.offset}))
    }
}
pub fn mounts() -> Option<Vec<String>> {
    let mut client = Client::connect(false, false).ok()?;
    match client.request(&Request::Status).ok()? {
        goz_core::proto::Response::Status(status) => {
            Some(status.volumes.into_iter().flat_map(|v| v.mounts).collect())
        }
        _ => None,
    }
}
fn reason(e: ClientError) -> String {
    match e {
        ClientError::Protocol(s) | ClientError::Refused(s) => s,
        ClientError::Unreachable => {
            "Index service disconnected. Restart PathLens to use folder mode.".into()
        }
        ClientError::Untrusted => "Cannot verify the index service.".into(),
    }
}
fn row(path: &Path, size: Option<u64>, time: Option<i64>, dir: bool) -> Value {
    json!([
        path.file_name().unwrap_or_default().to_string_lossy(),
        path.parent().unwrap_or(Path::new("")).to_string_lossy(),
        size,
        time.map(|t| t / 10000 - 11644473600000),
        dir
    ])
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_files() {
        let root = std::env::temp_dir().join(format!(
            "pathlens-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        for file in [
            r"abc\Report.PDF",
            r"abc\sub\child.pdf",
            r"abc\sub\more\deep.pdf",
            r"abc-old\backup.pdf",
            r"xyzabc\no.pdf",
            r"abc\notes.txt",
            r"abc-123.pdf",
            r"متن\سند.pdf",
        ] {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"PathLens").unwrap();
        }
        let mut e = Engine::new(root.clone(), false);
        for (q, n) in [
            (r"abc\*.pdf", 1),
            (r"abc\**\*.pdf", 3),
            (r"abc\*\*.pdf", 1),
            (r"abc*\*.pdf", 2),
            ("abc*.pdf", 1),
            (r"متن\*.pdf", 1),
            (r"abc\Repor?.pdf", 1),
        ] {
            let result = e
                .execute(&Search {
                    query: q.into(),
                    ..Default::default()
                })
                .unwrap();
            assert_eq!(result["total"], n, "{q}");
            for r in result["rows"].as_array().unwrap() {
                assert_eq!(r[2], 8);
                assert!(
                    Path::new(r[1].as_str().unwrap())
                        .join(r[0].as_str().unwrap())
                        .is_file()
                );
            }
        }
        fs::rename(root.join(r"abc\Report.PDF"), root.join(r"abc\Report.txt")).unwrap();
        assert_eq!(
            e.execute(&Search {
                query: r"abc\*.pdf".into(),
                refresh: true,
                ..Default::default()
            })
            .unwrap()["total"],
            0
        );
        fs::remove_dir_all(&root).unwrap();
    }
}
