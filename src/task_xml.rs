//! Keep the original XML for edits and rollback. Parsed fields are a view,
//! never a lossy replacement for an existing Task Scheduler definition.
use crate::model::{Program, Task, Trigger};
use anyhow::{Context, Result, bail, ensure};
use chrono::NaiveDateTime;
use roxmltree::{Document, Node};

pub const MAX_XML: usize = 4 * 1024 * 1024;
const NAMESPACE: &str = "http://schemas.microsoft.com/windows/2004/02/mit/task";

pub fn decode(bytes: &[u8]) -> Result<String> {
    ensure!(bytes.len() <= MAX_XML * 2, "XML exceeds size limit");
    let utf16 = match bytes {
        [0xff, 0xfe, ..] => Some((true, 2)),
        [0xfe, 0xff, ..] => Some((false, 2)),
        [b'<', 0, ..] => Some((true, 0)),
        [0, b'<', ..] => Some((false, 0)),
        _ => None,
    };
    let xml = if let Some((little, offset)) = utf16 {
        ensure!(bytes.len().is_multiple_of(2), "Truncated UTF-16");
        let units = bytes[offset..].as_chunks::<2>().0.iter().map(|b| {
            if little {
                u16::from_le_bytes(*b)
            } else {
                u16::from_be_bytes(*b)
            }
        });
        String::from_utf16(&units.collect::<Vec<_>>())?
    } else {
        std::str::from_utf8(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes))?.to_owned()
    };
    document(&xml)?;
    Ok(xml)
}

/// The Task Scheduler MMC snap-in exports UTF-16. Match the declaration,
/// including for XML imported from a UTF-8 editor.
pub fn encode(xml: &str) -> Result<Vec<u8>> {
    document(xml)?;
    let (head, body) = if let Some(s) = xml.trim_start().strip_prefix("<?xml ") {
        s.split_once("?>").context("Invalid XML declaration")?
    } else {
        ("", xml)
    };
    let header = head.to_ascii_lowercase();
    if header.contains("utf-16be") {
        let mut out = vec![0xfe, 0xff];
        out.extend(xml.encode_utf16().flat_map(u16::to_be_bytes));
        Ok(out)
    } else if header.contains("utf-16") {
        let mut out = vec![0xff, 0xfe];
        out.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
        Ok(out)
    } else {
        Ok(format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>{body}").into_bytes())
    }
}

fn document(xml: &str) -> Result<Document<'_>> {
    ensure!(xml.len() <= MAX_XML, "Task definition exceeds 4 MiB");
    ensure!(!xml.contains('\0'), "NUL in task definition");
    let doc = Document::parse_with_options(
        xml,
        roxmltree::ParsingOptions {
            allow_dtd: false,
            nodes_limit: 50_000,
            ..Default::default()
        },
    )?;
    let root = doc.root_element();
    ensure!(
        root.descendants().all(|n| n.ancestors().nth(128).is_none()),
        "Task XML is too deeply nested"
    );
    ensure!(
        root.has_tag_name((NAMESPACE, "Task")),
        "Expected Windows Task Scheduler XML"
    );
    ensure!(
        child(root, "Actions").is_some_and(|a| a.children().any(|c| c.is_element())),
        "Missing action"
    );
    Ok(doc)
}

fn child<'a, 'b>(node: Node<'a, 'b>, key: &str) -> Option<Node<'a, 'b>> {
    node.children().find(|n| n.has_tag_name((NAMESPACE, key)))
}

// Comments can split commands, arguments and account fields into several
// text nodes. Show and compare the entire value the scheduler will receive.
fn value(n: Node<'_, '_>) -> String {
    n.children()
        .filter(Node::is_text)
        .filter_map(|child| child.text())
        .collect()
}

fn field(n: Node<'_, '_>, key: &str) -> String {
    child(n, key).map(value).unwrap_or_default()
}

fn describe_schedule(node: Node<'_, '_>) -> String {
    let mut parts = Vec::new();
    for n in node.descendants().filter(Node::is_element).skip(1) {
        if n.children().any(|child| child.is_element()) {
            continue;
        }
        let name = n.tag_name().name();
        if matches!(name, "StartBoundary" | "Enabled" | "Interval") {
            continue;
        }
        let content = value(n);
        parts.push(if content.is_empty() {
            name.to_owned()
        } else {
            format!("{name}={content}")
        });
    }
    // The scheduler serializes DaysOfWeek before WeeksInterval regardless
    // of their original order. Sibling order is immaterial in a trigger.
    parts.sort_unstable();
    parts.join(" · ")
}

pub fn populate(task: &mut Task, xml: &str) -> Result<()> {
    let doc = document(xml)?;
    let root = doc.root_element();
    if let Some(info) = child(root, "RegistrationInfo") {
        task.author = field(info, "Author");
        task.description = field(info, "Description");
    }
    if let Some(principal) = child(root, "Principals").and_then(|n| child(n, "Principal")) {
        task.principal = ["UserId", "GroupId", "LogonType", "RunLevel"]
            .iter()
            .map(|key| field(principal, key))
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
    }
    task.actions = child(root, "Actions")
        .into_iter()
        .flat_map(|n| n.children())
        .filter(Node::is_element)
        .map(|n| Program {
            kind: n.tag_name().name().to_owned(),
            path: if n.has_tag_name((NAMESPACE, "Exec")) {
                field(n, "Command")
            } else {
                field(n, "ClassId")
            },
            args: field(n, "Arguments"),
            directory: field(n, "WorkingDirectory"),
            ..Default::default()
        })
        .collect();
    task.triggers = child(root, "Triggers")
        .into_iter()
        .flat_map(|n| n.children())
        .filter(Node::is_element)
        .map(|n| Trigger {
            kind: n.tag_name().name().to_owned(),
            start: field(n, "StartBoundary"),
            enabled: !matches!(field(n, "Enabled").trim(), "false" | "0"),
            repeat: child(n, "Repetition")
                .map(|r| field(r, "Interval"))
                .unwrap_or_default(),
            schedule: describe_schedule(n),
        })
        .collect();
    Ok(())
}

/// Exclude volatile registration metadata. Preserve case-sensitive arguments,
/// trigger options and account metadata when detecting potential duplicates.
pub fn fingerprint(xml: &str, ignore_enabled: bool) -> Option<Vec<String>> {
    let doc = document(xml).ok()?;
    let mut keys = vec![];
    for section in doc.root_element().children().filter(Node::is_element) {
        let kind = section.tag_name().name();
        if !ignore_enabled && kind == "RegistrationInfo" {
            continue;
        }
        for n in section.descendants().filter(Node::is_element) {
            if ignore_enabled
                && kind == "Settings"
                && n.has_tag_name((NAMESPACE, "Enabled"))
                && n.parent() == Some(section)
            {
                continue;
            }
            keys.push(format!("{}:{:?}", n.ancestors().count(), n.tag_name()));
            for a in n.attributes() {
                keys.push(format!("{}={}", a.name(), a.value()));
            }
            let content = value(n);
            if !content.trim().is_empty()
                || (n.has_tag_name((NAMESPACE, "Arguments")) && !content.is_empty())
            {
                keys.push(content);
            }
        }
    }
    Some(keys)
}

pub fn validate_name(path: &str) -> Result<()> {
    ensure!(
        path.starts_with('\\') && path.encode_utf16().count() <= 238,
        "Use a full task path, e.g. \\MyTask"
    );
    for part in path[1..].split('\\') {
        ensure!(
            !part.is_empty()
                && part == part.trim()
                && !part.ends_with('.')
                && !part
                    .chars()
                    .any(|ch| ch.is_control() || "/:*?\"<>|".contains(ch)),
            "Invalid task name"
        );
    }
    Ok(())
}

/// XML cannot preserve a saved password. Re-register only definitions which
/// can be restored without collecting or replacing user credentials.
pub fn validate_registration(xml: &str) -> Result<()> {
    let doc = document(xml)?;
    let root = doc.root_element();
    if let Some(principals) = child(root, "Principals") {
        for p in principals.children().filter(Node::is_element) {
            match field(p, "LogonType").trim() {
                "Password" | "InteractiveTokenOrPassword" => {
                    bail!("Saved credentials cannot be backed up or restored")
                }
                _ => {}
            }
        }
    }
    ensure!(
        !doc.descendants()
            .any(|n| n.has_tag_name((NAMESPACE, "SecurityDescriptor"))),
        "XML cannot change task permissions"
    );
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    Once,
    Daily,
    Weekly,
    Logon,
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn definition(
    template: Template,
    program: &str,
    arguments: &str,
    when: &str,
) -> Result<String> {
    use chrono::Datelike;
    let program = program.trim().trim_matches('"');
    ensure!(
        !program.is_empty() && !program.contains(['\n', '\r', '\0', '"']),
        "Choose an executable"
    );
    let trigger = if template == Template::Logon {
        "<LogonTrigger><Enabled>true</Enabled></LogonTrigger>".to_owned()
    } else {
        let start = NaiveDateTime::parse_from_str(when.trim(), "%Y-%m-%d %H:%M")
            .context("YYYY-MM-DD HH:MM")?;
        let date = start.format("%Y-%m-%dT%H:%M:%S");
        let day = [
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
            "Sunday",
        ][start.weekday().num_days_from_monday() as usize];
        let (tag, schedule) = match template {
            Template::Daily => (
                "CalendarTrigger",
                "<ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>".to_owned(),
            ),
            Template::Weekly => (
                "CalendarTrigger",
                format!(
                    "<ScheduleByWeek><DaysOfWeek><{day}/></DaysOfWeek><WeeksInterval>1</WeeksInterval></ScheduleByWeek>"
                ),
            ),
            _ => ("TimeTrigger", String::new()),
        };
        format!(
            "<{tag}><StartBoundary>{date}</StartBoundary><Enabled>true</Enabled>{schedule}</{tag}>"
        )
    };
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="{NAMESPACE}">
  <Triggers>{trigger}</Triggers>
  <Principals><Principal id="Owner"><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><Enabled>true</Enabled></Settings>
  <Actions Context="Owner"><Exec><Command>{}</Command><Arguments>{}</Arguments></Exec></Actions>
</Task>"#,
        escape(program),
        escape(arguments)
    );
    validate_registration(&xml)?;
    Ok(xml)
}

/// If omitted, the Task Scheduler schema defaults Settings/Enabled to true.
/// Trigger-level Enabled values do not describe the task itself.
pub fn enabled(xml: &str) -> Result<bool> {
    let doc = document(xml)?;
    let flag = child(doc.root_element(), "Settings")
        .and_then(|s| child(s, "Enabled"))
        .map(value);
    match flag.as_deref().map(str::trim) {
        None | Some("true" | "1") => Ok(true),
        Some("false" | "0") => Ok(false),
        _ => bail!("Invalid task enabled state"),
    }
}

/// Windows fills registration metadata, account IDs and default settings.
/// Compare the read-back actions and triggers independently of those fields.
pub fn verify_write(requested: &str, actual: &str, is_enabled: bool) -> Result<()> {
    ensure!(
        enabled(requested)? == is_enabled && enabled(actual)? == is_enabled,
        "Unexpected enabled state on read-back"
    );
    let mut want = Task::default();
    let mut got = Task::default();
    populate(&mut want, requested)?;
    populate(&mut got, actual)?;
    ensure!(
        want.actions == got.actions,
        "Unexpected task actions on read-back"
    );
    ensure!(
        want.triggers == got.triggers,
        "Unexpected task triggers on read-back"
    );
    // Windows can resolve an account name to a SID and fill in the default
    // interactive user. Compare explicit SIDs and the intended privilege.
    let identity = |xml: &str| -> Result<_> {
        let doc = document(xml)?;
        let principal = child(doc.root_element(), "Principals").and_then(|n| child(n, "Principal"));
        let get = |key| principal.map(|p| field(p, key)).unwrap_or_default();
        Ok((
            get("RunLevel") == "HighestAvailable",
            get("UserId"),
            get("GroupId"),
        ))
    };
    let (highest, user, group) = identity(requested)?;
    let (new_highest, new_user, new_group) = identity(actual)?;
    ensure!(
        highest == new_highest,
        "Unexpected task run level on read-back"
    );
    for (before, after) in [(user, new_user), (group, new_group)] {
        if before.starts_with("S-1-") {
            ensure!(before == after, "Unexpected task account on read-back");
        }
    }
    Ok(())
}
