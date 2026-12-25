//! Only display facts found in the event payload. Temporal proximity between
//! two records does not link a service to a scheduled task.
use crate::model::{Event, EventKind, Inventory, Outcome, Target};
use anyhow::{Context, Result, ensure};
use chrono::DateTime;
use roxmltree::Document;
use std::{
    collections::{HashMap, HashSet},
    mem::size_of,
};
use windows::{
    Win32::{
        Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_ITEMS},
        System::EventLog::*,
    },
    core::HSTRING,
};

pub const TASK_LOG: &str = "Microsoft-Windows-TaskScheduler/Operational";
const SERVICE_QUERY: &str = "*[System[Provider[@Name='Service Control Manager'] and TimeCreated[timediff(@SystemTime) <= 604800000] and (EventID=7036 or EventID=7031 or EventID=7034 or EventID=7040 or EventID=7045 or EventID=7000 or EventID=7001 or EventID=7009 or EventID=7023 or EventID=7024)]]";
const TASK_QUERY: &str = "*[System[TimeCreated[timediff(@SystemTime) <= 604800000] and ((EventID>=100 and EventID<=112) or (EventID>=117 and EventID<=129) or (EventID>=140 and EventID<=142) or (EventID>=200 and EventID<=203))]]";

struct Handle(EVT_HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = EvtClose(self.0);
        }
    }
}

fn enabled(path: &HSTRING) -> Result<bool> {
    let cfg = Handle(unsafe { EvtOpenChannelConfig(None, path, 0) }?);
    let mut data = EVT_VARIANT::default();
    let mut used = 0;
    unsafe {
        EvtGetChannelConfigProperty(
            cfg.0,
            EvtChannelConfigEnabled,
            0,
            size_of::<EVT_VARIANT>() as u32,
            Some(&mut data),
            &mut used,
        )?;
        ensure!(
            data.Type == EvtVarTypeBoolean.0 as u32,
            "Unexpected channel property"
        );
        Ok(data.Anonymous.BooleanVal.as_bool())
    }
}

fn render(h: EVT_HANDLE) -> Result<String> {
    let mut n = 0;
    let mut props = 0;
    unsafe {
        if let Err(e) = EvtRender(None, h, EvtRenderEventXml.0, 0, None, &mut n, &mut props)
            && e.code() != ERROR_INSUFFICIENT_BUFFER.to_hresult()
        {
            return Err(e.into());
        }
        ensure!((2..=1024 * 1024).contains(&n), "Unexpected event size");
        let mut buf = vec![0u16; (n as usize).div_ceil(2)];
        EvtRender(
            None,
            h,
            EvtRenderEventXml.0,
            n,
            Some(buf.as_mut_ptr().cast()),
            &mut n,
            &mut props,
        )?;
        Ok(String::from_utf16_lossy(&buf)
            .trim_end_matches('\0')
            .to_owned())
    }
}

fn number(value: &str) -> Option<u32> {
    if let Some(hex) = value.strip_prefix("0x") {
        u32::from_str_radix(hex, 16).ok()
    } else {
        value.parse::<i64>().ok().map(|v| v as u32)
    }
}

fn parse(xml: &str, task_log: bool, names: &HashMap<String, String>) -> Result<Event> {
    let doc = Document::parse(xml)?;
    let system = doc
        .descendants()
        .find(|n| n.has_tag_name("System"))
        .context("Event system fields unavailable")?;
    let attr = |name: &str| system.children().find(|n| n.has_tag_name(name));
    let event_id = attr("EventID")
        .and_then(|n| n.text())
        .context("Missing event ID")?
        .parse()?;
    let record_id = attr("EventRecordID")
        .and_then(|n| n.text())
        .unwrap_or("0")
        .parse()?;
    let time = attr("TimeCreated")
        .and_then(|n| n.attribute("SystemTime"))
        .context("Missing event time")?;
    let at = DateTime::parse_from_rfc3339(time)?.timestamp();
    let fields: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("Data"))
        .map(|n| (n.attribute("Name").unwrap_or(""), n.text().unwrap_or("")))
        .collect();
    let get = |key: &str| {
        fields
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, s)| *s)
            .unwrap_or_default()
    };
    let mut label = if task_log {
        get("TaskName")
    } else {
        get("param1")
    };
    if label.is_empty() && !task_log {
        label = get("ServiceName");
    }
    let target = if label.is_empty() {
        None
    } else if task_log {
        Some(Target::Task(label.to_owned()))
    } else {
        names
            .get(&label.to_lowercase())
            .cloned()
            .map(Target::Service)
    };
    let code = ["ResultCode", "ErrorValue", "Result"]
        .iter()
        .find_map(|name| number(get(name)));
    let kind = if task_log {
        match event_id {
            100 => EventKind::Started,
            111 => EventKind::Stopped,
            102 => EventKind::Completed,
            101 | 103..=105 | 112 | 126..=128 | 202 | 203 => EventKind::Failed,
            107..=110 | 117..=125 => EventKind::Triggered,
            201 if code.is_some_and(|code| code != 0) => EventKind::Failed,
            129 | 200 => EventKind::Executed,
            201 => EventKind::Completed,
            106 | 140..=142 => EventKind::Changed,
            _ => EventKind::Other,
        }
    } else {
        match event_id {
            7036 => match get("param2").trim().to_lowercase().as_str() {
                "running" | "正在运行" | "运行" | "已启动" => EventKind::Started,
                "stopped" | "停止" | "已停止" => EventKind::Stopped,
                _ => EventKind::Other,
            },
            7040 | 7045 => EventKind::Changed,
            7000 | 7001 | 7009 | 7023 | 7024 | 7031 | 7034 => EventKind::Failed,
            _ => EventKind::Other,
        }
    };
    let detail = fields
        .iter()
        .filter(|(k, v)| {
            !v.is_empty()
                && *v != label
                && matches!(
                    *k,
                    "param2"
                        | "param3"
                        | "ActionName"
                        | "Path"
                        | "ProcessID"
                        | "EnginePID"
                        | "ErrorDescription"
                        | "ResultCode"
                        | "ErrorValue"
                        | "ImagePath"
                        | "ServiceFileName"
                        | "StartType"
                )
        })
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(" · ");
    Ok(Event {
        at,
        target,
        label: label.into(),
        kind,
        detail,
        event_id,
        record_id,
        instance: ["InstanceId", "TaskInstanceId"]
            .iter()
            .map(|key| get(key))
            .find(|s| !s.trim().is_empty())
            .map(str::to_owned),
        code,
        process_id: (task_log && event_id == 129)
            .then(|| get("ProcessID").parse::<u32>().ok())
            .flatten()
            .filter(|pid| *pid != 0),
        image: match (task_log, event_id) {
            (true, 129) => Some(get("Path")),
            (true, 200) => Some(get("ActionName")),
            _ => None,
        }
        .filter(|path| !path.is_empty())
        .map(str::to_owned),
        task_log,
    })
}

fn query(
    path: &str,
    query: &str,
    names: &HashMap<String, String>,
    rows: &mut Vec<Event>,
) -> Result<usize> {
    const CAP: usize = 1024;
    let task_log = path == TASK_LOG;
    let path = HSTRING::from(path);
    ensure!(enabled(&path)?, "Channel disabled");
    let handle = Handle(unsafe {
        EvtQuery(
            None,
            &path,
            &HSTRING::from(query),
            EvtQueryChannelPath.0 | EvtQueryReverseDirection.0,
        )
    }?);
    let mut skipped = 0;
    let mut count = 0;
    while count < CAP {
        let mut events = [0isize; 32];
        let mut n = 0;
        let result = unsafe { EvtNext(handle.0, &mut events, 2000, 0, &mut n) };
        if let Err(e) = result {
            if e.code() == ERROR_NO_MORE_ITEMS.to_hresult() {
                break;
            }
            return Err(e.into());
        }
        if n == 0 {
            break;
        }
        for raw in events.into_iter().take(n as usize) {
            let event = Handle(EVT_HANDLE(raw));
            match render(event.0).and_then(|xml| parse(&xml, task_log, names)) {
                Ok(row) => rows.push(row),
                Err(_) => skipped += 1,
            }
        }
        count += n as usize;
    }
    Ok(skipped)
}

pub fn collect(data: &mut Inventory) {
    let names: HashMap<_, _> = data
        .services
        .iter()
        .flat_map(|s| {
            [s.display.clone(), s.name.clone()].map(|label| (label.to_lowercase(), s.name.clone()))
        })
        .collect();
    for (path, xpath) in [("System", SERVICE_QUERY), (TASK_LOG, TASK_QUERY)] {
        match query(path, xpath, &names, &mut data.events) {
            Ok(0) => {}
            Ok(n) => data.warnings.push(format!("{path} · skipped {n}")),
            Err(e) => data.warnings.push(format!("{path} · {e:#}")),
        }
    }
    let actual: HashSet<_> = data
        .events
        .iter()
        .filter(|e| e.task_log && e.kind == EventKind::Started)
        .map(|e| (e.label.to_lowercase(), e.at))
        .collect();
    for t in &data.tasks {
        if let Some(at) = t.last
            && (0..7 * 86400).contains(&(data.collected_at - at))
            && !actual.contains(&(t.path.to_lowercase(), at))
        {
            // Record ID zero explicitly identifies last-run metadata, never
            // a synthetic start/finish pair.
            data.events.push(Event {
                at,
                label: t.path.clone(),
                target: Some(Target::Task(t.path.clone())),
                kind: if t.outcome() == Outcome::Failure {
                    EventKind::Failed
                } else {
                    EventKind::Other
                },
                event_id: 0,
                record_id: 0,
                instance: None,
                task_log: true,
                code: t.result,
                process_id: None,
                image: None,
                detail: String::new(),
            });
        }
    }
    data.events
        .sort_by_key(|e| std::cmp::Reverse((e.at, e.record_id)));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_nonzero_action_results_and_exact_event_times() {
        let xml = r#"<Event><System><EventID>201</EventID><EventRecordID>8</EventRecordID><TimeCreated SystemTime="2025-01-01T00:00:00.1000000Z"/></System><EventData><Data Name="TaskName">\A\Test</Data><Data Name="ResultCode">0x80070002</Data></EventData></Event>"#;
        let event = parse(xml, true, &HashMap::new()).unwrap();
        assert_eq!(event.kind, EventKind::Failed);
        assert_eq!(event.at, 1735689600);
        assert_eq!(event.code, Some(0x80070002));
        assert_eq!(event.target, Some(Target::Task(r"\A\Test".into())));
    }

    #[test]
    fn only_process_creation_reports_the_windows_process_id() {
        let make = |id: u32, pid: &str| {
            parse(&format!(r#"<Event><System><EventID>{id}</EventID><TimeCreated SystemTime="2025-01-01T00:00:00Z"/></System><EventData><Data Name="TaskName">\Test</Data><Data Name="Path">C:\test.exe</Data><Data Name="ProcessID">{pid}</Data><Data Name="ActionName">app.exe</Data><Data Name="EnginePID">888</Data></EventData></Event>"#), true, &HashMap::new()).unwrap()
        };
        let e = make(129, "423");
        assert_eq!(e.process_id, Some(423));
        assert_eq!(e.image.as_deref(), Some(r"C:\test.exe"));
        assert_eq!(make(129, "-123").process_id, None);
        assert_eq!(make(129, "0").process_id, None);
        assert_eq!(make(200, "423").process_id, None);
        assert_eq!(make(200, "423").image.as_deref(), Some("app.exe"));
    }
}
