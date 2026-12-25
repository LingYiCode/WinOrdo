//! Explain a search hit when its text is outside the two visible lines.
//! Show only the field name. Command lines and arguments can contain secrets.
use winordo::model::{Service, Task};

type Hint = (&'static str, &'static str);

pub(super) fn missing_word<'a>(query: &'a str, title: &str, subtitle: &str) -> Option<&'a str> {
    if query.trim().is_empty() {
        return None;
    }
    let title = title.to_lowercase();
    let subtitle = subtitle.to_lowercase();
    query
        .split_whitespace()
        .find(|word| !title.contains(word) && !subtitle.contains(word))
}

pub(super) fn service(item: &Service, word: &str) -> Option<Hint> {
    let has = |v: &str| v.to_lowercase().contains(word);
    if item
        .pid
        .is_some_and(|pid| "pid".contains(word) || pid.to_string().contains(word))
    {
        Some(("匹配进程号", "PID match"))
    } else if has(&item.vendor) {
        Some(("匹配厂商", "Vendor match"))
    } else if has(&item.file) {
        Some(("匹配程序路径", "File match"))
    } else if has(&item.account) {
        Some(("匹配账户", "Account match"))
    } else if has(&item.description) {
        Some(("匹配描述", "Description match"))
    } else if has(&item.command) {
        Some(("匹配启动命令", "Command match"))
    } else {
        None
    }
}

pub(super) fn task(item: &Task, word: &str) -> Option<Hint> {
    let has = |v: &str| v.to_lowercase().contains(word);
    if has(&item.author) {
        Some(("匹配作者", "Author match"))
    } else if has(&item.principal) {
        Some(("匹配账户", "Account match"))
    } else if has(&item.description) {
        Some(("匹配描述", "Description match"))
    } else if item.actions.iter().any(|a| has(&a.path) || has(&a.kind)) {
        Some(("匹配执行操作", "Action match"))
    } else if item.actions.iter().any(|a| has(&a.args)) {
        Some(("匹配参数", "Argument match"))
    } else if item
        .triggers
        .iter()
        .any(|t| has(&t.kind) || has(&t.schedule))
    {
        Some(("匹配触发器", "Trigger match"))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winordo::model::{Program, Trigger};

    #[test]
    fn only_words_outside_both_lines_need_a_hint() {
        assert_eq!(missing_word("  ", "Network", "网络"), None);
        assert_eq!(missing_word("net 网络", "Network", "网络服务"), None);
        assert_eq!(
            missing_word("net 网络 foo", "Network", "网络服务"),
            Some("foo")
        );
    }

    #[test]
    fn names_the_matching_service_field_even_with_a_partial_pid() {
        let item = Service {
            command: "svchost.exe -k LocalServiceNoNetwork".into(),
            vendor: "Example".into(),
            pid: Some(3262),
            ..Default::default()
        };
        assert_eq!(service(&item, "network").unwrap().0, "匹配启动命令");
        assert_eq!(service(&item, "example").unwrap().0, "匹配厂商");
        assert_eq!(service(&item, "326").unwrap().0, "匹配进程号");
        assert_eq!(service(&item, "missing"), None);
    }

    #[test]
    fn task_hints_identify_the_source_without_echoing_arguments() {
        let task = Task {
            actions: vec![Program {
                args: "--report PrivateDetail".into(),
                ..Default::default()
            }],
            triggers: vec![Trigger {
                schedule: "Daily".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(self::task(&task, "private").unwrap().1, "Argument match");
        assert_eq!(self::task(&task, "daily").unwrap().1, "Trigger match");
    }
}
