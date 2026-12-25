use crate::model::{Resource, Resources};
use std::{
    collections::{HashMap, HashSet},
    mem::size_of,
    sync::Arc,
};
use windows::Win32::{
    Foundation::{CloseHandle, ERROR_NO_MORE_FILES, FILETIME, HANDLE},
    System::{
        Diagnostics::ToolHelp::*,
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::*,
    },
};

struct Process(HANDLE);
impl Drop for Process {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn image_path(process: &Process) -> Option<String> {
    let mut buf = vec![0u16; 512];
    loop {
        let mut n = buf.len() as u32;
        let result = unsafe {
            QueryFullProcessImageNameW(
                process.0,
                PROCESS_NAME_WIN32,
                windows::core::PWSTR(buf.as_mut_ptr()),
                &mut n,
            )
        };
        match result {
            Ok(()) if n > 0 => return String::from_utf16(&buf[..n as usize]).ok(),
            Err(e)
                if buf.len() < 32_768
                    && e.code()
                        == windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER.to_hresult() =>
            {
                buf.resize(buf.len() * 2, 0)
            }
            _ => return None,
        }
    }
}

pub(super) fn process_image(pid: u32) -> Option<String> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    image_path(&Process(handle))
}

/// Inspect paths only for processes whose image name matches the chosen
/// program. An inaccessible name match is inconclusive, not proof of absence.
pub(super) fn matching_pids(path: &str) -> Option<Vec<u32>> {
    let wanted = path.to_lowercase();
    let leaf = wanted.rsplit('\\').next()?;
    let snapshot = Process(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok()?);
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut matches = Vec::new();
    let mut unknown = false;
    unsafe { Process32FirstW(snapshot.0, &mut entry) }.ok()?;
    loop {
        let len = entry.szExeFile.iter().position(|&c| c == 0)?;
        if String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase() == leaf {
            match process_image(entry.th32ProcessID) {
                Some(image) if image.to_lowercase() == wanted => matches.push(entry.th32ProcessID),
                None => unknown = true,
                _ => {}
            }
        }
        if let Err(e) = unsafe { Process32NextW(snapshot.0, &mut entry) } {
            unknown |= e.code() != ERROR_NO_MORE_FILES.to_hresult();
            break;
        }
    }
    (!unknown || !matches.is_empty()).then_some(matches)
}

fn ticks(t: FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}

#[derive(Default)]
pub struct Sampler {
    total: Option<u64>,
    previous: HashMap<(u32, u64), u64>,
    images: HashMap<(u32, u64), Arc<str>>,
}

impl Sampler {
    /// Shared service hosts are sampled once per PID. A creation timestamp
    /// guards against attributing a reused PID to the previous process.
    pub fn sample(&mut self, pids: impl IntoIterator<Item = u32>) -> Resources {
        let mut result = Resources::new();
        let mut next = HashMap::new();
        let mut images = HashMap::new();
        let (mut kernel, mut user) = (FILETIME::default(), FILETIME::default());
        let total = unsafe { GetSystemTimes(None, Some(&mut kernel), Some(&mut user)) }
            .ok()
            .map(|_| ticks(kernel) + ticks(user));
        let interval = total
            .and_then(|v| v.checked_sub(self.total?))
            .filter(|v| *v > 0);
        for pid in pids.into_iter().collect::<HashSet<_>>() {
            let Ok(handle) =
                (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
            else {
                continue;
            };
            let h = Process(handle);
            let mut counters = PROCESS_MEMORY_COUNTERS::default();
            let working_set = unsafe {
                K32GetProcessMemoryInfo(
                    h.0,
                    &mut counters,
                    size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                )
            }
            .as_bool()
            .then_some(counters.WorkingSetSize as u64);
            let (mut birth, mut exit) = (FILETIME::default(), FILETIME::default());
            let birth =
                unsafe { GetProcessTimes(h.0, &mut birth, &mut exit, &mut kernel, &mut user) }
                    .ok()
                    .map(|_| ticks(birth));
            let cpu_percent = birth.and_then(|birth| {
                let key = (pid, birth);
                let value = ticks(kernel) + ticks(user);
                next.insert(key, value);
                let used = value.checked_sub(*self.previous.get(&key)?)?;
                Some((used as f32 * 100. / interval? as f32).clamp(0., 100.))
            });
            let image = birth
                .and_then(|t| self.images.remove(&(pid, t)))
                .or_else(|| image_path(&h).map(Arc::from));
            if let (Some(t), Some(path)) = (birth, &image) {
                images.insert((pid, t), path.clone());
            }
            result.insert(
                pid,
                Resource {
                    birth,
                    image,
                    cpu_percent,
                    working_set,
                },
            );
        }
        self.total = total;
        self.previous = next;
        self.images = images;
        result
    }
}

#[derive(Default)]
pub struct Monitor {
    sampler: Sampler,
    history: crate::usage::History,
    last: Option<std::time::Instant>,
}

impl Monitor {
    pub fn read(&mut self) -> anyhow::Result<crate::usage::Frame> {
        let services = super::services::current_services()?;
        if self
            .last
            .is_some_and(|last| last.elapsed() > std::time::Duration::from_secs(7))
        {
            self.sampler = Sampler::default();
        }
        self.last = Some(std::time::Instant::now());
        let samples = self.sampler.sample(services.iter().filter_map(|s| s.pid));
        Ok(self
            .history
            .capture(chrono::Local::now().timestamp(), &services, samples))
    }
}
