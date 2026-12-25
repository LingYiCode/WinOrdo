//! A reverse lookup over the inventory already read by WinOrdo. Matches
//! describe references to a path, never proof of who launched a process.
//! No target file is opened, executed, canonicalized or inspected here.
mod services;

use crate::model::Inventory;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    Service(usize),
    Task(usize),
    Log(usize),
}

impl Source {
    pub fn section(self) -> usize {
        match self {
            Self::Service(_) => 1,
            Self::Task(_) => 2,
            Self::Log(_) => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Match {
    SamePath,
    SameProduct,
    SameFolder,
    AppName,
    FolderName,
    NameOnly,
    DifferentPath,
}

#[derive(Debug, Clone)]
pub struct Hit {
    pub source: Source,
    pub path: String,
    pub relation: Match,
    pub module: bool,
}

#[derive(Debug, Default)]
pub struct Results {
    pub hits: Vec<Hit>,
    pub full_path: bool,
    pub exact: usize,
}

impl Results {
    pub fn running(&self, data: &Inventory, exact: bool) -> Vec<usize> {
        self.hits
            .iter()
            .enumerate()
            .filter_map(|(i, hit)| {
                let Source::Service(row) = hit.source else {
                    return None;
                };
                let active = data.services.get(row)?.state == crate::model::State::Running;
                (active && (!exact || hit.relation == Match::SamePath)).then_some(i)
            })
            .collect()
    }
    pub fn visible(&self, section: usize, exact: bool) -> Vec<usize> {
        self.hits
            .iter()
            .enumerate()
            .filter_map(|(i, h)| {
                ((section == 0 || h.source.section() == section)
                    && (!exact || h.relation == Match::SamePath))
                    .then_some(i)
            })
            .collect()
    }
}

#[derive(Default)]
pub struct Catalog {
    by_name: HashMap<String, Vec<Entry>>,
    services: Vec<services::Candidate>,
    system_root: String,
}

struct Entry {
    source: Source,
    path: String,
    key: Option<String>,
    module: bool,
}

fn unquote(raw: &str) -> &str {
    let raw = raw.trim();
    raw.strip_prefix('"')
        .and_then(|p| p.strip_suffix('"'))
        .unwrap_or(raw)
}

fn local(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() > 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && (b[2] == b'\\' || b[2] == b'/')
        && !path[3..].contains([':', '%', '"', '*', '?', '<', '>', '|'])
        && !path[3..]
            .split(['\\', '/'])
            .any(|v| matches!(v, "" | "." | ".."))
}

fn key(raw: &str, system_root: &str) -> Option<String> {
    let mut path = unquote(raw).replace('/', "\\").to_lowercase();
    for prefix in [r"%systemroot%\", r"%windir%\", r"\systemroot\"] {
        if let Some(rest) = path.strip_prefix(prefix) {
            if system_root.is_empty() {
                return None;
            }
            path = format!(
                r"{}\{}",
                system_root.trim_end_matches('\\').to_lowercase(),
                rest
            );
            break;
        }
    }
    local(&path).then_some(path)
}

/// Accept a local drive path or a filename. Never interpret a command line,
/// remote share or a selected document as an executable to open.
pub fn program(raw: &str) -> Option<&str> {
    lookup_input(raw).filter(|p| !is_shortcut(p))
}

pub fn is_shortcut(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("lnk"))
}

/// A shortcut needs an absolute local name. Its target is inspected only on
/// an explicit drop, selection or submission, never while matching text.
pub fn lookup_input(raw: &str) -> Option<&str> {
    let name = unquote(raw);
    if name.len() > 32768
        || name.chars().any(char::is_control)
        || name.contains(['"', '*', '?', '|', '<', '>'])
    {
        return None;
    }
    if name.contains(['\\', '/', ':']) && !local(name) {
        return None;
    }
    let leaf = name.rsplit(['\\', '/']).next()?;
    let (stem, ext) = leaf.rsplit_once('.')?;
    if stem.trim().is_empty()
        || !(is_shortcut(name) && local(name)
            || matches!(
                ext.to_ascii_lowercase().as_str(),
                "exe" | "dll" | "com" | "cmd" | "bat" | "ps1" | "vbs" | "js" | "msi" | "scr"
            ))
    {
        return None;
    }
    Some(name)
}

impl Catalog {
    /// Resolve the service command with the same parser as the Windows
    /// inventory. Only explicit Exec actions and paths in the log count.
    pub fn build(data: &Inventory, system_root: &str, executable: impl Fn(&str) -> String) -> Self {
        let mut catalog = Self {
            system_root: system_root
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_lowercase(),
            services: Vec::with_capacity(data.services.len()),
            ..Self::default()
        };
        let mut push = |source: Source, path: &str, module: bool| {
            let path = unquote(path);
            let Some(leaf) = path.rsplit(['\\', '/']).next().filter(|n| !n.is_empty()) else {
                return;
            };
            let entry = Entry {
                source,
                path: path.to_owned(),
                key: key(path, system_root),
                module,
            };
            catalog
                .by_name
                .entry(leaf.to_lowercase())
                .or_default()
                .push(entry);
        };
        for (i, s) in data.services.iter().enumerate() {
            let host = executable(&s.command);
            catalog
                .services
                .push(services::Candidate::new(s, &host, &catalog.system_root));
            push(Source::Service(i), &host, false);
            if !s.file.eq_ignore_ascii_case(&host) {
                push(
                    Source::Service(i),
                    &s.file,
                    s.file.to_ascii_lowercase().ends_with(".dll"),
                );
            }
        }
        for (i, t) in data.tasks.iter().enumerate() {
            for a in &t.actions {
                if a.kind == "Exec" {
                    push(Source::Task(i), &a.path, false);
                }
            }
        }
        for (i, e) in data.events.iter().enumerate() {
            if e.task_log
                && matches!(e.event_id, 129 | 200)
                && let Some(path) = &e.image
            {
                push(Source::Log(i), path, false);
            }
        }
        catalog
    }

    pub fn find(&self, raw: &str) -> Option<Results> {
        let query = program(raw)?;
        let leaf = query.rsplit(['\\', '/']).next()?.to_lowercase();
        let wanted = key(query, "");
        let mut out = Results {
            full_path: wanted.is_some(),
            ..Results::default()
        };
        let mut existing = HashMap::<Source, usize>::new();
        for item in self.by_name.get(&leaf).into_iter().flatten() {
            let relation = match (&wanted, &item.key) {
                (Some(a), Some(b)) if a == b => Match::SamePath,
                (Some(_), Some(_)) => Match::DifferentPath,
                _ => Match::NameOnly,
            };
            let hit = Hit {
                source: item.source,
                path: item.path.clone(),
                relation,
                module: item.module,
            };
            if let Some(&row) = existing.get(&item.source) {
                if relation < out.hits[row].relation {
                    out.hits[row] = hit;
                }
            } else {
                existing.insert(item.source, out.hits.len());
                out.hits.push(hit);
            }
        }
        // One row per definition or event record. Two log records from a
        // single run are still two records, not two inferred executions.
        out.hits.sort_by_key(|h| {
            (
                h.relation,
                match h.source {
                    Source::Log(_) => 0,
                    Source::Task(_) => 1,
                    Source::Service(_) => 2,
                },
            )
        });
        out.exact = out
            .hits
            .iter()
            .take_while(|h| h.relation == Match::SamePath)
            .count();
        Some(out)
    }
}
