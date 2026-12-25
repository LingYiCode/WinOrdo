//! A short, opt-in, out-of-context WinEvent listener. No window titles,
//! command lines, keyboard/mouse events, screen pixels or persistent storage.
use super::resources::process_image;
use crate::investigation::{Flash, MAX_FLASHES, Owner, Pairs};
use anyhow::{Result, bail};
use std::{
    cell::RefCell,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{HWND, WAIT_FAILED},
    System::SystemInformation::GetTickCount,
    UI::{Accessibility::*, WindowsAndMessaging::*},
};

const LIMIT: Duration = Duration::from_secs(300);

pub enum Report {
    Ready,
    Observed(Flash),
    Failed(String),
}

pub struct Watch {
    pub reports: Receiver<Report>,
    stop: Arc<AtomicBool>,
    started: Instant,
}

impl Watch {
    pub fn start() -> Result<Self> {
        Self::spawn(0, LIMIT)
    }

    fn spawn(pid: u32, limit: Duration) -> Result<Self> {
        let (tx, reports) = mpsc::sync_channel(MAX_FLASHES + 2);
        let stop = Arc::new(AtomicBool::new(false));
        let started = Instant::now();
        let worker = stop.clone();
        thread::Builder::new()
            .name("window-trace".into())
            .spawn(move || {
                if let Err(err) = listen(pid, &tx, &worker, started, limit) {
                    let _ = tx.try_send(Report::Failed(format!("{err:#}")));
                }
            })?;
        Ok(Self {
            reports,
            stop,
            started,
        })
    }

    /// Stop the native loop without closing the receiver. Already observed
    /// windows may still be waiting in the queue on a busy desktop.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }

    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    pub fn remaining(&self) -> u64 {
        LIMIT
            .as_secs()
            .saturating_sub(self.started.elapsed().as_secs())
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Session {
    pairs: Pairs,
    tx: SyncSender<Report>,
    count: usize,
}

// Out-of-context notifications and UnhookWinEvent both run on the
// installing thread. Do not hold a RefCell borrow across calls into Win32.
thread_local! {
    static SESSION:RefCell<Option<Session>>=const { RefCell::new(None) };
}

struct Hook(HWINEVENTHOOK);
impl Drop for Hook {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWinEvent(self.0);
        }
        SESSION.set(None);
    }
}

fn listen(
    pid: u32,
    tx: &SyncSender<Report>,
    stop: &AtomicBool,
    started: Instant,
    limit: Duration,
) -> Result<()> {
    let flags = WINEVENT_OUTOFCONTEXT | if pid == 0 { WINEVENT_SKIPOWNPROCESS } else { 0 };
    let handle = unsafe {
        SetWinEventHook(
            EVENT_OBJECT_DESTROY,
            EVENT_OBJECT_HIDE,
            None,
            Some(notify),
            pid,
            0,
            flags,
        )
    };
    if handle.is_invalid() {
        bail!("SetWinEventHook failed");
    }
    let _hook = Hook(handle);
    SESSION.set(Some(Session {
        pairs: Pairs::default(),
        tx: tx.clone(),
        count: 0,
    }));
    let _ = tx.try_send(Report::Ready);
    let mut msg = MSG::default();
    while !stop.load(Ordering::Acquire) && started.elapsed() < limit {
        let remaining = limit.saturating_sub(started.elapsed()).as_millis().min(120);
        let wait = unsafe {
            MsgWaitForMultipleObjectsEx(None, remaining as u32, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
        };
        if wait == WAIT_FAILED {
            bail!("MsgWaitForMultipleObjectsEx failed");
        }
        for _ in 0..64 {
            if stop.load(Ordering::Acquire)
                || started.elapsed() >= limit
                || SESSION.with_borrow(|s| s.as_ref().is_none_or(|s| s.count >= MAX_FLASHES))
            {
                return Ok(());
            }
            if !unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                break;
            }
            if msg.message == WM_QUIT {
                return Ok(());
            }
            unsafe {
                let _ = DispatchMessageW(&msg);
            }
        }
    }
    Ok(())
}

fn owner(hwnd: HWND) -> Option<Owner> {
    let mut pid = 0;
    let mut class = [0; 64];
    let len = unsafe {
        if GetAncestor(hwnd, GA_ROOT) != hwnd
            || !IsWindowVisible(hwnd).as_bool()
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0
                != 0
            || GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0
            || pid == 0
        {
            return None;
        }
        GetClassNameW(hwnd, &mut class).max(0) as usize
    };
    let name = String::from_utf16_lossy(&class[..len]);
    // Menus, tooltips and drop-downs are not independent program windows.
    if matches!(
        name.as_str(),
        "#32768" | "tooltips_class32" | "ComboLBox" | "SysShadow"
    ) {
        return None;
    }
    let image = process_image(pid);
    let console = matches!(
        name.as_str(),
        "ConsoleWindowClass" | "CASCADIA_HOSTING_WINDOW_CLASS"
    ) || image
        .as_deref()
        .and_then(|path| path.rsplit('\\').next())
        .is_some_and(|v| {
            ["conhost.exe", "OpenConsole.exe", "WindowsTerminal.exe"]
                .iter()
                .any(|h| h.eq_ignore_ascii_case(v))
        });
    Some(Owner {
        pid,
        image,
        console,
    })
}

unsafe extern "system" fn notify(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    tick: u32,
) {
    if object != OBJID_WINDOW.0 || child != 0 || hwnd.is_invalid() {
        return;
    }
    let key = hwnd.0 as usize;
    let shown = if event == EVENT_OBJECT_SHOW {
        let Some(who) = owner(hwnd) else { return };
        let age = unsafe { GetTickCount() }.wrapping_sub(tick);
        Some((
            chrono::Local::now().timestamp_millis() - i64::from(age),
            who,
        ))
    } else {
        None
    };
    SESSION.with(|slot| {
        let Ok(mut session) = slot.try_borrow_mut() else {
            return;
        };
        let Some(s) = session.as_mut() else { return };
        if s.count >= MAX_FLASHES {
            return;
        }
        if let Some((at, who)) = shown {
            s.pairs.show(key, tick, at, who);
        } else if let Some(flash) = s.pairs.close(key, tick) {
            s.count += 1;
            let _ = s.tx.try_send(Report::Observed(flash));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::RecvTimeoutError;
    use windows::core::w;

    #[test]
    fn observes_only_a_short_window_in_the_test_process_and_times_out() {
        let pid = std::process::id();
        let watch = Watch::spawn(pid, Duration::from_millis(1500)).unwrap();
        let receive = || watch.reports.recv_timeout(Duration::from_secs(3));
        assert!(matches!(receive(), Ok(Report::Ready)));
        // An offscreen popup, no focus, task service or desktop capture.
        let hwnd = unsafe {
            let h = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                -30000,
                -30000,
                32,
                24,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            h
        };
        thread::sleep(Duration::from_millis(220));
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
            DestroyWindow(hwnd).unwrap();
        }
        let Ok(Report::Observed(flash)) = receive() else {
            panic!("no short-lived window")
        };
        assert_eq!(flash.owner.pid, pid);
        assert!(
            flash
                .owner
                .display_name()
                .is_some_and(|name| name.ends_with(".exe"))
        );
        assert!(flash.elapsed_ms > 0 && flash.elapsed_ms < 1500);
        assert!(matches!(receive(), Err(RecvTimeoutError::Disconnected)));
    }
}
