use winordo::{model::Task, task_xml::*};

fn weekly() -> String {
    definition(
        Template::Weekly,
        r#"C:\Apps\研发 & QA\Plan.exe"#,
        r#"--report "测试<招聘>" & O'Brien"#,
        "2026-12-22 19:40",
    )
    .unwrap()
}

#[test]
fn weekly_template_preserves_special_characters_and_uses_the_right_weekday() {
    let xml = weekly();
    assert!(xml.contains("<Tuesday/>"));
    let mut parsed = Task::default();
    populate(&mut parsed, &xml).unwrap();
    assert_eq!(parsed.actions[0].path, r"C:\Apps\研发 & QA\Plan.exe");
    assert_eq!(parsed.actions[0].args, r#"--report "测试<招聘>" & O'Brien"#);
    assert_eq!(parsed.triggers[0].start, "2026-12-22T19:40:00");
    assert!(enabled(&xml).unwrap());
}

#[test]
fn accepts_scheduler_utf16_and_editor_utf8_including_boms() {
    for tag in ["UTF-16", "UTF-8", "UTF-16BE", "UTF-16LE"] {
        let xml = weekly().replace("UTF-16", tag);
        let bytes = encode(&xml).unwrap();
        assert_eq!(decode(&bytes).unwrap(), xml);
        if tag == "UTF-8" {
            let mut bom = vec![0xef, 0xbb, 0xbf];
            bom.extend(bytes);
            assert_eq!(decode(&bom).unwrap(), xml);
        } else {
            assert_eq!(decode(&bytes[2..]).unwrap(), xml);
            assert!(decode(&bytes[..bytes.len() - 1]).is_err());
        }
    }
}

#[test]
fn refuses_ambiguous_paths_and_malformed_dates() {
    for bad in [
        "",
        "Task",
        r"\..",
        r"\Folder\\Task",
        r"\Foo.",
        r"\task ",
        r"\folder\sub/Task",
        r"\Bad*",
        r"\c:",
        "\u{5c}nul\0",
    ] {
        assert!(validate_name(bad).is_err(), "{bad:?}");
    }
    assert!(validate_name(r"\工具\备份").is_ok());
    assert!(definition(Template::Once, "app.exe", "", "2027-02-29 10:00").is_err());
    assert!(definition(Template::Daily, "", "", "2026-01-01 10:00").is_err());
    assert!(definition(Template::Logon, "app.exe", "", "").is_ok());
}

#[test]
fn rejects_wrong_schema_external_entities_and_unbounded_xml() {
    assert!(decode(b"<Task><Actions/></Task>").is_err());
    let xml = weekly().replace(
        "<Task version",
        r#"<!DOCTYPE Task [<!ENTITY note "example">]><Task version"#,
    );
    assert!(decode(xml.as_bytes()).is_err());
    assert!(decode(&vec![0; MAX_XML * 2 + 1]).is_err());
    let nested = weekly().replace(
        "<Triggers>",
        &format!(
            "{}{}<Triggers>",
            "<nested>".repeat(130),
            "</nested>".repeat(130)
        ),
    );
    assert!(decode(nested.as_bytes()).is_err());
}

#[test]
fn refuses_registration_changes_that_cannot_be_recovered_from_xml() {
    for kind in ["Password", "InteractiveTokenOrPassword", " Password "] {
        assert!(validate_registration(&weekly().replace("InteractiveToken", kind)).is_err());
    }
    let acl=weekly().replace("<Triggers>","<RegistrationInfo><SecurityDescriptor>custom</SecurityDescriptor></RegistrationInfo><Triggers>");
    assert!(validate_registration(&acl).is_err());
    assert!(populate(&mut Task::default(), &acl).is_ok());
}

#[test]
fn distinguishes_trigger_enablement_from_global_task_enablement() {
    let xml = weekly();
    let trigger_off = xml.replacen("<Enabled>true", "<Enabled>false", 1);
    let task_off = xml.replace(
        "<Enabled>true</Enabled></Settings>",
        "<Enabled>false</Enabled></Settings>",
    );
    assert!(enabled(&trigger_off).unwrap());
    assert!(!enabled(&task_off).unwrap());
    assert_eq!(fingerprint(&xml, true), fingerprint(&task_off, true));
    assert_ne!(fingerprint(&xml, true), fingerprint(&trigger_off, true));
    assert!(verify_write(&xml, &trigger_off, true).is_err());
    assert!(verify_write(&xml, &task_off, false).is_err());
}

#[test]
fn scheduler_can_reorder_weekly_properties_without_changing_the_schedule() {
    let xml = weekly();
    let interval = "<WeeksInterval>1</WeeksInterval>";
    let reordered = xml
        .replace(interval, "")
        .replace("<ScheduleByWeek>", &format!("<ScheduleByWeek>{interval}"));
    assert_ne!(xml, reordered);
    verify_write(&reordered, &xml, true).unwrap();
    assert!(verify_write(&reordered, &xml.replace("Tuesday", "Thursday"), true).is_err());
}

#[test]
fn preserves_commands_and_account_fields_split_by_xml_comments() {
    let xml = weekly();
    let annotated = xml
        .replace("Plan.exe", "Pl<!-- file -->an.exe")
        .replace("--report", "--rep<!-- option -->ort")
        .replace(">true<", ">tr<!-- setting -->ue<");
    let mut task = Task::default();
    populate(&mut task, &annotated).unwrap();
    assert!(task.actions[0].path.ends_with("Plan.exe"));
    assert!(task.actions[0].args.starts_with("--report "));
    assert!(enabled(&annotated).unwrap());
    assert_eq!(fingerprint(&xml, true), fingerprint(&annotated, true));
    verify_write(&xml, &annotated, true).unwrap();
    let with_secret = xml.replace("InteractiveToken", "Pass<!-- account -->word");
    assert!(validate_registration(&with_secret).is_err());
}

#[test]
fn rejects_unexpected_privilege_or_account_on_readback() {
    let xml = weekly();
    let elevated = xml.replace("LeastPrivilege", "HighestAvailable");
    assert!(verify_write(&xml, &elevated, true).is_err());
    let explicit = xml.replace("<LogonType>", "<UserId>S-1-5-19</UserId><LogonType>");
    assert!(verify_write(&explicit, &explicit.replace("S-1-5-19", "S-1-5-18"), true).is_err());
    verify_write(&explicit, &explicit, true).unwrap();
}
