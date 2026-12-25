//! Read-only inspection of one explicitly selected application. Shortcut
//! arguments, scripts and icons are never evaluated or passed to the shell.
mod icon;
use super::{Apartment, files, resources};
use crate::{launch, model::Availability};
pub use icon::ICON_SIZE;
use windows::{
    Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
            CoCreateInstance, IPersistFile, STGM_READ,
        },
        UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink},
    },
    core::{HSTRING, Interface},
};

#[derive(Debug, Clone)]
pub struct Application {
    pub path: String,
    pub product: String,
    pub company: String,
    pub availability: Availability,
    pub pids: Option<Vec<u32>>,
}

#[derive(Debug, Eq, PartialEq)]
pub enum Problem {
    Unsupported,
    Shortcut,
    LocalOnly,
}

/// Read the stored target without Resolve, tracking, repair, saving or
/// launching. COM objects stay on the worker and drop before its apartment.
fn shortcut_target(path: &str) -> anyhow::Result<String> {
    let _apt = Apartment::new(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)?;
    let mut buf = vec![0u16; 32768];
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let file: IPersistFile = link.cast()?;
        file.Load(&HSTRING::from(path), STGM_READ)?;
        link.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or_default();
    let raw = String::from_utf16(&buf[..end])?;
    Ok(files::expand_for_current_user(&raw))
}

/// Called from a blocking worker. Only local program images contribute version
/// data. An absent image can still have installed services worth showing.
pub fn inspect(raw: &str) -> Result<Application, Problem> {
    let input = launch::lookup_input(raw).ok_or(Problem::Unsupported)?;
    if !files::fixed_path(input) {
        return Err(Problem::LocalOnly);
    }
    let path = if launch::is_shortcut(input) {
        let target = shortcut_target(input).map_err(|_| Problem::Shortcut)?;
        let program = launch::program(&target).ok_or(Problem::Shortcut)?;
        if !files::fixed_path(program) {
            return Err(Problem::LocalOnly);
        }
        program.to_owned()
    } else {
        input.to_owned()
    };
    let path = path.replace('/', "\\");
    let availability = files::availability(&path);
    let exe = path.to_ascii_lowercase().ends_with(".exe");
    let version = (exe && availability == Availability::Present)
        .then(|| files::version(&path))
        .flatten()
        .unwrap_or_default();
    Ok(Application {
        pids: exe.then(|| resources::matching_pids(&path)).flatten(),
        path,
        product: version.product,
        company: version.company,
        availability,
    })
}
