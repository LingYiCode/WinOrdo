//! One user-requested comparison. No command lines, paths, persistent
//! history or process controls. Only the final five names leave the worker.
use super::*;
use anyhow::{Result, ensure};
use std::time::Instant;

#[derive(Debug)]
pub struct ProcessReading {
    pub name: String,
    pub pid: u32,
    pub birth: u64,
    pub cpu: f32,
    pub service: bool,
}

#[derive(Debug)]
pub struct CpuRanking {
    pub start: i64,
    pub end: i64,
    pub system_cpu: f32,
    pub service_cpu: Option<f32>,
    pub compared: usize,
    pub skipped: usize,
    pub top: Vec<ProcessReading>,
}

struct Reading {
    time: u64,
    name: String,
}

pub struct ProcessSnapshot {
    at: i64,
    when: Instant,
    clock: CpuClock,
    readings: HashMap<(u32, u64), Reading>,
    skipped: usize,
}

impl ProcessSnapshot {
    pub fn start() -> Result<Self> {
        Self::read(false)
    }

    pub fn finish(self) -> Result<CpuRanking> {
        let services = crate::native::services::current_services()?
            .into_iter()
            .filter_map(|s| s.pid)
            .collect::<HashSet<_>>();
        self.compare(Self::read(true)?, &services)
    }

    fn read(keep_names: bool) -> Result<Self> {
        let processes = Process(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }?);
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        unsafe { Process32FirstW(processes.0, &mut entry) }?;
        let mut snapshot = Self {
            at: chrono::Local::now().timestamp(),
            when: Instant::now(),
            clock: CpuClock::read()
                .ok_or_else(|| anyhow::anyhow!("System CPU clock unavailable"))?,
            readings: HashMap::new(),
            skipped: 0,
        };
        loop {
            let pid = entry.th32ProcessID;
            if pid != 0 {
                let time = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
                    .ok()
                    .and_then(|h| process_time(&Process(h)));
                if let Some((birth, time)) = time {
                    let mut name = String::new();
                    if keep_names {
                        let leaf = entry
                            .szExeFile
                            .split(|&c| c == 0)
                            .next()
                            .unwrap_or_default();
                        let image = String::from_utf16_lossy(leaf);
                        name.push_str(image.rsplit(['\\', '/']).next().unwrap_or_default());
                    }
                    snapshot
                        .readings
                        .insert((pid, birth), Reading { time, name });
                } else {
                    snapshot.skipped += 1;
                }
            }
            if let Err(e) = unsafe { Process32NextW(processes.0, &mut entry) } {
                if e.code() != ERROR_NO_MORE_FILES.to_hresult() {
                    return Err(e.into());
                }
                break;
            }
        }
        Ok(snapshot)
    }

    fn compare(self, after: Self, services: &HashSet<u32>) -> Result<CpuRanking> {
        ensure!(
            after.when.duration_since(self.when).as_secs_f32() <= 7.,
            "Sampling interrupted"
        );
        let interval = after
            .clock
            .since(self.clock)
            .ok_or_else(|| anyhow::anyhow!("CPU interval unavailable"))?;
        let mut result = CpuRanking {
            start: self.at,
            end: after.at,
            system_cpu: interval.system_cpu(),
            service_cpu: None,
            compared: 0,
            skipped: after.skipped,
            top: Vec::new(),
        };
        for (key, item) in after.readings {
            let Some(used) = self
                .readings
                .get(&key)
                .and_then(|old| item.time.checked_sub(old.time))
            else {
                result.skipped += 1;
                continue;
            };
            result.compared += 1;
            let cpu = interval.percent(used);
            let service = services.contains(&key.0);
            if service {
                *result.service_cpu.get_or_insert(0.) += cpu;
            }
            if used > 0 {
                result.top.push(ProcessReading {
                    name: item.name,
                    pid: key.0,
                    birth: key.1,
                    cpu,
                    service,
                });
            }
        }
        result
            .top
            .sort_unstable_by(|a, b| b.cpu.total_cmp(&a.cpu).then(a.pid.cmp(&b.pid)));
        result.top.truncate(5);
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(total: u64, data: &[(u32, u64, u64)]) -> ProcessSnapshot {
        ProcessSnapshot {
            at: total as i64,
            when: Instant::now(),
            clock: CpuClock {
                total,
                idle: total / 2,
            },
            readings: data
                .iter()
                .map(|&(pid, birth, time)| {
                    (
                        (pid, birth),
                        Reading {
                            time,
                            name: format!("p{pid}"),
                        },
                    )
                })
                .collect(),
            skipped: 0,
        }
    }

    #[test]
    fn ranks_active_processes_and_sums_hosts_before_truncating_the_list() {
        let start = snapshot(1000, &(1..=7).map(|i| (i, 1, 0)).collect::<Vec<_>>());
        let end = snapshot(
            2000,
            &[
                (1, 1, 10),
                (2, 1, 20),
                (3, 1, 30),
                (4, 1, 40),
                (5, 1, 50),
                (6, 1, 50),
                (7, 1, 0),
            ],
        );
        let report = start.compare(end, &HashSet::from([1, 3, 3])).unwrap();
        assert_eq!(report.system_cpu, 50.);
        assert_eq!(report.service_cpu, Some(4.));
        assert_eq!(report.compared, 7);
        assert_eq!(
            report.top.iter().map(|v| v.pid).collect::<Vec<_>>(),
            [5, 6, 4, 3, 2]
        );
        assert!(report.top[3].service);
        assert!(!report.top[0].service);
    }

    #[test]
    fn never_attributes_cpu_across_pid_reuse_missing_or_reset_counters() {
        let start = snapshot(300, &[(1, 1, 2), (2, 2, 10)]);
        let end = snapshot(400, &[(1, 9, 64), (2, 2, 0), (3, 3, 20)]);
        let report = start.compare(end, &HashSet::from([1])).unwrap();
        assert_eq!(report.compared, 0);
        assert_eq!(report.skipped, 3);
        assert!(report.top.is_empty());
        assert_eq!(report.service_cpu, None);
    }
}
