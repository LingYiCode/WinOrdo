//! The diagram always uses one node per SCM name, including cycles and
//! shared prerequisites. Coordinates are expressed in column and row units.
use crate::analysis::Graph;
use crate::model::{Origin, Service, State};
use std::collections::{BTreeSet, HashMap, VecDeque};

pub const PAGE_SIZE: usize = 5;
pub const WIDTH: f32 = 194.;
pub const HEIGHT: f32 = 78.;
pub const COLUMN: f32 = 272.;
pub const ROW: f32 = 108.;

/// Only for opening an unfiltered diagram without a selected service.
/// Prefer a running service with relationships in both directions, and
/// a second level that fits on screen. Keep the inventory order for ties.
pub fn starting_service(g: &Graph, services: &[Service], reverse: bool) -> Option<usize> {
    services
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let direct = g.neighbours(&s.name, reverse);
            if direct.is_empty() {
                return None;
            }
            let children = direct.iter().map(|name| g.neighbours(name, reverse).len());
            let rows = children.clone().map(|count| count.max(1)).sum::<usize>();
            let connected = !g.neighbours(&s.name, !reverse).is_empty();
            let score = (
                s.state == State::Running,
                connected,
                s.origin == Origin::Windows,
                direct.len() <= 3 && rows <= PAGE_SIZE && children.sum::<usize>() > 0,
                rows <= 3 && direct.len() >= 2,
                std::cmp::Reverse(rows.abs_diff(3)),
                std::cmp::Reverse(i),
            );
            Some((score, i))
        })
        .max_by_key(|p| p.0)
        .map(|p| p.1)
}

/// The switch sits on the outgoing branch, never on the service's status
/// row. Keep its hit area usable at the minimum zoom and clear of the child.
#[derive(Debug, Clone, Copy)]
pub struct Junction {
    pub offset: f32,
    pub radius: f32,
    pub hit_radius: f32,
}

impl Junction {
    pub fn at(zoom: f32) -> Self {
        Self {
            offset: (22. * zoom).clamp(15., 32.),
            radius: (9.5 * zoom).clamp(8., 13.),
            hit_radius: (16. * zoom).clamp(15., 21.),
        }
    }
}

/// Folding hides descendants without throwing away their open state or page.
/// Every branch, including the root, follows the same interaction rules.
#[derive(Clone, Debug, Default)]
pub struct Branches {
    expanded: BTreeSet<String>,
    pages: HashMap<String, usize>,
}

impl Branches {
    pub fn new(g: &Graph, root: &str, reverse: bool) -> Self {
        let mut expanded = initial_branches(g, root, reverse);
        expanded.insert(root.to_owned());
        Self {
            expanded,
            pages: HashMap::new(),
        }
    }

    pub fn toggle(&mut self, name: &str) {
        if !self.expanded.remove(name) {
            self.expanded.insert(name.to_owned());
        }
    }

    pub fn set_page(&mut self, name: &str, page: usize) {
        self.pages.insert(name.to_owned(), page);
    }

    fn node(
        &self,
        name: &str,
        depth: usize,
        parent: Option<usize>,
        count: usize,
        capacity: usize,
    ) -> Node {
        let pages = count.div_ceil(capacity).max(1);
        Node {
            name: name.to_owned(),
            depth,
            row: 0.,
            parent,
            count,
            open: count > 0 && self.expanded.contains(name),
            page: self.pages.get(name).copied().unwrap_or(0).min(pages - 1),
            pages,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Node {
    pub name: String,
    pub depth: usize,
    pub row: f32,
    pub parent: Option<usize>,
    pub count: usize,
    pub open: bool,
    pub page: usize,
    pub pages: usize,
}

#[derive(Debug)]
pub struct Layout {
    pub nodes: Vec<Node>,
    /// Edges run outward from the pivot in the chosen traversal.
    pub edges: Vec<(usize, usize)>,
    pub columns: usize,
    pub rows: usize,
    pub page: usize,
    pub pages: usize,
}

/// Reveal two levels by default only when this still fits a small diagram.
pub fn initial_branches(g: &Graph, root: &str, reverse: bool) -> BTreeSet<String> {
    let direct = g.neighbours(root, reverse);
    if direct.len() > PAGE_SIZE
        || direct
            .iter()
            .map(|name| g.neighbours(name, reverse).len().max(1))
            .sum::<usize>()
            > PAGE_SIZE
    {
        return BTreeSet::new();
    }
    direct
        .iter()
        .filter(|name| !g.neighbours(name, reverse).is_empty())
        .cloned()
        .collect()
}

impl Layout {
    /// Fit the current canvas, including when the system changes DPI.
    /// Keep a readable minimum for exceptionally deep graphs, then allow pan.
    pub fn fit(&self, width: f32, height: f32) -> f32 {
        let margin = if self.last_column_has_button() {
            94.
        } else {
            48.
        };
        ((width - margin) / (WIDTH + COLUMN * (self.columns - 1) as f32))
            .min((height - 26.) / (HEIGHT + ROW * (self.rows - 1) as f32))
            .clamp(0.47, 1.08)
    }

    fn last_column_has_button(&self) -> bool {
        self.nodes
            .iter()
            .any(|n| n.depth + 1 == self.columns && n.count > 0)
    }

    /// In auto-fit mode keep the clicked junction under the pointer, moving
    /// only as far as needed to reveal the newly laid out branch. If the
    /// whole tree cannot fit, keep the pointer's anchor and allow panning.
    pub fn constrain_pan(&self, canvas: (f32, f32), zoom: f32, pan: (f32, f32)) -> (f32, f32) {
        let j = Junction::at(zoom);
        let tail = if self.last_column_has_button() {
            j.offset + j.hit_radius
        } else {
            0.
        };
        let x = (canvas.0 - (WIDTH + COLUMN * (self.columns - 1) as f32) * zoom) / 2. - 8.;
        let y = (canvas.1 - (HEIGHT + ROW * (self.rows - 1) as f32) * zoom) / 2. - 8.;
        (
            if 2. * x >= tail {
                pan.0.clamp(-x, x - tail)
            } else {
                pan.0
            },
            if y >= 0. { pan.1.clamp(-y, y) } else { pan.1 },
        )
    }

    pub fn build(
        g: &Graph,
        root: &str,
        reverse: bool,
        expanded: &BTreeSet<String>,
        page: usize,
    ) -> Self {
        Self::paged(g, root, reverse, expanded, page, PAGE_SIZE)
    }

    pub fn paged(
        g: &Graph,
        root: &str,
        reverse: bool,
        expanded: &BTreeSet<String>,
        page: usize,
        capacity: usize,
    ) -> Self {
        let mut branches = Branches {
            expanded: expanded.clone(),
            ..Branches::default()
        };
        branches.expanded.insert(root.to_owned());
        branches.set_page(root, page);
        Self::with_branches(g, root, reverse, &branches, capacity)
    }

    pub fn with_branches(
        g: &Graph,
        root: &str,
        reverse: bool,
        branches: &Branches,
        capacity: usize,
    ) -> Self {
        let capacity = capacity.max(1);
        let first = branches.node(root, 0, None, g.neighbours(root, reverse).len(), capacity);
        let page = first.page;
        let pages = first.pages;
        let mut nodes = vec![first];
        let mut ids = HashMap::from([(root.to_owned(), 0)]);
        let mut edges = Vec::new();
        let mut tree: Vec<Vec<usize>> = vec![Vec::new()];
        let mut index = 0;
        let mut columns = 1;
        while index < nodes.len() {
            if nodes[index].open {
                let depth = nodes[index].depth + 1;
                let children = g.neighbours(&nodes[index].name, reverse);
                let start = nodes[index].page * capacity;
                for child in children.iter().skip(start).take(capacity) {
                    let id = if let Some(&existing) = ids.get(child) {
                        existing
                    } else {
                        let next = nodes.len();
                        ids.insert(child.clone(), next);
                        tree[index].push(next);
                        tree.push(Vec::new());
                        columns = columns.max(depth + 1);
                        nodes.push(branches.node(
                            child,
                            depth,
                            Some(index),
                            g.neighbours(child, reverse).len(),
                            capacity,
                        ));
                        next
                    };
                    edges.push((index, id));
                }
            }
            index += 1;
        }
        // Every subtree needs a span equal to the sum of its leaf spans.
        // The forward pass centers parents on those spans. Back edges are
        // deliberately excluded so that cycles cannot inflate the layout.
        let mut spans = vec![1; nodes.len()];
        for i in (0..nodes.len()).rev() {
            spans[i] = tree[i].iter().map(|&j| spans[j]).sum::<usize>().max(1);
        }
        let rows = if spans[0] > capacity {
            Self::pack_layers(&mut nodes, &tree, columns)
        } else {
            let mut offsets = vec![0; nodes.len()];
            for (i, children) in tree.iter().enumerate() {
                let mut top = offsets[i];
                nodes[i].row = top as f32 + (spans[i] - 1) as f32 * 0.5;
                for &j in children {
                    offsets[j] = top;
                    top += spans[j];
                }
            }
            spans[0]
        };
        Self {
            nodes,
            edges,
            columns,
            rows,
            page,
            pages,
        }
    }

    /// On a crowded diagram reuse empty space in the neighbouring columns.
    /// Children stay in breadth-first order. Centre each sibling group on its
    /// parent, reserving at least one row per remaining node in this column.
    fn pack_layers(nodes: &mut [Node], tree: &[Vec<usize>], columns: usize) -> usize {
        let mut remaining = vec![0; columns];
        for n in nodes.iter() {
            remaining[n.depth] += 1_usize;
        }
        let rows = remaining.iter().copied().max().unwrap_or(1);
        let mut next = vec![0.; columns];
        nodes[0].row = (rows - 1) as f32 * 0.5;
        for (parent, children) in tree.iter().enumerate() {
            if children.is_empty() {
                continue;
            }
            let col = nodes[parent].depth + 1;
            let center = nodes[parent].row - (children.len() - 1) as f32 * 0.5;
            let last = (rows - remaining[col]) as f32;
            let start = center.clamp(next[col], last);
            for (i, &child) in children.iter().enumerate() {
                nodes[child].row = start + i as f32;
            }
            remaining[col] -= children.len();
            next[col] = start + children.len() as f32;
        }
        rows
    }

    /// A shortest visible chain to the selected node. Cross-links are
    /// preserved in edges but do not lengthen the breadcrumb path.
    pub fn path(&self, index: usize) -> Vec<usize> {
        let mut path = Vec::new();
        let mut curr = Some(index);
        while let Some(i) = curr.filter(|i| *i < self.nodes.len()) {
            path.push(i);
            curr = self.nodes[i].parent;
        }
        path.reverse();
        path
    }
}

/// Breadth-first routes across all branches, independent of collapsed nodes
/// and of the small number of branches currently visible on the canvas.
#[derive(Clone, Debug)]
pub struct Routes {
    pub nodes: Vec<Step>,
}

#[derive(Clone, Debug)]
pub struct Step {
    pub name: String,
    pub depth: usize,
    parent: Option<usize>,
}

impl Routes {
    pub fn all(graph: &Graph, root: &str, reverse: bool) -> Self {
        let mut queue = VecDeque::from([0]);
        let mut nodes = vec![Step {
            name: root.to_owned(),
            depth: 0,
            parent: None,
        }];
        let mut seen = BTreeSet::from([root.to_owned()]);
        while let Some(i) = queue.pop_front() {
            let depth = nodes[i].depth + 1;
            for name in graph.neighbours(&nodes[i].name, reverse) {
                if seen.insert(name.clone()) {
                    queue.push_back(nodes.len());
                    nodes.push(Step {
                        name: name.clone(),
                        depth,
                        parent: Some(i),
                    });
                }
            }
        }
        Self { nodes }
    }

    pub fn chain(&self, index: usize) -> Layout {
        let mut ids = Vec::new();
        let mut curr = Some(if index < self.nodes.len() { index } else { 0 });
        while let Some(i) = curr {
            ids.push(i);
            curr = self.nodes[i].parent;
        }
        ids.reverse();
        let columns = ids.len();
        let nodes = ids
            .into_iter()
            .enumerate()
            .map(|(depth, i)| Node {
                name: self.nodes[i].name.clone(),
                depth,
                row: 0.,
                parent: depth.checked_sub(1),
                count: 0,
                open: false,
                page: 0,
                pages: 1,
            })
            .collect();
        Layout {
            nodes,
            columns,
            rows: 1,
            edges: (1..columns).map(|i| (i - 1, i)).collect(),
            page: 0,
            pages: 1,
        }
    }
}

/// Operational questions about a relationship, independent of which nodes
/// happen to be visible in the current layout. A stopped demand-start service
/// can be entirely normal. None of these flags establish a failure cause.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Check {
    Running,
    MissingFile,
    Disabled,
    Paused,
    Stopped,
    Unknown,
}

impl Check {
    pub fn for_node(service: Option<&Service>, reverse: bool) -> Option<Self> {
        use crate::model::{Availability, Startup};
        if reverse {
            return service
                .is_some_and(|s| s.state == State::Running)
                .then_some(Self::Running);
        }
        let Some(s) = service else {
            return Some(Self::Unknown);
        };
        match (s.availability, s.startup, s.state) {
            (Availability::Missing, _, _) => Some(Self::MissingFile),
            (_, Some(Startup::Disabled), _) => Some(Self::Disabled),
            (_, _, State::Paused) => Some(Self::Paused),
            (_, _, State::Stopped) => Some(Self::Stopped),
            (_, _, State::Unknown) => Some(Self::Unknown),
            _ if s.config_error.is_some() => Some(Self::Unknown),
            _ => None,
        }
    }
}

/// One shortest path per distinct service, whether or not its branch was
/// expanded. The root itself is never included in the counts or the list.
#[derive(Debug)]
pub struct Survey {
    pub routes: Routes,
    pub reverse: bool,
    pub direct: usize,
    pub flagged: usize,
    pub checks: Vec<Option<Check>>,
}

impl Survey {
    pub fn build<'a>(
        g: &Graph,
        root: &str,
        reverse: bool,
        service: impl Fn(&str) -> Option<&'a Service>,
    ) -> Self {
        let routes = Routes::all(g, root, reverse);
        let mut direct = 0;
        let mut flagged = 0;
        let checks = routes
            .nodes
            .iter()
            .map(|node| {
                if node.depth == 0 {
                    return None;
                }
                direct += usize::from(node.depth == 1);
                let check = Check::for_node(service(&node.name), reverse);
                flagged += usize::from(check.is_some());
                check
            })
            .collect();
        Self {
            routes,
            reverse,
            direct,
            flagged,
            checks,
        }
    }

    pub fn total(&self) -> usize {
        self.routes.nodes.len().saturating_sub(1)
    }
}
