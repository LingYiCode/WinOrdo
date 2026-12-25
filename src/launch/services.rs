//! Service associations are separate from direct executable references.
//! A service can install a different binary, run from ProgramData, be
//! disabled, or have no readable configuration. Never match on arguments,
//! descriptions, parent PIDs or publisher alone.
use super::{Catalog, Hit, Match, Results, Source, key, program, unquote};
use crate::model::{Origin, Service};

pub(super) struct Candidate {
    path: String,
    key: Option<String>,
    names: [String; 3],
    folder: String,
    company: String,
    product: String,
    windows: bool,
}

impl Candidate {
    pub(super) fn new(s: &Service, host: &str, system_root: &str) -> Self {
        let path = unquote(if s.file.is_empty() { host } else { &s.file });
        let key = key(path, system_root);
        let folder = key
            .as_deref()
            .and_then(|p| install_root(p, system_root))
            .map(folder_id)
            .unwrap_or_default();
        Self {
            path: path.to_owned(),
            key,
            names: [fold(&s.name), fold(&s.display), fold(stem(path))],
            folder,
            company: fold(&s.vendor),
            product: fold(&s.product),
            windows: s.origin == Origin::Windows,
        }
    }

    fn by_name(&self, id: &str, same_company: bool) -> Option<Match> {
        let [name, display, image] = &self.names;
        let label = role_match(id, name) || role_match(id, display);
        let binary = role_match(id, image);
        let folder = role_match(id, &self.folder);
        // A short acronym needs independent evidence from the SCM entry
        // and file, or a matching publisher.
        if id.is_ascii() && id.len() < 5 && !(same_company || label && (binary || folder)) {
            return None;
        }
        if label || binary {
            Some(Match::AppName)
        } else if folder {
            Some(Match::FolderName)
        } else {
            None
        }
    }
}

fn stem(path: &str) -> &str {
    let leaf = path.rsplit(['\\', '/']).next().unwrap_or_default();
    leaf.rsplit_once('.').map_or(leaf, |(stem, _)| stem)
}

fn fold(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn distinctive(id: &str) -> bool {
    id.chars().count() >= 2
        && id.chars().any(char::is_alphabetic)
        && !matches!(
            id,
            "application"
                | "client"
                | "server"
                | "service"
                | "services"
                | "system"
                | "update"
                | "updater"
                | "helper"
                | "agent"
                | "monitor"
                | "manager"
                | "desktop"
                | "installer"
                | "setup"
                | "uninstall"
                | "launcher"
                | "start"
                | "program"
                | "browser"
                | "runtime"
                | "daemon"
                | "app"
                | "gui"
                | "tray"
                | "svc"
                | "host"
                | "sync"
                | "core"
                | "node"
                | "cmd"
                | "java"
                | "pwsh"
                | "main"
                | "test"
                | "tool"
                | "driver"
                | "engine"
                | "python"
                | "pythonw"
                | "electron"
                | "dotnet"
                | "javaw"
                | "svchost"
                | "explorer"
                | "rundll32"
                | "powershell"
                | "wscript"
                | "cscript"
                | "msiexec"
                | "windows"
                | "microsoft"
                | "microsoftwindowsoperatingsystem"
                | "microsoftwindows操作系统"
                | "操作系统"
                | "应用程序"
                | "客户端"
                | "服务"
                | "更新程序"
        )
}

/// Only allow a complete identifier followed by a known role. A bare prefix
/// would incorrectly group e.g. "Widget" with "Widget Studio".
fn role_match(id: &str, value: &str) -> bool {
    let Some(role) = value.strip_prefix(id) else {
        return false;
    };
    role.is_empty()
        || matches!(
            role.trim_end_matches(|ch: char| ch.is_ascii_digit()),
            "service"
                | "services"
                | "svc"
                | "daemon"
                | "agent"
                | "agentservice"
                | "updater"
                | "update"
                | "updateservice"
                | "updaterservice"
                | "updatesvc"
                | "helper"
                | "helperservice"
                | "watchdog"
                | "watchdogservice"
                | "maintenanceservice"
                | "elevationservice"
                | "backgroundservice"
                | "clientservice"
                | "supportservice"
                | "syncservice"
                | "securityservice"
                | "installservice"
                | "scheduler"
                | "core"
                | "coreservice"
                | "systemservice"
                | "broker"
                | "brokerservice"
                | "服务"
                | "后台服务"
                | "更新服务"
                | "升级服务"
                | "辅助服务"
        )
}

fn within(file: &str, directory: &str) -> bool {
    !directory.is_empty()
        && file
            .strip_prefix(directory)
            .is_some_and(|rest| rest.starts_with('\\'))
}

fn folder_id(dir: &str) -> String {
    fold(dir.rsplit('\\').next().unwrap_or_default())
}

/// A vendor directory can contain unrelated sibling products. Only include
/// arbitrary subtrees of an identified product folder.
fn in_installation(dir: &str, file: &str, product_folder: bool) -> bool {
    let Some(relative) = file.strip_prefix(dir).and_then(|s| s.strip_prefix('\\')) else {
        return false;
    };
    let Some((first, _)) = relative.split_once('\\') else {
        return true;
    };
    product_folder
        || matches!(
            first,
            "bin"
                | "bin32"
                | "bin64"
                | "x86"
                | "x64"
                | "win32"
                | "win64"
                | "service"
                | "services"
                | "svc"
                | "server"
                | "helpers"
                | "support"
                | "workers"
                | "update"
                | "updater"
                | "resources"
                | "modules"
                | "daemon"
                | "shared"
        )
}

/// Avoid treating shared OS, user and software collection folders as a single
/// installation. Only peel conventional executable subfolders, never a vendor
/// or product name. All inputs here have already passed local path validation.
fn install_root<'a>(file: &'a str, system_root: &str) -> Option<&'a str> {
    if within(file, system_root) || file[3..].starts_with("windows\\") {
        return None;
    }
    let (mut dir, _) = file.rsplit_once('\\')?;
    loop {
        let (parent, leaf) = dir.rsplit_once('\\')?;
        if matches!(
            leaf,
            "bin" | "bin32" | "bin64" | "x86" | "x64" | "win32" | "win64" | "application"
        ) || (leaf.contains('.')
            && leaf
                .trim_start_matches("app-")
                .trim_start_matches('v')
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.'))
        {
            dir = parent;
            continue;
        }
        if parent.ends_with(r"\users")
            || matches!(
                leaf,
                "program files"
                    | "program files (x86)"
                    | "programdata"
                    | "common files"
                    | "windowsapps"
                    | "windows"
                    | "system32"
                    | "syswow64"
                    | "users"
                    | "public"
                    | "appdata"
                    | "local"
                    | "locallow"
                    | "roaming"
                    | "desktop"
                    | "downloads"
                    | "temp"
                    | "tmp"
                    | "documents"
                    | "onedrive"
                    | "apps"
                    | "programs"
                    | "tools"
                    | "portable"
                    | "software"
                    | "games"
                    | "shared"
                    | "common"
                    | "microsoft"
                    | "google"
                    | "adobe"
                    | "桌面"
                    | "下载"
                    | "文档"
                    | "软件"
                    | "工具"
            )
        {
            return None;
        }
        return Some(dir);
    }
}

impl Catalog {
    /// Extend the strict references with one best explanation per service.
    /// Task and log matching stays exact or filename-based. Product and vendor
    /// come from an explicitly selected file, not from the shortcut label.
    pub fn find_app(&self, raw: &str, product: &str, company: &str) -> Option<Results> {
        let mut out = self.find(raw)?;
        let path = program(raw)?;
        if !path.to_ascii_lowercase().ends_with(".exe") {
            return Some(out);
        }
        let wanted = key(path, "");
        let folder = wanted
            .as_deref()
            .and_then(|f| install_root(f, &self.system_root));
        let company = fold(company);
        let product = fold(product);
        let file_id = fold(stem(path));
        let directory_id = folder.map(folder_id).unwrap_or_default();
        let directory_identifies_app = distinctive(&directory_id)
            && [&file_id, &product].into_iter().any(|id| {
                id.strip_prefix(&directory_id).is_some_and(|suffix| {
                    matches!(
                        suffix,
                        "" | "desktop" | "launcher" | "client" | "app" | "tray" | "gui"
                    )
                })
            });
        let ids = [
            distinctive(&file_id).then_some(file_id.as_str()),
            distinctive(&product).then_some(product.as_str()),
            directory_identifies_app.then_some(directory_id.as_str()),
        ];
        let mut by_service = vec![None; self.services.len()];
        for (index, hit) in out.hits.iter().enumerate() {
            if let Source::Service(i) = hit.source {
                by_service[i] = Some(index);
            }
        }
        for (i, candidate) in self.services.iter().enumerate() {
            let prior = by_service[i];
            if candidate.windows || prior.is_some_and(|n| out.hits[n].relation == Match::SamePath) {
                continue;
            }
            let same_company = !company.is_empty() && company == candidate.company;
            let compatible = company.is_empty() || candidate.company.is_empty() || same_company;
            let installed_here = folder
                .zip(candidate.key.as_deref())
                .is_some_and(|(dir, file)| in_installation(dir, file, directory_identifies_app));
            if prior.is_some() && !installed_here {
                // Keep a second copy of the same executable under "other
                // paths", even if it reports the same product.
                continue;
            }
            let relation = if ids[1].is_some()
                && compatible
                && product == candidate.product
                && (same_company || !product.is_ascii() || product.len() >= 5)
            {
                Match::SameProduct
            } else if installed_here {
                Match::SameFolder
            } else if compatible
                && let Some(reason) = ids
                    .iter()
                    .flatten()
                    .filter_map(|id| candidate.by_name(id, same_company))
                    .min()
            {
                reason
            } else {
                continue;
            };
            let hit = Hit {
                source: Source::Service(i),
                path: candidate.path.clone(),
                relation,
                module: candidate.path.to_ascii_lowercase().ends_with(".dll"),
            };
            if let Some(n) = prior {
                out.hits[n] = hit;
            } else {
                out.hits.push(hit);
            }
        }
        out.hits.sort_by_key(|hit| hit.relation);
        Some(out)
    }
}

impl Results {
    /// Keep ambiguous filename collisions out of an application's service
    /// count. A user who supplied only a filename can still review them.
    pub fn app_section(&self, hit: &Hit) -> usize {
        match hit.source {
            Source::Service(_)
                if self.full_path
                    && matches!(hit.relation, Match::NameOnly | Match::DifferentPath) =>
            {
                1
            }
            Source::Service(_) => 0,
            other => other.section(),
        }
    }
}
