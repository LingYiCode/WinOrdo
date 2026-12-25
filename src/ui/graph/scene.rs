//! Interpolate by service name, not row. Paging, collapsing a parent or
//! changing the shortest path can move a shared node to a different row.
use super::*;

#[derive(Clone)]
pub(super) struct Card {
    pub node: Node,
    pub pos: Pos,
    pub opacity: f32,
    pub openness: f32,
    pub leaving: bool,
}

#[derive(Clone, Default)]
pub(super) struct Scene {
    pub cards: HashMap<String, Card>,
    pub edges: HashMap<(String, String), f32>,
    pub zoom: f32,
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn travel(a: Pos, b: Pos, t: f32) -> Pos {
    point(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

/// Relative to a node's top left, shared by paint, hit testing and anchoring.
pub(super) fn junction(z: f32) -> Pos {
    point(px(W * z + Junction::at(z).offset), px(H * z / 2.))
}

impl Scene {
    pub fn project(
        layout: &Layout,
        center: Pos,
        offsets: &HashMap<String, Pos>,
        zoom: f32,
    ) -> Self {
        let mut cards = HashMap::with_capacity(layout.nodes.len());
        for n in &layout.nodes {
            let shift = offsets.get(&n.name).copied().unwrap_or_default();
            let x = (n.depth as f32 - (layout.columns - 1) as f32 / 2.) * DX - W / 2.;
            let y = (n.row - (layout.rows - 1) as f32 / 2.) * DY - H / 2.;
            let pos = center + point((px(x) + shift.x) * zoom, (px(y) + shift.y) * zoom);
            cards.insert(
                n.name.clone(),
                Card {
                    node: n.clone(),
                    pos,
                    opacity: 1.,
                    openness: if n.open { 1. } else { 0. },
                    leaving: false,
                },
            );
        }
        let edges = layout
            .edges
            .iter()
            .map(|&(a, b)| {
                (
                    (layout.nodes[a].name.clone(), layout.nodes[b].name.clone()),
                    1.,
                )
            })
            .collect();
        Self { cards, edges, zoom }
    }

    pub fn anchor_delta(&self, old: &Self, key: &str) -> Option<Pos> {
        let old_pos = old.cards.get(key)?.pos + junction(old.zoom);
        let new_pos = self.cards.get(key)?.pos + junction(self.zoom);
        Some(old_pos - new_pos)
    }

    pub fn shift(&mut self, delta: Pos) {
        for card in self.cards.values_mut() {
            card.pos += delta;
        }
    }

    pub fn animate(&mut self, old: &Self, progress: f32) {
        let z = self.zoom;
        if old.zoom > 0. {
            self.zoom = mix(old.zoom, z, progress);
        }
        // Interpolate the connector centres as well as card sizes. The
        // control stays still even when fit changes the diagram's scale.
        let now = junction(self.zoom);
        for (key, card) in &mut self.cards {
            if let Some(previous) = old.cards.get(key) {
                card.pos = travel(
                    previous.pos + junction(old.zoom),
                    card.pos + junction(z),
                    progress,
                ) - now;
                card.opacity = mix(previous.opacity, 1., progress);
                card.openness = mix(previous.openness, card.openness, progress);
            } else {
                let shift = if card.node.depth == 0 {
                    0.
                } else {
                    22. * self.zoom
                };
                card.pos.x -= px(shift * (1. - progress));
                card.opacity = progress;
            }
        }
        // The departing layer is paint-only. It cannot receive pointer
        // events or survive the final frame of the transition.
        for (key, previous) in &old.cards {
            if !self.cards.contains_key(key) {
                let mut card = previous.clone();
                card.leaving = true;
                card.opacity *= 1. - progress;
                card.pos.x -= px(22. * self.zoom * progress);
                self.cards.insert(key.clone(), card);
            }
        }
        for (edge, opacity) in &mut self.edges {
            *opacity = mix(
                old.edges.get(edge).copied().unwrap_or_default(),
                1.,
                progress,
            );
        }
        for (edge, opacity) in &old.edges {
            if !self.edges.contains_key(edge) {
                self.edges.insert(edge.clone(), (1. - progress) * opacity);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diagram(open: bool, zoom: f32) -> Scene {
        let graph = Graph::build(&[
            Service {
                name: "A".into(),
                dependencies: vec!["B".into()],
                ..Service::default()
            },
            Service {
                name: "B".into(),
                ..Service::default()
            },
        ]);
        let mut branches = Branches::new(&graph, "A", false);
        if !open {
            branches.toggle("A");
        }
        let layout = Layout::with_branches(&graph, "A", false, &branches, 5);
        Scene::project(&layout, point(px(480.), px(290.)), &HashMap::new(), zoom)
    }

    #[test]
    fn the_hit_target_does_not_drift_while_folding_and_changing_zoom() {
        let start = diagram(true, 0.77);
        let expected = start.cards["A"].pos + junction(start.zoom);
        for percent in 0..100 {
            let mut dest = diagram(false, 1.08);
            dest.shift(dest.anchor_delta(&start, "A").unwrap());
            dest.animate(&start, percent as f32 / 100.);
            let center = dest.cards["A"].pos + junction(dest.zoom);
            assert!(f32::from((center.x - expected.x).abs()) < 0.001);
            assert!(f32::from((center.y - expected.y).abs()) < 0.001);
            assert!(dest.cards["B"].leaving);
        }
    }

    #[test]
    fn a_compact_tree_can_fold_and_reopen_without_moving_the_pointer() {
        let services = [
            ("A", vec!["B", "C"]),
            ("B", vec![]),
            ("C", vec!["D", "E"]),
            ("D", vec!["F"]),
            ("E", vec![]),
            ("F", vec![]),
        ]
        .into_iter()
        .map(|(name, children)| Service {
            name: name.into(),
            dependencies: children.into_iter().map(String::from).collect(),
            ..Service::default()
        })
        .collect::<Vec<_>>();
        let graph = Graph::build(&services);
        let mut g = Diagram {
            branches: Branches::new(&graph, "A", false),
            ..Diagram::default()
        };
        let layout = |g: &Diagram| Layout::with_branches(&graph, "A", false, &g.branches, 3);
        let button = |s: &Scene| s.cards["C"].pos + junction(s.zoom);
        let compact = size(px(648.), px(268.));
        g.scene = g.positioned(&layout(&g), compact);
        let cursor = button(&g.scene);
        let initial_zoom = g.scene.zoom;
        assert!(initial_zoom < 0.8);
        for open in [false, true, false] {
            g.toggle("C");
            let tree = layout(&g);
            for _ in 0..3 {
                g.scene = g.positioned(&tree, compact);
                assert_eq!(g.scene.cards["C"].node.open, open);
                let delta = button(&g.scene) - cursor;
                assert!(delta.x.abs() < px(0.01) && delta.y.abs() < px(0.01));
            }
        }
        let folded = layout(&g);
        assert!(folded.fit(648., 268.) > initial_zoom);
        let mut resized = g.clone();
        let wide = size(px(970.), px(450.));
        assert_eq!(
            resized.positioned(&folded, wide).zoom,
            folded.fit(970., 450.)
        );
        g.fit();
        assert_eq!(g.positioned(&folded, compact).zoom, folded.fit(648., 268.));
    }

    #[test]
    fn a_mid_fade_reversal_restores_links_without_resetting_opacity() {
        let open = diagram(true, 1.);
        let mut close = diagram(false, 1.);
        close.animate(&open, 0.65);
        let previous = close.cards["B"].opacity;
        assert!((0.34..0.36).contains(&previous));
        let mut restored = diagram(true, 1.);
        restored.animate(&close, 0.);
        assert_eq!(restored.cards["B"].opacity, previous);
        assert_eq!(restored.cards["B"].pos, close.cards["B"].pos);
        assert_eq!(restored.edges, close.edges);
        assert!(!restored.cards["B"].leaving);
    }
}
