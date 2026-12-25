use winordo::{
    analysis::Graph,
    dependency::{Layout, PAGE_SIZE, initial_branches},
    model::Service,
};

fn svc(n: &str, deps: &[&str]) -> Service {
    Service {
        name: n.into(),
        dependencies: deps.iter().map(|v| v.to_string()).collect(),
        ..Default::default()
    }
}

#[test]
fn the_initial_diagram_uses_a_running_connected_service_when_available() {
    use winordo::{dependency::starting_service, model::State};
    let mut services = [
        svc("A", &[]),
        svc("B", &["D"]),
        svc("C", &["B"]),
        svc("D", &[]),
    ];
    services[1].state = State::Running;
    let graph = Graph::build(&services);
    assert_eq!(starting_service(&graph, &services, false), Some(1));
    assert_eq!(starting_service(&graph, &services, true), Some(1));
    assert_eq!(starting_service(&Graph::default(), &services, false), None);
}

#[test]
fn keeps_one_shared_node_and_a_finite_path_across_cycles() {
    let graph = Graph::build(&[
        svc("A", &["B", "C"]),
        svc("B", &["D"]),
        svc("C", &["D"]),
        svc("D", &["A"]),
    ]);
    let map = Layout::build(
        &graph,
        "A",
        false,
        &["B".to_string(), "C".into(), "D".into()].into(),
        0,
    );
    assert_eq!(map.nodes.len(), 4);
    assert!(map.edges.contains(&(2, 3)));
    assert!(map.edges.contains(&(3, 0)));
    assert_eq!(map.path(3), [0, 1, 3]);
    assert_eq!(map.rows, 2);
    assert_eq!(map.columns, 3);
    assert_eq!(graph.impact("A").len(), 3);
}

#[test]
fn aligns_parent_with_its_own_branch_without_overlapping_siblings() {
    let graph = Graph::build(&[
        svc("A", &["B", "C", "D"]),
        svc("B", &["E", "F"]),
        svc("C", &["G"]),
        svc("D", &[]),
    ]);
    let map = Layout::build(&graph, "A", false, &initial_branches(&graph, "A", false), 0);
    assert_eq!(map.rows, 4);
    assert_eq!(map.nodes[1].row, 0.5);
    assert_eq!(map.nodes[2].row, 2.);
    assert_eq!(map.nodes[3].row, 3.);
    for (i, a) in map.nodes.iter().enumerate() {
        for b in &map.nodes[i + 1..] {
            if a.depth == b.depth {
                assert!((a.row - b.row).abs() >= 1.);
            }
        }
    }
}

#[test]
fn paginates_wide_impact_without_losing_services_or_changing_counts() {
    let services: Vec<_> = (0..13).map(|i| svc(&format!("s{i}"), &["ROOT"])).collect();
    let graph = Graph::build(&services);
    let mut names = Vec::new();
    for page in 0..3 {
        let map = Layout::build(&graph, "ROOT", true, &Default::default(), page);
        assert_eq!(map.pages, 3);
        assert_eq!(map.nodes[0].count, 13);
        assert!(map.rows <= PAGE_SIZE);
        names.extend(map.nodes.into_iter().skip(1).map(|n| n.name));
    }
    assert_eq!(names, graph.impact("ROOT"));
    assert_eq!(
        Layout::build(&graph, "ROOT", true, &Default::default(), 19).page,
        2
    );
}

#[test]
fn leaves_an_isolated_service_at_the_center() {
    let layout = Layout::build(&Graph::default(), "A", false, &Default::default(), 0);
    assert_eq!((layout.rows, layout.columns, layout.pages), (1, 1, 1));
    assert!(layout.edges.is_empty());
    assert_eq!(layout.nodes[0].row, 0.);
}

#[test]
fn fits_the_same_tree_after_the_canvas_shrinks() {
    use winordo::dependency::{COLUMN, HEIGHT, ROW, WIDTH};
    let g = Graph::build(&[
        svc("A", &["B", "C"]),
        svc("B", &["X"]),
        svc("C", &["Y", "Z"]),
    ]);
    let tree = Layout::build(&g, "A", false, &initial_branches(&g, "A", false), 0);
    let normal = tree.fit(972., 450.);
    let small = tree.fit(650., 269.);
    assert!(small < normal);
    assert!((WIDTH + 2. * COLUMN) * small <= 650.);
    assert!((HEIGHT + 2. * ROW) * small <= 269.);
}

#[test]
fn finds_a_shortest_chain_even_beyond_the_current_page_and_through_a_cycle() {
    use winordo::dependency::Routes;
    let g = Graph::build(&[
        svc("A", &["B", "C", "D", "E", "F", "G"]),
        svc("B", &["K"]),
        svc("K", &["Z"]),
        svc("G", &["Z"]),
        svc("Z", &["A"]),
    ]);
    let all = Routes::all(&g, "A", false);
    let i = all.nodes.iter().position(|n| n.name == "Z").unwrap();
    let path = all.chain(i);
    assert_eq!(
        path.nodes.into_iter().map(|n| n.name).collect::<Vec<_>>(),
        ["A", "G", "Z"]
    );
    let reverse = Routes::all(&g, "Z", true);
    assert_eq!(
        reverse.nodes.iter().find(|n| n.name == "A").unwrap().depth,
        2
    );
    assert_eq!(reverse.nodes.iter().filter(|n| n.name == "Z").count(), 1);
}

#[test]
fn shorter_windows_can_show_three_impact_branches_at_readable_size() {
    let g = Graph::build(&[svc("A", &["B", "C", "D", "E", "F", "G"])]);
    let short = Layout::paged(&g, "A", false, &Default::default(), 1, 3);
    assert_eq!(short.pages, 2);
    assert_eq!(short.nodes[0].count, 6);
    assert!(short.fit(650., 267.) > 0.8);
}

#[test]
fn folding_the_root_keeps_the_childs_page_and_deeper_expansions() {
    use winordo::dependency::Branches;
    let graph = Graph::build(&[
        svc("A", &["B", "C"]),
        svc("B", &["B1", "B2", "B3", "B4", "B5", "B6", "B7"]),
        svc("B6", &["driver"]),
    ]);
    let mut branches = Branches::new(&graph, "A", false);
    let map = |state: &Branches| Layout::with_branches(&graph, "A", false, state, 3);
    branches.toggle("B");
    branches.set_page("B", 1);
    branches.toggle("B6");
    let expanded = map(&branches);
    assert_eq!(expanded.nodes[1].pages, 3);
    assert_eq!(expanded.nodes[1].page, 1);
    assert_eq!(expanded.nodes[0].count, 2);
    assert!(expanded.nodes.iter().any(|n| n.name == "driver"));
    assert!(!expanded.nodes.iter().any(|n| n.name == "B7"));
    branches.toggle("A");
    let closed = map(&branches);
    assert_eq!(closed.nodes.len(), 1);
    assert_eq!(closed.nodes[0].count, 2);
    assert!(!closed.nodes[0].open);
    assert!(closed.edges.is_empty());
    branches.toggle("A");
    let reopened = map(&branches);
    assert_eq!(reopened.nodes[1].page, 1);
    assert!(reopened.nodes.iter().any(|n| n.name == "driver"));
    branches.set_page("B", usize::MAX);
    let last = map(&branches);
    assert_eq!(last.nodes[1].page, 2);
    assert!(last.nodes.iter().any(|n| n.name == "B7"));
    assert_eq!(last.nodes[0].name, "A");
}

#[test]
fn buttons_fit_between_the_card_and_its_children_at_every_zoom() {
    use winordo::dependency::{COLUMN, Junction, WIDTH};
    for zoom in 47..=165 {
        let scale = zoom as f32 / 100.;
        let j = Junction::at(scale);
        assert!(j.offset >= j.hit_radius);
        assert!(j.radius < j.hit_radius);
        assert!(j.hit_radius >= 15.);
        assert!(j.offset + j.hit_radius < (COLUMN - WIDTH) * scale);
    }
}

#[test]
fn five_siblings_and_five_grandchildren_share_five_rows() {
    use winordo::dependency::Branches;
    let graph = Graph::build(&[
        svc("A", &["B", "C", "D", "E", "F"]),
        svc("D", &["D1", "D2", "D3", "D4", "D5", "D6"]),
    ]);
    let mut branches = Branches::new(&graph, "A", false);
    let before = Layout::with_branches(&graph, "A", false, &branches, 5);
    branches.toggle("D");
    let after = Layout::with_branches(&graph, "A", false, &branches, 5);
    assert_eq!((after.nodes.len(), after.columns, after.rows), (11, 3, 5));
    assert_eq!(before.fit(970., 448.), after.fit(970., 448.));
    assert_eq!(before.nodes[3].row, after.nodes[3].row);
    for column in [1, 2] {
        let rows: Vec<_> = after
            .nodes
            .iter()
            .filter(|n| n.depth == column)
            .map(|n| n.row)
            .collect();
        assert_eq!(rows, [0., 1., 2., 3., 4.]);
    }
}

#[test]
fn automatic_pan_reserves_the_outer_switch_and_moves_only_when_constrained() {
    use winordo::dependency::{COLUMN, Junction, WIDTH};
    let graph = Graph::build(&[svc("root", &["child"]), svc("child", &["leaf"])]);
    let map = Layout::build(&graph, "root", false, &Default::default(), 0);
    let zoom = map.fit(640., 390.);
    assert_eq!(map.constrain_pan((640., 390.), zoom, (5., 14.)), (5., 14.));
    let (x, y) = map.constrain_pan((640., 390.), zoom, (460., 420.));
    let junction = Junction::at(zoom);
    let right = 320. + (WIDTH + COLUMN) * zoom / 2. + x + junction.offset + junction.hit_radius;
    assert!(right <= 640. - 7.99);
    assert!(y < 195.);
}

#[test]
fn running_impact_includes_hidden_pages_and_counts_a_shared_dependent_once() {
    use winordo::{
        dependency::{Check, Survey},
        model::State,
    };
    let mut rows = vec![svc("Pivot", &["Shared"])];
    for i in 0..12 {
        rows.push(svc(&format!("child{i:02}"), &["Pivot"]));
    }
    rows.push(svc("Shared", &["child01", "child11"]));
    rows[0].state = State::Running;
    rows[12].state = State::Running;
    rows[13].state = State::Running;
    let map = Survey::build(&Graph::build(&rows), "Pivot", true, |n| {
        rows.iter().find(|s| s.name == n)
    });
    assert_eq!((map.total(), map.direct, map.flagged), (13, 12, 2));
    assert_eq!(map.checks[0], None);
    let paths = map
        .routes
        .nodes
        .iter()
        .zip(&map.checks)
        .filter(|(_, flag)| **flag == Some(Check::Running))
        .map(|(n, _)| n.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(paths, ["child11", "Shared"]);
    assert_eq!(map.routes.chain(13).nodes.len(), 3);
}

#[test]
fn prerequisite_review_separates_disabled_missing_stopped_and_unreadable_nodes() {
    use winordo::{
        dependency::{Check, Survey},
        model::{Availability, Startup, State},
    };
    let mut rows = vec![
        svc("root", &["a", "b", "c", "d", "unknown"]),
        svc("a", &[]),
        svc("b", &[]),
        svc("c", &[]),
        svc("d", &[]),
    ];
    rows[1].state = State::Running;
    rows[2].startup = Some(Startup::Disabled);
    rows[3].availability = Availability::Missing;
    rows[4].state = State::Stopped;
    let map = Survey::build(&Graph::build(&rows), "root", false, |n| {
        rows.iter().find(|s| s.name == n)
    });
    assert_eq!((map.total(), map.flagged), (5, 4));
    assert_eq!(
        map.checks,
        [
            None,
            None,
            Some(Check::Disabled),
            Some(Check::MissingFile),
            Some(Check::Stopped),
            Some(Check::Unknown)
        ]
    );
    assert_eq!(Check::for_node(None, true), None);
}
