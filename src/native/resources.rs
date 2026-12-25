mod ranking;
use crate::model::{Resource, Resources};
pub use ranking::{CpuRanking, ProcessReading, ProcessSnapshot};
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

#[derive(Clone, Copy)]
struct CpuClock {
    total: u64,
    idle: u64,
}

#[derive(Clone, Copy)]
struct CpuInterval {
    capacity: u64,
    busy: u64,
}

impl CpuClock {
    fn read() -> Option<Self> {
        // With multiple processor groups this API returns only the calling
        // thread's group. Never present that group as a machine-wide value.
        if unsafe { GetActiveProcessorGroupCount() } != 1 {
            return None;
        }
        let (mut idle, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
        Some(Self {
            // GetSystemTimes includes idle time in the kernel counter.
            total: ticks(kernel).checked_add(ticks(user))?,
            idle: ticks(idle),
        })
    }

    fn since(self, before: Self) -> Option<CpuInterval> {
        let capacity = self.total.checked_sub(before.total)?;
        let idle = self.idle.checked_sub(before.idle)?;
        let busy = capacity.checked_sub(idle)?;
        (capacity != 0).then_some(CpuInterval { capacity, busy })
    }
}

impl CpuInterval {
    fn percent(self, used: u64) -> f32 {
        (used as f64 * 100. / self.capacity as f64).clamp(0., 100.) as f32
    }

    fn system_cpu(self) -> f32 {
        self.percent(self.busy)
    }
}

fn process_time(process: &Process) -> Option<(u64, u64)> {
    let (mut birth, mut exit, mut kernel, mut user) = Default::default();
    unsafe { GetProcessTimes(process.0, &mut birth, &mut exit, &mut kernel, &mut user) }.ok()?;
    Some((ticks(birth), ticks(kernel).checked_add(ticks(user))?))
}

#[derive(Default)]
pub struct Sampler {
    clock: Option<CpuClock>,
    system_cpu: Option<f32>,
    previous: HashMap<(u32, u64), u64>,
    images: HashMap<(u32, u64), Arc<str>>,
}

impl Sampler {
    pub fn system_cpu(&self) -> Option<f32> {
        self.system_cpu
    }

    /// Shared service hosts are sampled once per PID. A creation timestamp
    /// guards against attributing a reused PID to the previous process.
    pub fn sample(&mut self, pids: impl IntoIterator<Item = u32>) -> Resources {
        let mut result = Resources::new();
        let mut next = HashMap::new();
        let mut images = HashMap::new();
        let clock = CpuClock::read();
        let interval = clock.and_then(|now| now.since(self.clock?));
        self.system_cpu = interval.map(CpuInterval::system_cpu);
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
            let counters = process_time(&h);
            let birth = counters.map(|(birth, _)| birth);
            let cpu_percent = counters.and_then(|(birth, value)| {
                let key = (pid, birth);
                next.insert(key, value);
                let used = value.checked_sub(*self.previous.get(&key)?)?;
                Some(interval?.percent(used))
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
        self.clock = clock;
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
        let mut frame = self
            .history
            .capture(chrono::Local::now().timestamp(), &services, samples);
        frame.system_cpu = self.sampler.system_cpu();
        Ok(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_and_service_cpu_use_the_same_capacity_without_double_counting_idle() {
        let before = CpuClock {
            total: 12_000,
            idle: 9_000,
        };
        let after = CpuClock {
            total: 32_000,
            idle: 21_600,
        };
        let interval = after.since(before).unwrap();
        assert_eq!(interval.system_cpu(), 37.);
        assert_eq!(interval.percent(190), 0.95);
    }

    #[test]
    fn invalid_counters_are_unknown_and_a_fully_idle_interval_is_zero() {
        let first = CpuClock {
            total: 100,
            idle: 50,
        };
        assert!(first.since(first).is_none());
        assert!(
            CpuClock {
                total: 90,
                idle: 60
            }
            .since(first)
            .is_none()
        );
        assert!(
            CpuClock {
                total: 105,
                idle: 49
            }
            .since(first)
            .is_none()
        );
        assert!(
            CpuClock {
                total: 105,
                idle: 65
            }
            .since(first)
            .is_none()
        );
        assert_eq!(
            CpuClock {
                total: 120,
                idle: 70
            }
            .since(first)
            .unwrap()
            .system_cpu(),
            0.
        );
    }
}
