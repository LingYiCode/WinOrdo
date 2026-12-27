//! Directed, zoomable service dependencies. The arrows always point to
//! prerequisites, including when traversing toward dependents.
use super::*;
use gpui::{
    AnyElement, Hsla, MouseButton, PathBuilder, Pixels, Point, canvas, point, uniform_list,
};
use gpui_kit::{
    base::ElementExt,
    component::{scroll::Scrollbar, tooltip::Tooltip},
};
use std::{cell::Cell, rc::Rc, time::Instant};
use winordo::dependency::{self, Branches, Junction, Layout, Node, Survey};

mod inspect;
pub(super) use inspect::Directory;
use std::sync::Arc;
mod scene;
use scene::{Card, Scene, junction};

use winordo::dependency::{COLUMN as DX, HEIGHT as H, ROW as DY, WIDTH as W};
type Pos = Point<Pixels>;

const SIDEBAR_GAP_REM: f32 = 0.75;
const LEGEND_GAP_REM: f32 = 0.5;
const MIN_ZOOM: f32 = 0.50;
const MAX_ZOOM: f32 = 1.65;

fn sidebar_width(compact: bool) -> f32 {
    if compact { 186. } else { 226. }
}

fn keep_control_focus(keyboard: bool, can_repeat: bool) -> bool {
    keyboard && can_repeat
}

fn adjacent_page(page: usize, pages: usize, forward: bool) -> Option<usize> {
    if forward {
        page.checked_add(1).filter(|&next| next < pages)
    } else {
        page.checked_sub(1)
    }
}

struct GraphFrame {
    inline: bool,
    header: f32,
    selection: f32,
    canvas: gpui::Size<Pixels>,
}

/// Use the same rows for the first fit and the rendered panel. Switch to a
/// single-line footer when the usual three rows would hit the zoom floor.
fn graph_frame(outer: gpui::Size<Pixels>, rem: Pixels, compact: bool, short: bool) -> GraphFrame {
    let spacing = design::page_spacing(compact, short);
    let bars = design::TITLE_BAR_HEIGHT + design::NAV_HEIGHT + design::FOOTER_HEIGHT;
    let heading = (design::HEADING + design::LEADING).max(design::CONTROL_HEIGHT);
    let page = spacing.top + heading + spacing.gap + design::PAGE_PADDING_BOTTOM;
    let legend = px(design::CAPTION + design::LEADING) + rem * LEGEND_GAP_REM;
    // Two panel borders on each axis and two horizontal dividers.
    let horizontal = 2. * spacing.side + sidebar_width(compact) + 2.;
    let available = outer.height - px(bars + page + 4.);
    let (header, selection) = (47., 53.);
    let regular = available - px(header + selection) - legend;
    // Layout::fit reserves 13 px above and below the tree.
    let inline = regular < px((H + 2. * DY) * MIN_ZOOM + 26.);
    let (header, selection, legend) = if inline {
        (32., 26., px(0.))
    } else {
        (header, selection, legend)
    };
    GraphFrame {
        inline,
        header,
        selection,
        canvas: size(
            outer.width - px(horizontal) - rem * SIDEBAR_GAP_REM,
            available - px(header + selection) - legend,
        ),
    }
}

#[derive(Default, Clone)]
pub(super) struct Diagram {
    reverse: bool,
    root: String,
    branches: Branches,
    offsets: HashMap<String, Pos>,
    pan: Pos,
    dragging: Option<(Option<String>, Pos)>,
    manual: Option<f32>,
    held_scale: Option<(gpui::Size<Pixels>, f32)>,
    zoom: f32,
    focus: Option<String>,
    hover: Option<String>,
    viewport: Rc<Cell<Bounds<Pixels>>>,
    scene: Scene,
    from: Scene,
    anchor: Option<String>,
    changed: Option<Instant>,
    browser: Option<Browser>,
}

#[derive(Clone)]
struct Browser {
    query: String,
    survey: Arc<Survey>,
    checked_only: bool,
    saved: Box<Diagram>,
    matches: Vec<usize>,
    current: usize,
}

impl Diagram {
    pub(super) fn reverse(&self) -> bool {
        self.reverse
    }
    pub(super) fn browsing(&self) -> bool {
        self.browser.is_some()
    }
    pub(super) fn bookmark(&self) -> Box<Self> {
        Box::new(Self {
            reverse: self.reverse,
            browser: self.browser.clone(),
            root: self.root.clone(),
            branches: self.branches.clone(),
            offsets: self.offsets.clone(),
            pan: self.pan,
            manual: self.manual,
            held_scale: self.held_scale,
            focus: self.focus.clone(),
            viewport: self.viewport.clone(),
            ..Self::default()
        })
    }

    pub(super) fn reset(&mut self) {
        *self = Self {
            reverse: self.reverse,
            viewport: self.viewport.clone(),
            ..Self::default()
        };
    }

    fn begin(&mut self) {
        if !self.scene.cards.is_empty() {
            self.from = std::mem::take(&mut self.scene);
        }
        self.anchor = None;
        self.changed = Some(Instant::now());
        self.hover = None;
    }

    fn fit(&mut self) {
        self.begin();
        self.manual = None;
        self.held_scale = None;
        self.pan = Pos::default();
        self.offsets.clear();
    }

    fn change_page(&mut self, name: &str, page: usize) {
        self.begin();
        self.branches.set_page(name, page);
        self.anchor = Some(name.to_owned());
        self.focus = Some(name.to_owned());
    }

    // The rendered scale catches up to a manual step on the next frame.
    fn target_zoom(&self) -> f32 {
        self.manual.unwrap_or(self.zoom)
    }

    fn can_magnify(&self, increase: bool) -> bool {
        let zoom = self.target_zoom();
        zoom > 0.
            && if increase {
                zoom < MAX_ZOOM
            } else {
                zoom > MIN_ZOOM
            }
    }

    fn magnify(&mut self, delta: f32, mouse: Option<Pos>) {
        // Automatic fit may go below the manual minimum. A wheel-down event
        // must not zoom the graph in or turn auto-fit into a manual scale.
        let zoom = self.target_zoom();
        if zoom <= 0. || (delta != 0. && !self.can_magnify(delta > 0.)) {
            return;
        }
        let z = (zoom + delta).clamp(MIN_ZOOM, MAX_ZOOM);
        let anchor = mouse
            .map(|p| p - self.viewport.get().center())
            .unwrap_or_default();
        let shift = self.pan - anchor;
        self.pan = point(shift.x * (z / zoom), shift.y * (z / zoom)) + anchor;
        self.manual = Some(z);
        self.changed = None;
    }

    fn prepare(
        &mut self,
        g: &Graph,
        root: &str,
        window: &mut Window,
        initial_canvas: gpui::Size<Pixels>,
        short: bool,
        reduce_motion: bool,
    ) -> Layout {
        if self.root != root {
            self.reset();
            self.root = root.to_owned();
            self.branches = Branches::new(g, root, self.reverse);
            self.begin();
        }
        let layout = if let Some(browser) = &self.browser {
            browser
                .survey
                .routes
                .chain(browser.matches.get(browser.current).copied().unwrap_or(0))
        } else {
            Layout::with_branches(
                g,
                root,
                self.reverse,
                &self.branches,
                if short { 3 } else { dependency::PAGE_SIZE },
            )
        };
        if self
            .focus
            .as_ref()
            .is_some_and(|n| !layout.nodes.iter().any(|v| &v.name == n))
        {
            self.focus = None;
        }
        let mut bounds = self.viewport.get().size;
        if bounds.width <= px(0.) || bounds.height <= px(0.) {
            bounds = initial_canvas;
        }
        #[cfg(feature = "frame-metrics")]
        let anchored = self.anchor.is_some();
        let mut next = self.positioned(&layout, bounds);
        let elapsed = self.changed.map(|start| start.elapsed().as_secs_f32());
        let progress = elapsed.filter(|_| !reduce_motion).map_or(1., |seconds| {
            (seconds * 1000. / design::BRANCH_TIME as f32).min(1.)
        });
        #[cfg(feature = "frame-metrics")]
        if elapsed.is_some() {
            super::metrics::branch(anchored, progress);
        }
        if progress < 1. {
            next.animate(&self.from, motion::ease(progress));
            window.request_animation_frame();
        } else {
            self.changed = None;
            self.from = Scene::default();
        }
        self.zoom = next.zoom;
        self.scene = next;
        layout
    }

    fn positioned(&mut self, layout: &Layout, bounds: gpui::Size<Pixels>) -> Scene {
        let canvas = (f32::from(bounds.width), f32::from(bounds.height));
        let center = point(bounds.width / 2., bounds.height / 2.);
        let anchor = self.anchor.take();
        let fit = layout.fit(canvas.0, canvas.1);
        if anchor.is_some() || self.held_scale.is_some_and(|(size, _)| size != bounds) {
            self.held_scale = None;
        }
        let project = |z| {
            let scene = Scene::project(layout, center + self.pan, &self.offsets, z);
            let mut pan = self.pan;
            if let Some(name) = &anchor
                && let Some(delta) = scene.anchor_delta(&self.from, name)
            {
                pan += delta;
            }
            // Respect explicit panning, zooming and node drags.
            let constrained = if self.manual.is_none() && self.offsets.is_empty() {
                let (x, y) = layout.constrain_pan(canvas, z, (pan.x.into(), pan.y.into()));
                // Even when the standard pan inset doesn't fit, keep whole
                // cards visible after re-opening a branch at minimum zoom.
                let margin = (canvas.1 - (H + DY * (layout.rows - 1) as f32) * z) / 2.;
                let y = if margin >= 0. {
                    y.clamp(-margin, margin)
                } else {
                    y
                };
                point(px(x), px(y))
            } else {
                pan
            };
            (scene, constrained, constrained != pan)
        };
        let auto = self.held_scale.map_or(fit, |(_, scale)| scale.min(fit));
        let (mut next, mut pan, moved) = project(self.manual.unwrap_or(auto));
        // On a narrow canvas removing a column can make auto-fit enlarge
        // the tree and push the new + away from the cursor. Keep the old
        // scale in that case, until another branch action, resize or Fit.
        if moved && anchor.is_some() && self.from.zoom > 0. && self.from.zoom < auto {
            (next, pan, _) = project(self.from.zoom);
            self.held_scale = Some((bounds, self.from.zoom));
        }
        if pan != self.pan {
            next.shift(pan - self.pan);
            self.pan = pan;
        }
        next
    }

    fn toggle(&mut self, name: &str) {
        if self.browsing()
            || !self
                .scene
                .cards
                .get(name)
                .is_some_and(|c| !c.leaving && c.node.count > 0)
        {
            return;
        }
        self.begin();
        self.branches.toggle(name);
        self.anchor = Some(name.to_owned());
        self.focus = Some(name.to_owned());
    }

    pub(super) fn toggle_focused(&mut self) {
        let key = self.focus.as_ref().unwrap_or(&self.root).clone();
        self.toggle(&key);
    }
}

impl Shell {
    fn center_service(&mut self, key: String, w: &mut Window, cx: &mut Cx) {
        self.visits.push(self.current_view(cx));
        self.navigate(Page::Graph, w, cx);
        self.selected = Some(Target::Service(key));
        self.graph.reset();
        self.scroll_selection();
    }

    pub(super) fn show_graph(&mut self, w: &mut Window, cx: &mut Cx) {
        let selected = self.selected.clone();
        self.navigate(Page::Graph, w, cx);
        if matches!(selected, Some(Target::Service(_))) {
            self.selected = selected;
        }
        self.graph.reset();
        self.scroll_selection();
    }

    pub(super) fn show_impact(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.page != Page::Graph {
            self.graph.reverse = true;
        }
        if matches!(self.selected, Some(Target::Service(_))) {
            self.show_graph(w, cx);
        } else {
            self.navigate(Page::Graph, w, cx);
        }
        self.graph.reverse = true;
    }

    pub(super) fn graph_tools(&self, cx: &Cx) -> Vec<AnyElement> {
        let zoom = if self.graph.zoom > 0. {
            self.graph.zoom
        } else {
            1.
        };
        let c = self.c;
        let magnify = |increase: bool| {
            let (id, label, glyph, delta) = if increase {
                ("zoom-in", self.t("放大", "Zoom in"), I::ZoomIn, 0.1)
            } else {
                ("zoom-out", self.t("缩小", "Zoom out"), I::ZoomOut, -0.1)
            };
            let enabled = self.graph.can_magnify(increase);
            let hint = format!("{label}  ·  {}", self.t("Ctrl + 滚轮", "Ctrl + wheel"));
            self.button(id, "", Some(glyph), Tone::Quiet, cx, move |s, w, cx| {
                if enabled {
                    s.graph.magnify(delta, None);
                    if !keep_control_focus(
                        w.last_input_was_keyboard(),
                        s.graph.can_magnify(increase),
                    ) {
                        s.focus.focus(w, cx);
                    }
                }
            })
            .h(px(design::CONTROL_HEIGHT - 2.))
            .aria_label(label)
            .when(enabled, |el| el.focusable().tab_stop(true))
            .when(!enabled, |el| el.opacity(0.4).cursor_default())
            .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
        };
        let restore = self.t("缩放到 100%", "Zoom to 100%");
        let fit = self.t(
            "重置节点位置并适应画布",
            "Reset positions and fit the graph",
        );
        let controls = line()
            .id("graph-zoom")
            .role(gpui::Role::Group)
            .aria_label(self.t("图表缩放", "Graph zoom"))
            .flex_shrink_0()
            .h(px(design::CONTROL_HEIGHT))
            .bg(c.surface)
            .border_1()
            .border_color(c.line)
            .rounded(px(design::RADIUS_CONTROL))
            .child(magnify(false))
            .child(div().h(px(14.)).w(px(1.)).bg(c.line))
            .child(
                self.button(
                    "zoom-actual",
                    format!("{:.0}%", zoom * 100.),
                    None,
                    Tone::Quiet,
                    cx,
                    |s, w, cx| {
                        s.graph.magnify(1. - s.graph.target_zoom(), None);
                        if !w.last_input_was_keyboard() {
                            s.focus.focus(w, cx);
                        }
                    },
                )
                .w(px(62.))
                .h(px(design::CONTROL_HEIGHT - 2.))
                .aria_description(restore)
                .focusable()
                .tab_stop(true)
                .font_features(design::tabular())
                .tooltip(move |w, cx| Tooltip::new(restore).build(w, cx)),
            )
            .child(div().h(px(14.)).w(px(1.)).bg(c.line))
            .child(magnify(true));
        vec![
            self.segments(
                "dependency-direction",
                [
                    self.t("所需服务", "Requires"),
                    self.t("影响范围", "Dependents"),
                ],
                self.graph.reverse as usize,
                cx,
                |s, i, w, cx| {
                    s.graph.reverse = i == 1;
                    if s.graph.browsing() {
                        if let Some(b) = s.graph.browser.as_mut() {
                            b.checked_only = false;
                        }
                        s.graph.branches =
                            Branches::new(&s.index.graph, &s.graph.root, s.graph.reverse);
                        s.filter_links(true);
                    } else {
                        s.graph.reset();
                    }
                    s.focus.focus(w, cx);
                },
            )
            .into_any_element(),
            spacer().into_any_element(),
            controls.into_any_element(),
            self.button(
                "graph-fit",
                self.t("适应画布", "Fit"),
                Some(I::ScanSearch),
                Tone::Neutral,
                cx,
                |s, w, cx| {
                    s.graph.fit();
                    if !w.last_input_was_keyboard() {
                        s.focus.focus(w, cx);
                    }
                },
            )
            .focusable()
            .tab_stop(true)
            .tooltip(move |w, cx| Tooltip::new(fit).build(w, cx))
            .into_any_element(),
        ]
    }
    fn graph_list(&self, frame: &GraphFrame, cx: &Cx) -> Div {
        if let Some(browser) = &self.graph.browser {
            return self.related_list(browser, frame, cx);
        }
        let c = self.c;
        self.panel()
            .w(px(sidebar_width(self.compact)))
            .overflow_hidden()
            .flex_shrink_0()
            .child(
                line()
                    .px_3()
                    .h(px(frame.header))
                    .flex_shrink_0()
                    .gap_2()
                    .child(icon(I::Server, 15., c.accent))
                    .child(strong(self.t("选择服务", "Services"), 14., c.text))
                    .child(spacer())
                    .child(text(self.rows.len().to_string(), 12., c.muted)),
            )
            .child(self.divider())
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        uniform_list(
                            "graph-services",
                            self.rows.len(),
                            cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                                let (height, font) = s.single_row_metrics();
                                range
                                    .filter_map(|i| {
                                        let Row::Service(index) = s.rows[i] else {
                                            return None;
                                        };
                                        let svc = &s.data.services[index];
                                        let target = Target::Service(svc.name.clone());
                                        let active = s.selected.as_ref() == Some(&target);
                                        let full_name = svc.name.clone();
                                        Some(
                                            line()
                                                .id(("graph-service", i))
                                                .w_full()
                                                .gap_2()
                                                .px_3()
                                                .h(px(height))
                                                .cursor_pointer()
                                                .when(active, |el| el.bg(c.tint))
                                                .when(!active, |el| {
                                                    el.hover(move |el| el.bg(c.hover))
                                                })
                                                .tooltip(move |w, cx| {
                                                    Tooltip::new(full_name.clone()).build(w, cx)
                                                })
                                                .child(dot(s.state(svc.state).1))
                                                .child(
                                                    c.matched_text(
                                                        svc.name.clone(),
                                                        &s.query,
                                                        font,
                                                        if active { c.accent } else { c.text },
                                                    )
                                                    .flex_1()
                                                    .truncate(),
                                                )
                                                .on_click(cx.listener(move |s, _, w, cx| {
                                                    s.focus.focus(w, cx);
                                                    s.list_cursor = None;
                                                    s.selected = Some(target.clone());
                                                    s.graph.reset();
                                                    cx.notify();
                                                })),
                                        )
                                    })
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(&self.scroll)
                        .size_full(),
                    )
                    .child(Scrollbar::vertical(&self.scroll).viewport_from_layout()),
            )
    }

    fn graph_canvas(
        &self,
        layout: &Layout,
        frame: &GraphFrame,
        window: &mut Window,
        cx: &mut Cx,
    ) -> Div {
        let c = self.c;
        let g = &self.graph;
        let z = g.zoom;
        let w = px(W * z);
        let h = px(H * z);
        let active = g
            .hover
            .as_ref()
            .or(g.focus.as_ref())
            .and_then(|key| layout.nodes.iter().position(|n| &n.name == key));
        let route = active.map(|i| layout.path(i)).unwrap_or_default();
        let path = route
            .iter()
            .map(|&i| layout.nodes[i].name.as_str())
            .collect::<Vec<_>>();
        let reverse = g.reverse;
        let accent = if reverse { c.violet } else { c.accent };
        let color = |marked| {
            if marked {
                accent
            } else if active.is_none() {
                accent.alpha(0.57)
            } else {
                c.subtle.alpha(0.38)
            }
        };
        let mut edges = Vec::with_capacity(g.scene.edges.len());
        for ((from, to), &opacity) in &g.scene.edges {
            let marked = path.last().copied() == Some(from.as_str())
                || path.windows(2).any(|p| p == [from.as_str(), to.as_str()]);
            let a = &g.scene.cards[from];
            let b = &g.scene.cards[to];
            edges.push(Link {
                parent: a.pos,
                child: b.pos,
                marked,
                has_control: a.node.count > 0,
                color: color(marked).opacity(opacity),
            });
        }
        edges.sort_by_key(|edge| edge.marked);
        let stems = g
            .scene
            .cards
            .values()
            .filter(|v| v.node.count > 0)
            .map(|card| {
                let marked = path.contains(&card.node.name.as_str());
                (
                    card.pos,
                    marked,
                    color(marked).opacity(card.opacity),
                    card.openness,
                )
            })
            .collect::<Vec<_>>();
        let offset = g.pan;
        let links = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                paint_grid(window, bounds, offset, c.subtle.alpha(0.24));
                for edge in edges {
                    edge.paint(window, bounds.origin, z, reverse);
                }
                for (pos, marked, fg, open) in stems {
                    paint_stem(
                        window,
                        bounds.origin + pos,
                        z,
                        marked,
                        fg,
                        if reverse { open } else { 0. },
                    );
                }
            },
        )
        .size_full();
        let viewport = g.viewport.clone();
        let mut view = div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(c.bg.alpha(0.55))
            .child(links)
            .on_prepaint(move |b, window, _| {
                // The canvas may resize without input. Its new bounds are
                // known during prepaint, after node positions were computed.
                if viewport.replace(b).size != b.size {
                    window.request_animation_frame();
                }
            })
            .cursor(if g.dragging.is_some() {
                gpui::CursorStyle::ClosedHand
            } else {
                gpui::CursorStyle::OpenHand
            })
            .on_scroll(cx.listener(|s, e: &gpui::ScrollEvent, _, cx| {
                let delta = e.delta.pixel_delta(px(32.));
                if e.modifiers.control {
                    if delta.y != px(0.) {
                        s.graph
                            .magnify(if delta.y > px(0.) { 0.1 } else { -0.1 }, Some(e.position));
                    }
                } else {
                    s.graph.changed = None;
                    s.graph.manual = Some(s.graph.zoom);
                    s.graph.pan += delta;
                }
                cx.stop_propagation();
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &gpui::MouseDownEvent, w, cx| {
                    s.focus.focus(w, cx);
                    s.graph.focus = None;
                    s.graph.dragging = Some((None, e.position));
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &gpui::MouseMoveEvent, _, cx| {
                if e.pressed_button != Some(MouseButton::Left) {
                    if s.graph.dragging.take().is_some() {
                        cx.notify();
                    }
                    return;
                }
                let g = &mut s.graph;
                if let Some((name, last)) = &mut g.dragging {
                    let delta = e.position - *last;
                    *last = e.position;
                    g.changed = None;
                    if let Some(key) = name {
                        let shift = g.offsets.entry(key.clone()).or_default();
                        *shift += point(delta.x / g.zoom, delta.y / g.zoom);
                    } else {
                        g.manual = Some(g.zoom);
                        g.pan += delta;
                    }
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    s.graph.dragging = None;
                    cx.notify();
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    s.graph.dragging = None;
                    cx.notify();
                }),
            );
        let size = g.viewport.get().size;
        let visible = |p: Pos| {
            size.width <= px(0.)
                || (p.x + w + px(54.) >= px(0.)
                    && p.x <= size.width + px(12.)
                    && p.y + h >= px(-12.)
                    && p.y <= size.height + px(12.))
        };
        // Outgoing cards sit behind the new layout and cannot intercept a click.
        for card in g
            .scene
            .cards
            .values()
            .filter(|card| card.leaving && visible(card.pos))
        {
            view = view.child(self.node_card(card, false, false, 0., cx));
        }
        for (i, node) in layout.nodes.iter().enumerate() {
            let card = &g.scene.cards[&node.name];
            if visible(card.pos) {
                let picked = g.focus.as_ref() == Some(&node.name);
                let highlight = if node.count == 0 {
                    0.
                } else {
                    motion::hover(
                        format!("branch-highlight-{}", node.name),
                        picked || g.hover.as_ref() == Some(&node.name),
                        window,
                        cx,
                    )
                };
                view = view.child(self.node_card(
                    card,
                    active == Some(i) || route.contains(&i),
                    picked,
                    highlight,
                    cx,
                ));
            }
        }
        if !frame.inline && layout.nodes.len() == 1 && !g.browsing() && layout.nodes[0].count == 0 {
            view = view.child(
                div().absolute().left_0().bottom_3().w_full().child(
                    line().justify_center().child(
                        text(self.no_relationships(), 13., c.muted)
                            .bg(c.surface)
                            .px_2()
                            .rounded_md(),
                    ),
                ),
            );
        }
        view
    }

    fn no_relationships(&self) -> &'static str {
        if self.graph.reverse {
            self.t("未发现依赖此项的服务", "No known dependents")
        } else {
            self.t("未发现直接依赖", "No known prerequisites")
        }
    }

    fn node_card(
        &self,
        card: &Card,
        marked: bool,
        picked: bool,
        highlight: f32,
        cx: &Cx,
    ) -> AnyElement {
        let node = &card.node;
        let pos = card.pos;
        let c = self.c;
        let g = &self.graph;
        let z = g.zoom;
        let is_root = node.depth == 0;
        let item = self.index.directory.service(&self.data, &node.name);
        let (state, state_color) = self.state(item.map(|s| s.state).unwrap_or_default());
        let accent = if g.reverse { c.violet } else { c.accent };
        let title = if is_root {
            gpui::white()
        } else if marked || picked {
            accent
        } else {
            c.text
        };
        let name = node.name.clone();
        let hover = name.clone();
        let press = name.clone();
        let tooltip = item
            .map(|s| s.display.clone())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| name.clone());
        let fill = if is_root {
            if g.reverse {
                gpui::rgb(0x6a50c7).into()
            } else {
                c.primary
            }
        } else {
            c.surface
        };
        let border = if is_root {
            fill
        } else if picked || marked {
            accent
        } else {
            c.line
        };
        let slot = if is_root {
            gpui::white().alpha(0.18)
        } else {
            accent.alpha(0.095)
        };
        let face = if is_root { gpui::white() } else { accent };
        let mark = if is_root {
            I::Server
        } else if node.count > 0 {
            I::Layers
        } else {
            I::Boxes
        };
        let mut status = line()
            .gap(px(5. * z))
            .h(px(21. * z))
            .child(dot(state_color).when(is_root, |el| {
                el.size(px(10. * z)).border_1().border_color(gpui::white())
            }))
            .child(
                text(
                    state,
                    (12. * z).max(9.),
                    if is_root { gpui::white() } else { state_color },
                )
                .truncate(),
            )
            .child(spacer());
        if node.count > 0 && (!node.open || node.pages > 1 && !is_root) {
            let count = if node.open {
                format!("{} / {}", node.page + 1, node.pages)
            } else if z < 0.7 || self.en() && z < 0.9 {
                node.count.to_string()
            } else if self.en() {
                format!("{} direct", node.count)
            } else {
                format!("{} 项", node.count)
            };
            status = status.child(
                text(
                    count,
                    (11. * z).max(9.),
                    if is_root {
                        gpui::white().alpha(0.91)
                    } else {
                        c.muted
                    },
                )
                .whitespace_nowrap(),
            );
        }
        let face = line()
            .w(px(W * z))
            .h(px(H * z))
            .px(px(11. * z))
            .gap(px(10. * z))
            .overflow_hidden()
            .rounded(px(13. * z))
            .border_1()
            .border_color(border)
            .bg(fill)
            .when(is_root || picked, |el| el.shadow_md())
            .when(!is_root && !picked, |el| el.shadow_sm())
            .when(z >= 0.7, |v| {
                v.child(
                    line()
                        .size(px(33. * z))
                        .flex_shrink_0()
                        .rounded(px(10. * z))
                        .bg(slot)
                        .justify_center()
                        .child(icon(mark, 18. * z, face)),
                )
            })
            .child(
                stack()
                    .flex_1()
                    .gap(px(5. * z))
                    .child(strong(name.clone(), (14. * z).max(9.), title).truncate())
                    .child(status),
            );
        let j = Junction::at(z);
        let extra = if node.count > 0 {
            j.offset + j.hit_radius
        } else {
            0.
        };
        let group = div()
            .absolute()
            .left(pos.x)
            .top(pos.y)
            .w(px(W * z + extra))
            .h(px(H * z))
            .opacity(card.opacity);
        if card.leaving {
            return group.child(face).into_any_element();
        }
        let face = face
            .id("body")
            .cursor_pointer()
            .hover(move |s| s.border_color(accent))
            .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &gpui::MouseDownEvent, w, cx| {
                    s.focus.focus(w, cx);
                    s.graph.focus = Some(press.clone());
                    s.graph.dragging = Some((Some(press.clone()), e.position));
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        // One hover region bridges the short stem. The switch and the drag
        // surface are siblings, so pressing the switch never starts a drag.
        group
            .id(format!("node-{name}"))
            .on_hover(cx.listener(move |s, on: &bool, _, cx| {
                if s.graph.dragging.is_some() {
                    return;
                }
                if *on {
                    s.graph.hover = Some(hover.clone());
                } else if s.graph.hover.as_ref() == Some(&hover) {
                    s.graph.hover = None;
                }
                cx.notify();
            }))
            .child(face)
            .when(node.count > 0, |v| {
                v.child(self.branch_button(card, highlight, cx))
            })
            .into_any_element()
    }

    fn branch_button(&self, card: &Card, highlight: f32, cx: &Cx) -> impl IntoElement + use<> {
        let c = self.c;
        let node = &card.node;
        let key = node.name.clone();
        let reverse = self.graph.reverse;
        let z = self.graph.zoom;
        let geo = Junction::at(z);
        let center = junction(z);
        let radius = geo.radius * (1. + highlight * 0.1);
        let hit = geo.hit_radius;
        let accent = if reverse { c.violet } else { c.accent };
        let primary = if reverse {
            gpui::rgb(0x6a50c7).into()
        } else {
            c.primary
        };
        let ink = accent.blend(gpui::white().alpha(highlight));
        let outline = if node.open {
            accent.alpha(0.58)
        } else {
            accent
        };
        let border = outline.blend(primary.alpha(highlight));
        let action = if node.open {
            self.t("收起分支", "Collapse branch")
        } else {
            self.t("展开分支", "Expand branch")
        };
        let hint = if self.en() {
            format!("{action} · {} direct · Ctrl+/", node.count)
        } else {
            format!("{action} · 直接 {} 项 · Ctrl+/", node.count)
        };
        let stroke = (radius * 0.18).clamp(1.5, 2.);
        let arm = radius * 0.96;
        line()
            // A cached tooltip belongs to the old action after a toggle.
            .id(("toggle-branch", usize::from(node.open)))
            .absolute()
            .left(center.x - px(hit))
            .top(center.y - px(hit))
            .size(px(hit * 2.))
            .justify_center()
            .cursor_pointer()
            .child(
                line()
                    .relative()
                    .size(px(2. * radius))
                    .rounded_full()
                    .bg(c.surface.blend(primary.alpha(highlight)))
                    .border_1()
                    .border_color(border)
                    .when(highlight > 0.75, |el| el.shadow_sm())
                    .justify_center()
                    .child(
                        div()
                            .absolute()
                            .w(px(arm))
                            .h(px(stroke))
                            .rounded_full()
                            .bg(ink),
                    )
                    .child(
                        div()
                            .absolute()
                            .h(px(arm * (1. - card.openness)))
                            .w(px(stroke))
                            .rounded_full()
                            .bg(ink),
                    ),
            )
            .active(|el| el.opacity(0.75))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |s, _, w, cx| {
                cx.stop_propagation();
                s.focus.focus(w, cx);
                s.graph.toggle(&key);
                cx.notify();
            }))
            .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
    }

    fn graph_heading(&self, map: &Layout, frame: &GraphFrame, cx: &Cx) -> Div {
        let c = self.c;
        let reverse = self.graph.reverse;
        let root = &map.nodes[0];
        let survey = self.survey();
        let total = survey.total();
        let direct = survey.direct;
        let indirect = total.saturating_sub(direct);
        let label = if self.en() {
            format!("{direct} direct  ·  {indirect} indirect")
        } else {
            format!("直接 {direct} 项  ·  间接 {indirect} 项")
        };
        let full_name = root.name.clone();
        let title = strong(root.name.clone(), 15., c.text)
            .id("graph-root-label")
            .truncate()
            .min_w(px(32.))
            .tooltip(move |w, cx| Tooltip::new(full_name.clone()).build(w, cx));
        let summary = text(label, 12., c.muted)
            .font_features(design::tabular())
            .truncate();
        let mut row = line()
            .gap(px(if self.compact { 7. } else { 12. }))
            .px(px(if self.compact { 11. } else { 16. }))
            .h(px(frame.header))
            .flex_shrink_0()
            .child(icon(
                I::Waypoints,
                17.,
                if reverse { c.violet } else { c.accent },
            ))
            .child(if self.compact && !frame.inline {
                stack().flex_1().child(title).child(summary)
            } else {
                line()
                    .flex_1()
                    .gap_3()
                    .child(title)
                    .child(summary.flex_shrink_0())
            });
        if survey.flagged > 0 || self.graph.browser.as_ref().is_some_and(|b| b.checked_only) {
            row = row.child(self.inspection_button(&survey, cx));
        }
        if total > 0 || self.graph.browsing() {
            row = row.child(
                self.button(
                    "graph-paths",
                    if self.graph.browsing() {
                        self.t("返回全图", "Full graph")
                    } else {
                        self.t("查找关联", "Find path")
                    },
                    Some(if self.graph.browsing() {
                        I::ArrowLeft
                    } else {
                        I::Search
                    }),
                    if self.graph.browsing() {
                        Tone::Selected
                    } else {
                        Tone::Quiet
                    },
                    cx,
                    |s, w, cx| s.toggle_paths(w, cx),
                )
                .h(px(29.))
                .when(frame.inline, |el| el.px_1())
                .focusable()
                .tab_stop(true),
            );
        }
        if root.open && root.pages > 1 {
            row = row.child(self.branch_pager(root, frame.header, cx));
        }
        row
    }

    fn branch_pager(&self, node: &Node, row_height: f32, cx: &Cx) -> Div {
        let page = node.page;
        let pages = node.pages;
        let arrow = |forward| {
            let name = node.name.clone();
            let destination = adjacent_page(page, pages, forward);
            let enabled = destination.is_some();
            let title = if forward {
                self.t("下一页", "Next page")
            } else {
                self.t("上一页", "Previous page")
            };
            self.button(
                (
                    if forward { "graph-next" } else { "graph-prev" },
                    node.depth,
                ),
                "",
                Some(if forward { I::ArrowRight } else { I::ArrowLeft }),
                Tone::Quiet,
                cx,
                move |s, w, cx| {
                    if let Some(next) = destination {
                        s.graph.change_page(&name, next);
                        let can_repeat = adjacent_page(next, pages, forward).is_some();
                        if !keep_control_focus(w.last_input_was_keyboard(), can_repeat) {
                            s.focus.focus(w, cx);
                        }
                    }
                },
            )
            .aria_label(title)
            .h(px(design::CONTROL_HEIGHT.min(row_height - 2.)))
            .when(enabled, |el| el.focusable().tab_stop(true))
            .when(!enabled, |el| el.opacity(0.38).cursor_default())
            .tooltip(move |w, cx| Tooltip::new(title).build(w, cx))
        };
        line()
            .gap_1()
            .flex_shrink_0()
            .child(arrow(false))
            .child(
                text(format!("{} / {pages}", page + 1), 12., self.c.muted)
                    .font_features(design::tabular()),
            )
            .child(arrow(true))
    }

    fn graph_source(&self) -> &'static str {
        if self.index.graph.incomplete {
            self.t(
                "部分依赖组或权限受限，显示的是已知关系。",
                "Some service groups or permissions limit available relationships.",
            )
        } else {
            self.t(
                "关系来自本机服务控制管理器。",
                "Dependencies from the local Service Control Manager.",
            )
        }
    }

    fn graph_legend(&self) -> Div {
        let mut legend = line().gap_3().flex_shrink_0();
        for state in [State::Running, State::Stopped, State::Unknown] {
            let (label, fg) = self.state(state);
            legend = legend.child(line().gap_1().child(dot(fg)).child(text(
                label,
                design::CAPTION,
                self.c.muted,
            )));
        }
        legend
    }

    fn graph_selection(&self, layout: &Layout, frame: &GraphFrame, cx: &Cx) -> Div {
        let c = self.c;
        let g = &self.graph;
        let index = g
            .focus
            .as_ref()
            .and_then(|v| layout.nodes.iter().position(|n| &n.name == v))
            .unwrap_or(0);
        let name = layout.nodes[index].name.clone();
        let path = layout
            .path(index)
            .iter()
            .map(|i| layout.nodes[*i].name.as_str())
            .collect::<Vec<_>>()
            .join(if g.reverse { "  ←  " } else { "  →  " });
        let service = self.data.services.iter().find(|s| s.name == name);
        let selected = &layout.nodes[index];
        let direction = self.t("箭头指向所需服务", "Arrows point to prerequisites");
        let title = if frame.inline && index == 0 && !g.browsing() && selected.count == 0 {
            self.no_relationships().to_owned()
        } else if index == 0 {
            direction.to_owned()
        } else {
            path
        };
        let hint = if index == 0 && g.browsing() {
            self.t(
                "从左侧选择服务查看路径",
                "Select a related service to see its path",
            )
        } else if index == 0 && selected.count == 0 {
            self.t(
                "可切换上方的关系方向",
                "Switch the direction above to check other relationships",
            )
        } else if index == 0 {
            self.t(
                "点节点右侧 ± 或按 Ctrl+/ 展开或收起 · Ctrl + 滚轮缩放",
                "Click ± or press Ctrl+/ to toggle · Ctrl + wheel to zoom",
            )
        } else if let Some(s) = service {
            &s.display
        } else {
            self.t("驱动或不可管理的依赖项", "Driver or read-only dependency")
        };
        let control_height = px(design::CONTROL_HEIGHT.min(frame.selection - 2.));
        let mut bottom = line().h(px(frame.selection)).flex_shrink_0().gap_2();
        if frame.inline {
            let limited = self.index.graph.incomplete;
            let source = self.graph_source();
            let guide = self.t("依赖关系说明", "Graph guide");
            let message = if title == direction {
                format!("{title}\n{hint}\n\n{source}")
            } else {
                format!("{title}\n{hint}\n\n{direction}\n\n{source}")
            };
            let tooltip = format!("{title}\n{hint}");
            bottom = bottom
                .px_2()
                .child(
                    text(title, design::CAPTION, c.text)
                        .id("graph-selection-path")
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx)),
                )
                .when(index == 0, |el| el.child(self.graph_legend().gap_2()))
                .child(
                    self.button(
                        "graph-guide",
                        if limited {
                            self.t("部分受限", "Limited")
                        } else {
                            self.t("说明", "Guide")
                        },
                        Some(if limited { I::CircleAlert } else { I::Info }),
                        Tone::Quiet,
                        cx,
                        move |s, _, _| s.dialog = Some(Dialog::Info(guide.into(), message.clone())),
                    )
                    .h(control_height)
                    .px_1()
                    .focusable()
                    .tab_stop(true)
                    .aria_description(format!("{guide} · {source}"))
                    .tooltip(move |w, cx| Tooltip::new(source).build(w, cx)),
                );
        } else {
            let full_path = title.clone();
            bottom = bottom
                .px_4()
                .child(icon(I::MousePointerClick, 16., c.muted))
                .child(
                    stack()
                        .id("graph-selection-path")
                        .flex_1()
                        .tooltip(move |w, cx| Tooltip::new(full_path.clone()).build(w, cx))
                        .child(strong(title, 13., c.text).truncate())
                        .child(text(hint.to_owned(), 12., c.muted).truncate()),
                );
        }
        if index != 0 && selected.open && selected.pages > 1 {
            bottom = bottom.child(self.branch_pager(selected, frame.selection, cx));
        }
        if service.is_some() {
            if index != 0 {
                let center = name.clone();
                bottom = bottom.child(
                    self.button(
                        "recenter",
                        self.t("设为中心", "Center here"),
                        Some(I::CircleDot),
                        Tone::Quiet,
                        cx,
                        move |s, w, cx| {
                            s.center_service(center.clone(), w, cx);
                        },
                    )
                    .h(control_height)
                    .focusable()
                    .tab_stop(true),
                );
            }
            bottom = bottom.child(
                self.button(
                    "graph-detail",
                    self.t("服务详情", "Details"),
                    Some(I::ArrowUpRight),
                    Tone::Selected,
                    cx,
                    move |s, w, cx| s.jump(Target::Service(name.clone()), w, cx),
                )
                .h(control_height)
                .focusable()
                .tab_stop(true),
            );
        }
        bottom
    }

    pub(super) fn graph_view(&mut self, window: &mut Window, cx: &mut Cx) -> Div {
        let Some(Target::Service(root)) = &self.selected else {
            return self
                .empty(self.t("未找到对应的服务", "No service found"))
                .when(!self.query.is_empty(), |el| {
                    el.child(
                        self.button(
                            "clear-graph-search",
                            self.t("清除搜索", "Clear search"),
                            Some(I::Close),
                            Tone::Selected,
                            cx,
                            |s, w, cx| {
                                s.search.update(cx, |i, cx| i.set_value("", w, cx));
                                s.update_query(String::new(), cx);
                                s.focus.focus(w, cx);
                            },
                        )
                        .focusable()
                        .tab_stop(true),
                    )
                });
        };
        let frame = graph_frame(
            window.viewport_size(),
            window.rem_size(),
            self.compact,
            self.short,
        );
        let instant = cx.reduce_motion() || window.last_input_was_keyboard();
        let map = self.graph.prepare(
            &self.index.graph,
            root,
            window,
            frame.canvas,
            self.short,
            instant,
        );
        line()
            .min_h_0()
            .flex_1()
            .items_stretch()
            .gap(gpui::rems(SIDEBAR_GAP_REM))
            .child(self.graph_list(&frame, cx))
            .child(
                stack()
                    .flex_1()
                    .gap(gpui::rems(LEGEND_GAP_REM))
                    .child(
                        self.panel()
                            .flex_1()
                            .overflow_hidden()
                            .child(self.graph_heading(&map, &frame, cx))
                            .child(self.divider())
                            .child(self.graph_canvas(&map, &frame, window, cx))
                            .child(self.divider())
                            .child(self.graph_selection(&map, &frame, cx)),
                    )
                    .when(!frame.inline, |el| {
                        el.child(self.graph_legend().px_1().child(spacer()).child(
                            text(self.graph_source(), design::CAPTION, self.c.muted).truncate(),
                        ))
                    }),
            )
    }
}

fn paint_grid(w: &mut Window, b: Bounds<Pixels>, offset: Pos, color: Hsla) {
    let spacing = 23.;
    let x0 = b.left() + px(f32::from(offset.x).rem_euclid(spacing));
    let y0 = b.top() + px(f32::from(offset.y).rem_euclid(spacing));
    let mut dots = PathBuilder::stroke(px(1.35));
    let mut y = y0;
    while y < b.bottom() {
        let mut x = x0;
        while x < b.right() {
            dots.move_to(point(x, y));
            dots.line_to(point(x, y + px(1.35)));
            x += px(spacing);
        }
        y += px(spacing);
    }
    if let Ok(path) = dots.build() {
        w.paint_path(path, color);
    }
}

/// A shared stem keeps the branch join, button and line in the same place.
/// In the impact view, one arrow on the stem replaces a stack of coincident
/// arrowheads at the service that all these children require.
fn paint_stem(w: &mut Window, card: Pos, z: f32, marked: bool, fg: Hsla, arrow: f32) {
    let j = Junction::at(z);
    let hub = card + junction(z);
    let end = hub - point(px(j.offset), px(0.));
    let mut stem = PathBuilder::stroke(px(if marked { 2.3 } else { 1.55 }));
    stem.move_to(hub);
    stem.line_to(end);
    if let Ok(path) = stem.build() {
        w.paint_path(path, fg);
    }
    if arrow > 0. {
        paint_arrow(
            w,
            end,
            point(px(-1.), px(0.)),
            (j.offset - j.radius - 1.).min(10.),
            fg.opacity(arrow),
        );
    }
}

fn paint_arrow(w: &mut Window, tip: Pos, unit: Pos, length: f32, fg: Hsla) {
    let base = tip - point(unit.x * length, unit.y * length);
    let wing = point(-unit.y * length * 0.5, unit.x * length * 0.5);
    let mut arrow = PathBuilder::fill();
    arrow.move_to(tip);
    arrow.line_to(base + wing);
    arrow.line_to(base - wing);
    arrow.close();
    if let Ok(path) = arrow.build() {
        w.paint_path(path, fg);
    }
}

struct Link {
    parent: Pos,
    child: Pos,
    has_control: bool,
    marked: bool,
    color: Hsla,
}

impl Link {
    fn paint(self, w: &mut Window, origin: Pos, z: f32, reverse: bool) {
        let middle = point(px(W * z / 2.), px(H * z / 2.));
        let parent = origin + self.parent + middle;
        let child = origin + self.child + middle;
        let diff = child - parent;
        let dx = f32::from(diff.x);
        let dy = f32::from(diff.y);
        let hub = dx > 0. && self.has_control;
        let inset = if hub { Junction::at(z).offset } else { 0. };
        let (mut start, mut end, mut dir, span, shared) = if dx.abs() >= W * z + inset + 4. {
            let side = point(middle.x * dx.signum(), px(0.));
            (
                parent + side + point(px(inset), px(0.)),
                child - side,
                point(px(dx.signum()), px(0.)),
                dx.abs() - W * z - inset,
                hub,
            )
        } else if dy.abs() >= H * z + 4. {
            let side = point(px(0.), middle.y * dy.signum());
            (
                parent + side,
                child - side,
                point(px(0.), px(dy.signum())),
                dy.abs() - H * z,
                false,
            )
        } else {
            return;
        };
        if reverse {
            std::mem::swap(&mut start, &mut end);
            dir = point(-dir.x, -dir.y);
        }
        let arrow = if reverse && shared {
            0.
        } else {
            (9. * z).clamp(6., 12.).min(span * 0.6)
        };
        let vector = |distance: f32| point(dir.x * distance, dir.y * distance);
        let tangent = vector(span * 0.52);
        let mut path = PathBuilder::stroke(px(if self.marked { 2.3 } else { 1.55 }));
        path.move_to(start);
        path.cubic_bezier_to(end - vector(arrow * 0.66), start + tangent, end - tangent);
        if let Ok(p) = path.build() {
            w.paint_path(p, self.color);
        }
        if arrow > 0. {
            paint_arrow(w, end, dir, arrow, self.color);
        }
        if reverse || !shared {
            let r = px((2.35 * z).clamp(1.8, 3.));
            w.paint_quad(
                gpui::fill(
                    Bounds::new(start - point(r, r), size(r * 2., r * 2.)),
                    self.color,
                )
                .corner_radii(r),
            );
        }
    }
}

impl Shell {
    pub(super) fn toggle_paths(&mut self, w: &mut Window, cx: &mut Cx) {
        self.visits.push(self.current_view(cx));
        self.scroll = UniformListScrollHandle::new();
        if let Some(b) = self.graph.browser.take() {
            self.query = b.query.to_lowercase();
            self.search
                .update(cx, |input, cx| input.set_value(b.query, w, cx));
            if b.saved.reverse == self.graph.reverse {
                let mut saved = *b.saved;
                saved.scene = std::mem::take(&mut self.graph.scene);
                saved.begin();
                self.graph = saved;
            } else {
                self.graph.focus = None;
                self.graph.fit();
            }
            self.rebuild(true);
            self.scroll_selection();
            self.focus.focus(w, cx);
        } else {
            let query = self.search.read(cx).value().to_string();
            self.graph.browser = Some(Browser {
                query,
                survey: self.survey(),
                checked_only: false,
                saved: self.graph.bookmark(),
                matches: vec![],
                current: 0,
            });
            self.query.clear();
            self.search.update(cx, |input, cx| {
                input.set_value("", w, cx);
                input.focus(w, cx);
            });
            self.rows.clear();
            self.filter_links(false);
        }
        self.placeholder(w, cx);
        cx.notify();
    }

    pub(super) fn filter_links(&mut self, reload: bool) {
        let g = &mut self.graph;
        let Some(browser) = &mut g.browser else {
            return;
        };
        self.selected = Some(Target::Service(g.root.clone()));
        if reload {
            browser.survey =
                self.index
                    .directory
                    .survey(&self.data, &self.index.graph, &g.root, g.reverse);
        }
        let q = self.query.trim();
        let mut matches: Vec<_> = browser
            .survey
            .routes
            .nodes
            .iter()
            .enumerate()
            .skip(1)
            .filter_map(|(i, n)| {
                if browser.checked_only && browser.survey.checks[i].is_none() {
                    return None;
                }
                if q.is_empty() || analysis::matches_query(&n.name.to_lowercase(), q) {
                    return Some(i);
                }
                let svc = self.index.directory.service(&self.data, &n.name)?;
                analysis::matches_query(&format!("{} {}", svc.name, svc.display).to_lowercase(), q)
                    .then_some(i)
            })
            .collect();
        if browser.checked_only && !g.reverse {
            matches.sort_by_key(|&i| browser.survey.checks[i]);
        }
        if !q.is_empty() {
            matches.sort_by_cached_key(|&i| {
                analysis::search_rank(&browser.survey.routes.nodes[i].name, "", q)
            });
        }
        browser.matches = matches;
        let index = if reload {
            browser
                .matches
                .iter()
                .position(|&i| g.focus.as_ref() == Some(&browser.survey.routes.nodes[i].name))
                .unwrap_or_default()
        } else {
            0
        };
        self.select_link(index);
    }

    fn select_link(&mut self, i: usize) {
        let Some(browser) = self.graph.browser.as_mut() else {
            return;
        };
        browser.current = i;
        let selected = browser
            .matches
            .get(i)
            .map(|&id| browser.survey.routes.nodes[id].name.clone());
        if self.graph.focus != selected || self.graph.manual.is_some() {
            self.graph.fit();
        }
        self.graph.focus = selected;
        self.scroll.scroll_to_item(i, ScrollStrategy::Nearest);
    }

    pub(super) fn link_key(&mut self, key: &gpui::Keystroke, w: &mut Window, cx: &mut Cx) -> bool {
        let Some(b) = self.graph.browser.as_ref() else {
            return false;
        };
        if b.matches.is_empty()
            || key.modifiers.alt
            || key.modifiers.control
            || (!self.search.focus_handle(cx).is_focused(w) && !self.focus.is_focused(w))
        {
            return false;
        }
        let step = match key.key.as_str() {
            "up" => -1,
            "down" => 1,
            "pageup" => -6,
            "pagedown" => 6,
            "enter" => {
                let name = b.survey.routes.nodes[b.matches[b.current]].name.clone();
                if self.data.services.iter().any(|s| s.name == name) {
                    self.jump(Target::Service(name), w, cx);
                }
                return true;
            }
            _ => return false,
        };
        self.select_link(winordo::interaction::move_selection(
            b.current,
            b.matches.len(),
            step,
        ));
        true
    }

    fn related_list(&self, b: &Browser, frame: &GraphFrame, cx: &Cx) -> Div {
        let c = self.c;
        let mut panel = self
            .panel()
            .w(px(sidebar_width(self.compact)))
            .overflow_hidden()
            .flex_shrink_0()
            .child(
                line()
                    .gap_2()
                    .px_3()
                    .h(px(frame.header))
                    .flex_shrink_0()
                    .child(icon(I::Waypoints, 16., c.accent))
                    .child(strong(self.t("关联服务", "Related"), 14., c.text))
                    .child(spacer())
                    .child(text(
                        format!(
                            "{} / {}",
                            b.matches.len(),
                            b.survey.routes.nodes.len().saturating_sub(1)
                        ),
                        12.,
                        c.muted,
                    )),
            )
            .child(self.divider());
        if b.checked_only {
            panel = panel.child(self.inspection_note(b));
        }
        if b.matches.is_empty() {
            let title = self.t("无匹配的关联项", "No related matches");
            let empty = if frame.inline {
                // Both reset actions must still fit below the inspection note.
                stack()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_1()
                    .child(text(title, 13., c.muted))
            } else {
                self.empty(title)
            };
            return panel.child(
                empty
                    .when(b.checked_only, |el| {
                        el.child(
                            self.button(
                                "all-related",
                                self.t("不限状态", "All states"),
                                None,
                                Tone::Selected,
                                cx,
                                |s, w, cx| s.toggle_checks(w, cx),
                            )
                            .focusable()
                            .tab_stop(true),
                        )
                    })
                    .when(!self.query.is_empty(), |el| {
                        el.child(
                            self.button(
                                "clear-related-query",
                                self.t("清除搜索", "Clear search"),
                                None,
                                Tone::Quiet,
                                cx,
                                |s, w, cx| s.clear_query(w, cx),
                            )
                            .focusable()
                            .tab_stop(true),
                        )
                    }),
            );
        }
        let list = uniform_list(
            "related-services",
            b.matches.len(),
            cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                let (height, font) = s.single_row_metrics();
                range
                    .filter_map(|i| {
                        let b = s.graph.browser.as_ref()?;
                        let node = &b.survey.routes.nodes[*b.matches.get(i)?];
                        let full_name = node.name.clone();
                        let active = i == b.current;
                        let state = s
                            .index
                            .directory
                            .service(&s.data, &node.name)
                            .map(|svc| svc.state)
                            .unwrap_or_default();
                        let tag = if b.checked_only && !b.survey.reverse {
                            b.survey.checks[b.matches[i]].map(|check| s.check_title(check))
                        } else {
                            None
                        };
                        Some(
                            line()
                                .id(("path-row", i))
                                .gap_2()
                                .w_full()
                                .px_3()
                                .h(px(height))
                                .cursor_pointer()
                                .when(active, |el| el.bg(c.tint))
                                .when(!active, |el| el.hover(move |el| el.bg(c.hover)))
                                .tooltip(move |w, cx| Tooltip::new(full_name.clone()).build(w, cx))
                                .child(dot(s.state(state).1))
                                .child(
                                    c.matched_text(
                                        node.name.clone(),
                                        &s.query,
                                        font,
                                        if active { c.accent } else { c.text },
                                    )
                                    .truncate()
                                    .flex_1(),
                                )
                                .child(
                                    text(
                                        tag.map_or_else(
                                            || {
                                                format!(
                                                    "{} {}",
                                                    node.depth,
                                                    s.t(
                                                        "级",
                                                        if node.depth == 1 {
                                                            "hop"
                                                        } else {
                                                            "hops"
                                                        }
                                                    )
                                                )
                                            },
                                            str::to_owned,
                                        ),
                                        design::ANNOTATION,
                                        c.muted,
                                    )
                                    .whitespace_nowrap(),
                                )
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.focus.focus(w, cx);
                                    s.select_link(i);
                                    cx.notify();
                                })),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        panel = panel.child(
            div()
                .relative()
                .min_h_0()
                .flex_1()
                .child(list)
                .child(Scrollbar::vertical(&self.scroll).viewport_from_layout()),
        );
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_windows_keep_three_rows_visible_when_a_branch_opens() {
        // B, D and E are known only by name on a restricted inventory.
        let graph = Graph::build(&[
            Service {
                name: "A".into(),
                dependencies: vec!["B".into(), "C".into()],
                ..Service::default()
            },
            Service {
                name: "C".into(),
                dependencies: vec!["D".into(), "E".into()],
                ..Service::default()
            },
        ]);
        assert!(graph.incomplete);
        for (width, height, inline) in [(805., 396., true), (863., 428., true), (880., 590., false)]
        {
            for english in [false, true] {
                let ui = design::layout(width, height, english);
                let frame = graph_frame(size(px(width), px(height)), px(14.), ui.compact, ui.short);
                assert_eq!(frame.inline, inline);
                let mut diagram = Diagram {
                    branches: Branches::new(&graph, "A", false),
                    ..Diagram::default()
                };
                let layout =
                    |g: &Diagram| Layout::with_branches(&graph, "A", false, &g.branches, 3);
                diagram.branches.toggle("C");
                diagram.scene = diagram.positioned(&layout(&diagram), frame.canvas);
                diagram.toggle("C");
                let expanded = layout(&diagram);
                assert_eq!(expanded.rows, 3);
                for fit in [false, true] {
                    if fit {
                        diagram.fit();
                    }
                    let scene = diagram.positioned(&expanded, frame.canvas);
                    for card in scene.cards.values() {
                        assert!(card.pos.y >= px(-0.01));
                        assert!(card.pos.y + px(H * scene.zoom) <= frame.canvas.height + px(0.01));
                    }
                }
            }
        }
    }

    #[test]
    fn keyboard_zoom_keeps_focus_until_the_pending_step_reaches_the_limit() {
        let mut graph = Diagram {
            zoom: MAX_ZOOM - 0.15,
            ..Default::default()
        };
        graph.magnify(0.1, None);
        assert!(keep_control_focus(true, graph.can_magnify(true)));
        assert!(!keep_control_focus(false, graph.can_magnify(true)));
        graph.magnify(0.1, None);
        assert_eq!(graph.manual, Some(MAX_ZOOM));
        assert!(!keep_control_focus(true, graph.can_magnify(true)));
    }

    #[test]
    fn keyboard_paging_releases_focus_at_both_ends() {
        for (start, forward) in [(0, true), (2, false)] {
            let middle = adjacent_page(start, 3, forward).unwrap();
            let end = adjacent_page(middle, 3, forward);
            assert!(keep_control_focus(true, end.is_some()));
            let blocked = adjacent_page(end.unwrap(), 3, forward);
            assert_eq!(blocked, None);
            assert!(!keep_control_focus(true, blocked.is_some()));
        }
    }

    #[test]
    fn zooming_out_below_manual_minimum_preserves_automatic_fit() {
        let mut graph = Diagram {
            zoom: 0.47,
            ..Default::default()
        };
        assert!(!graph.can_magnify(false));
        graph.magnify(-0.1, None);
        assert!(graph.manual.is_none());
        graph.magnify(0.1, None);
        assert!(graph.manual.is_some_and(|value| value > graph.zoom));
    }

    #[test]
    fn zoom_limit_applies_to_buttons_and_wheel() {
        let mut graph = Diagram {
            zoom: MAX_ZOOM - 0.02,
            ..Default::default()
        };
        graph.magnify(0.1, None);
        assert_eq!(graph.manual, Some(MAX_ZOOM));
        graph.zoom = MAX_ZOOM;
        assert!(!graph.can_magnify(true));
        assert!(graph.can_magnify(false));
    }
}
