use crate::model::{Availability, Origin};
use anyhow::{Result, ensure};
use std::{collections::HashMap, ffi::c_void, mem::size_of, path::Path, ptr::null_mut};
use windows::{
    Win32::{
        Foundation::HWND,
        Security::WinTrust::*,
        Storage::FileSystem::*,
        System::{Environment::ExpandEnvironmentStringsW, Registry::*},
    },
    core::{HSTRING, PCWSTR, w},
};

fn expanded(value: &str) -> String {
    // The scheduler or SCM might run the definition as another user.
    // Expanding that user's folders in our process can invent a missing file.
    let lower = value.to_ascii_lowercase();
    if [
        "%userprofile%",
        "%localappdata%",
        "%appdata%",
        "%temp%",
        "%tmp%",
        "%username%",
        "%homedrive%",
        "%homepath%",
        "%onedrive%",
    ]
    .iter()
    .any(|k| lower.contains(k))
    {
        return value.to_owned();
    }
    expand_for_current_user(value)
}

pub(super) fn expand_for_current_user(value: &str) -> String {
    let source = HSTRING::from(value);
    unsafe {
        let n = ExpandEnvironmentStringsW(&source, None);
        if !(1..=32768).contains(&n) {
            return value.to_owned();
        }
        let mut buf = vec![0; n as usize];
        if ExpandEnvironmentStringsW(&source, Some(&mut buf)) != n {
            return value.to_owned();
        }
        String::from_utf16_lossy(&buf[..buf.len() - 1])
    }
}

pub fn executable(command: &str) -> String {
    let s = command.trim();
    let part = if let Some(rest) = s.strip_prefix('"') {
        rest.split('"').next().unwrap_or("")
    } else if let Some((i, _)) = s
        .to_ascii_lowercase()
        .match_indices(".exe")
        .find(|(i, _)| s[*i + 4..].starts_with(char::is_whitespace) || *i + 4 == s.len())
    {
        &s[..i + 4]
    } else {
        s.split_whitespace().next().unwrap_or("")
    };
    let part = part.strip_prefix(r"\??\").unwrap_or(part);
    if part.to_ascii_lowercase().starts_with(r"\systemroot\") {
        return expanded(&format!(r"%SystemRoot%\{}", &part[12..]));
    }
    expanded(part)
}

fn hosted_image(name: &str) -> Option<String> {
    let key = HSTRING::from(format!(
        r"SYSTEM\CurrentControlSet\Services\{name}\Parameters"
    ));
    let mut data = [0u16; 2048];
    let mut n = size_of_val(&data) as u32;
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &key,
            w!("ServiceDll"),
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut n),
        )
        .ok()
        .ok()?;
    }
    let end = data.iter().position(|ch| *ch == 0)?;
    (end > 0).then(|| expanded(&String::from_utf16_lossy(&data[..end])))
}

pub(super) fn fixed_path(file: &str) -> bool {
    let b = file.as_bytes();
    if b.len() < 3
        || !b[0].is_ascii_alphabetic()
        || b[1] != b':'
        || !matches!(b[2], b'\\' | b'/')
        || file.contains(['%', '\0'])
        || file.contains("$(")
    {
        return false;
    }
    let volume = HSTRING::from(format!("{}:\\", b[0] as char));
    // DRIVE_FIXED. Do not initiate connections to remote task paths.
    unsafe { GetDriveTypeW(&volume) == 3 }
}

pub fn availability(value: &str) -> Availability {
    let file = expanded(value.trim().trim_matches('"'));
    if !fixed_path(&file) {
        return Availability::Unknown;
    }
    match std::fs::metadata(&file) {
        Ok(meta) if meta.is_file() => Availability::Present,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Availability::Missing,
        _ => Availability::Unknown,
    }
}

#[derive(Default)]
pub(super) struct Version {
    pub company: String,
    pub product: String,
}

pub(super) fn version(file: &str) -> Option<Version> {
    let path = HSTRING::from(file);
    unsafe {
        let len = GetFileVersionInfoSizeW(&path, None);
        if len == 0 || len > 4 * 1024 * 1024 {
            return None;
        }
        let mut buf = vec![0u32; (len as usize).div_ceil(4)];
        GetFileVersionInfoW(&path, None, len, buf.as_mut_ptr().cast()).ok()?;
        let query = |key: PCWSTR, bytes: bool| -> Option<Vec<u16>> {
            let mut ptr = null_mut::<c_void>();
            let mut n = 0;
            if !VerQueryValueW(buf.as_ptr().cast(), key, &mut ptr, &mut n).as_bool()
                || ptr.is_null()
            {
                return None;
            }
            let units = if bytes { n as usize / 2 } else { n as usize };
            if !ptr.cast::<u16>().is_aligned()
                || (ptr as usize) < buf.as_ptr() as usize
                || (ptr as usize).checked_add(2 * units)?
                    > buf.as_ptr() as usize + size_of_val(&buf[..])
            {
                return None;
            }
            Some(std::slice::from_raw_parts(ptr.cast::<u16>(), units).to_vec())
        };
        let translations =
            query(w!(r"\VarFileInfo\Translation"), true).unwrap_or_else(|| vec![0x409, 0x4b0]);
        let field = |name| {
            translations
                .as_chunks::<2>()
                .0
                .iter()
                .take(32)
                .find_map(|pair| {
                    let key = HSTRING::from(format!(
                        r"\StringFileInfo\{:04x}{:04x}\{name}",
                        pair[0], pair[1]
                    ));
                    let s = query(PCWSTR(key.as_ptr()), false)?;
                    let value = String::from_utf16_lossy(&s)
                        .trim_end_matches('\0')
                        .trim()
                        .to_owned();
                    (!value.is_empty()
                        && value.len() <= 512
                        && !value.chars().any(char::is_control))
                    .then_some(value)
                })
                .unwrap_or_default()
        };
        Some(Version {
            company: field("CompanyName"),
            product: field("ProductName"),
        })
    }
}

#[derive(Default)]
pub struct FileCache(HashMap<String, (Availability, Version, Origin)>);

impl FileCache {
    pub fn describe(&mut self, s: &mut crate::model::Service) {
        let mut file = executable(&s.command);
        if Path::new(&file)
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case("svchost.exe"))
            && let Some(hosted) = hosted_image(&s.name)
        {
            file = hosted;
        }
        let key = file.to_lowercase();
        let info = self.0.entry(key.clone()).or_insert_with(|| {
            let status = availability(&file);
            let info = if status == Availability::Present {
                version(&file).unwrap_or_default()
            } else {
                Version::default()
            };
            let company = &info.company;
            let win = expanded("%SystemRoot%").to_lowercase() + "\\";
            let origin = if company.to_lowercase().starts_with("microsoft") && key.starts_with(&win)
            {
                Origin::Windows
            } else if !company.is_empty() && !company.to_lowercase().starts_with("microsoft") {
                Origin::ThirdParty
            } else {
                Origin::Unknown
            };
            (status, info, origin)
        });
        s.file = file;
        s.availability = info.0;
        s.vendor.clone_from(&info.1.company);
        s.product.clone_from(&info.1.product);
        s.origin = info.2;
    }
}

/// Explicit, offline, embedded Authenticode check. A missing embedded signature
/// does not rule out a valid Windows catalog signature.
pub fn verify_signature(path: &str) -> Result<i32> {
    ensure!(fixed_path(path), "Not a local executable");
    let wide = HSTRING::from(path);
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(wide.as_ptr()),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        dwStateAction: WTD_STATEACTION_IGNORE,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    Ok(unsafe {
        WinVerifyTrust(
            HWND((-1isize) as *mut _),
            &mut action,
            (&raw mut data).cast(),
        )
    })
}
