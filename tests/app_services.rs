use winordo::{
    launch::{Catalog, Match, Results, Source, lookup_input, program},
    model::*,
};

fn service(name: &str, file: &str) -> Service {
    Service {
        name: name.into(),
        file: file.into(),
        ..Default::default()
    }
}

fn index(services: Vec<Service>) -> Catalog {
    let data = Inventory {
        services,
        ..Default::default()
    };
    Catalog::build(&data, r"C:\Windows", str::to_owned)
}

fn related(results: &Results) -> Vec<(usize, Match)> {
    results
        .hits
        .iter()
        .filter_map(|h| {
            let Source::Service(n) = h.source else {
                return None;
            };
            (results.app_section(h) == 0).then_some((n, h.relation))
        })
        .collect()
}

#[test]
fn the_desktop_client_finds_its_separate_service_in_programdata() {
    let catalog = index(vec![
        Service {
            display: "Clash Verge Service".into(),
            state: State::Running,
            startup: Some(Startup::Automatic),
            ..service(
                "clash_verge_service",
                r"C:\ProgramData\clash-verge-service\bin\clash-verge-service.exe",
            )
        },
        service(
            "unrelated",
            r"C:\ProgramData\other\clash-verge-pro-service.exe",
        ),
    ]);
    let client = r"C:\Program Files\Clash Verge\clash-verge.exe";
    assert!(catalog.find(client).unwrap().hits.is_empty());
    for input in [client, "CLASH-VERGE.exe"] {
        let result = catalog.find_app(input, "", "").unwrap();
        assert_eq!(related(&result), [(0, Match::AppName)]);
        assert_eq!(result.exact, 0);
        assert!(result.visible(1, true).is_empty());
    }
}

#[test]
fn shows_every_service_once_including_disabled_stopped_and_shared_modules() {
    let main = r"D:\Apps\Blue Widget\bin\widget.exe";
    let catalog = index(vec![
        Service {
            state: State::Running,
            command: main.into(),
            ..service("BlueWidgetService", main)
        },
        Service {
            startup: Some(Startup::Disabled),
            state: State::Stopped,
            ..service("storage", r"D:\Apps\Blue Widget\workers\store.exe")
        },
        Service {
            command: r"C:\Windows\System32\svchost.exe".into(),
            ..service("hosted", r"d:\apps\blue widget\shared\plugin.dll")
        },
        service("BlueWidgetUpdater", r"C:\ProgramData\Blue\up.exe"),
        service("sibling", r"D:\Apps\Blue Widget Pro\bin\agent.exe"),
        service("same_name", r"F:\Old\Widget.exe"),
    ]);
    let result = catalog.find_app(main, "Blue Widget", "Acme").unwrap();
    assert_eq!(
        related(&result),
        [
            (0, Match::SamePath),
            (1, Match::SameFolder),
            (2, Match::SameFolder),
            (3, Match::AppName)
        ]
    );
    assert!(result.hits[2].module);
    assert_eq!(result.exact, 1);
    assert_eq!(result.hits.len(), 5);
    assert_eq!(result.app_section(&result.hits[4]), 1);
    assert_eq!(result.hits[4].relation, Match::DifferentPath);
}

#[test]
fn uses_file_metadata_for_opaque_names_but_never_just_the_publisher() {
    let catalog = index(vec![
        Service {
            product: "Sun-Flower".into(),
            vendor: "Acme".into(),
            ..service("Things", r"D:\Data\xy00.exe")
        },
        Service {
            product: "Other Suite".into(),
            vendor: "Acme".into(),
            ..service("Another", r"D:\Data\xy01.exe")
        },
        Service {
            product: "Sun Flower".into(),
            vendor: "Different".into(),
            ..service("SunFlowerSvc", r"D:\Data\xy02.exe")
        },
        Service {
            display: "向日葵 后台服务".into(),
            config_error: Some("access denied".into()),
            ..Service::default()
        },
    ]);
    let client = r"D:\Apps\Plants\client.exe";
    let result = catalog.find_app(client, "Sun Flower", "Acme").unwrap();
    assert_eq!(related(&result), [(0, Match::SameProduct)]);
    let result = catalog.find_app(client, "向日葵", "Acme").unwrap();
    assert_eq!(related(&result), [(3, Match::AppName)]);
}

#[test]
fn shared_folders_windows_products_and_generic_names_do_not_group_unrelated_services() {
    for dir in [
        r"C:",
        r"C:\Windows\System32",
        r"C:\Program Files",
        r"C:\ProgramData",
        r"C:\Tools",
        r"C:\Users\Example",
        r"C:\Users\Example\Desktop",
        r"C:\Users\Example\AppData\Local\Temp",
    ] {
        let catalog = index(vec![
            Service {
                product: "Microsoft® Windows® Operating System".into(),
                ..service("UpdateService", &format!(r"{dir}\another.exe"))
            },
            service("Client", r"D:\Backups\engine.exe"),
        ]);
        for name in ["update", "client", "svchost", "service", "agent"] {
            let app = format!(r"{dir}\{name}.exe");
            let result = catalog
                .find_app(
                    &app,
                    "Microsoft® Windows® Operating System",
                    "Microsoft Corporation",
                )
                .unwrap();
            assert!(related(&result).is_empty(), "{app} produced {result:?}");
        }
    }
}

#[test]
fn an_argument_task_or_description_never_becomes_a_service_association() {
    let app = r"D:\App\SunFlower\sunflower.exe";
    let data = Inventory {
        services: vec![Service {
            description: "SunFlowerService".into(),
            command: format!(r#"C:\Other\helper.exe "{app}""#),
            ..service("helper", r"C:\Other\helper.exe")
        }],
        tasks: vec![Task {
            actions: vec![Program {
                kind: "Exec".into(),
                path: app.into(),
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let catalog = Catalog::build(&data, "", |s| {
        s.split(' ').next().unwrap_or_default().to_string()
    });
    let found = catalog.find_app(app, "", "").unwrap();
    assert!(related(&found).is_empty());
    assert_eq!(found.hits.len(), 1);
    assert_eq!(found.app_section(&found.hits[0]), 2);
}

#[test]
fn only_absolute_local_shortcuts_are_explicit_inputs_not_program_names() {
    let shortcut = r"C:\Users\Public\Desktop\我的 应用.LNK";
    assert_eq!(lookup_input(&format!(r#""{shortcut}""#)), Some(shortcut));
    assert!(program(shortcut).is_none());
    for rejected in [
        "client.lnk",
        r"\\host\share\link.lnk",
        r"C:\Temp\..\foo.lnk",
        r"C:\Temp\a.lnk:other.lnk",
        r"D:\a.ico",
        r"D:\a.url",
        r#"C:\foo.lnk" /run"#,
    ] {
        assert!(lookup_input(rejected).is_none(), "{rejected}");
    }
}

#[test]
fn finds_a_service_by_its_dedicated_folder_even_if_its_file_has_a_generic_name() {
    let catalog = index(vec![
        service(
            "Service0001",
            r"C:\ProgramData\Sky Desk Service\bin\x64\worker.exe",
        ),
        service("Service0002", r"C:\ProgramData\Sky Desk Pro\bin\worker.exe"),
        service("Service0003", r"C:\ProgramData\SkyDesk2\worker.exe"),
    ]);
    let results = catalog
        .find_app(r"C:\Program Files\SkyDesk\SkyDesk-Client.exe", "", "")
        .unwrap();
    assert_eq!(related(&results), [(0, Match::FolderName)]);
}

#[test]
fn short_acronyms_need_corroborating_evidence_and_sibling_products_stay_separate() {
    let catalog = index(vec![
        service("XYZService", r"D:\Tools\XYZService.exe"),
        service(
            "XYZUpdater",
            r"C:\Program Files\Vendor\Different\worker.exe",
        ),
        service("opaque", r"C:\Program Files\Vendor\Unrelated\child.exe"),
        Service {
            vendor: "XYZ Software".into(),
            product: "XYZ".into(),
            ..service("old", r"E:\Previous\xyz.exe")
        },
    ]);
    let results = catalog
        .find_app(r"C:\Program Files\Vendor\XYZ.exe", "XYZ", "XYZ Software")
        .unwrap();
    assert_eq!(related(&results), [(0, Match::AppName)]);
    assert_eq!(results.hits.len(), 2);
    assert_eq!(results.hits[1].relation, Match::DifferentPath);
    assert_eq!(results.app_section(&results.hits[1]), 1);
}
