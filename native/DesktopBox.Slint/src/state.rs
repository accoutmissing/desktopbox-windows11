//! Renderer-independent application state. Coordinates here are physical;
//! Slint converts them to logical coordinates only at the presentation boundary.
use desktopbox_core::{
    config::{AppConfig, BoxConfig, BoxItemConfig},
    geometry::{RectI32, snap_rect_to_neighbors},
    layout::{self, ResizeEdges, ResizeFollower},
    management,
};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug)]
pub struct Display {
    pub bounds: RectI32,
    pub work: RectI32,
    pub dpi: u32,
    pub device: [u16; 32],
}
impl Display {
    pub fn device_name(&self) -> String {
        String::from_utf16_lossy(
            &self.device[..self.device.iter().position(|v| *v == 0).unwrap_or(32)],
        )
    }
}
fn project_placement(p: &desktopbox_core::config::BoxPlacement, display: Display) -> RectI32 {
    let width = p.width.max(1);
    let height = p.height.max(1);
    let offset = |fraction: f64, available: i32| {
        if fraction.is_finite() {
            (fraction.clamp(0.0, 1.0) * available.max(0) as f64).round() as i32
        } else {
            0
        }
    };
    RectI32::from_xywh(
        display.work.left + offset(p.x_fraction, display.work.width() - width),
        display.work.top + offset(p.y_fraction, display.work.height() - height),
        width,
        height,
    )
}

pub fn edge_drag_candidate(
    start: RectI32,
    desired: RectI32,
    home: Display,
    target: Display,
    pointer: (i32, i32),
    displays: &[Display],
) -> Option<layout::ScreenEdge> {
    // Moving across a monitor seam is not an edge-hide gesture.
    if target.bounds != home.bounds
        || displays
            .iter()
            .any(|d| d.bounds != home.bounds && d.bounds.contains(pointer.0, pointer.1))
    {
        return None;
    }
    let work = home.work.clamp_inside(home.work, layout::px(12, home.dpi));
    layout::edge_hide_candidate(
        start,
        desired,
        work,
        layout::px(32, home.dpi),
        layout::px(2, home.dpi),
    )
}

pub struct BoxState {
    pub config: BoxConfig,
    pub rect: RectI32,
    pub display: Display,
    pub active_tab: usize,
    pub selected: HashSet<String>,
    pub anchor: Option<usize>,
    pub scroll: i32,
    pub marquee: Option<Marquee>,
    pub edge_dock: Option<EdgeDock>,
}

#[derive(Clone, Copy, Debug)]
pub struct EdgeDock {
    pub group: u64,
    pub edge: layout::ScreenEdge,
    pub shown: RectI32,
    pub hidden: RectI32,
    pub revealed: bool,
}

pub struct Marquee {
    pub origin: (i32, i32),
    pub current: (i32, i32),
    pub initial: HashSet<String>,
    pub ctrl: bool,
}

impl BoxState {
    /// Keep the actual HWND inside its own monitor; crop/translate its content
    /// instead of moving a full HWND into an adjacent monitor with different DPI.
    pub fn native_rect(&self) -> RectI32 {
        if self.edge_dock.is_some() {
            self.rect.clamp_inside(self.display.work, 0)
        } else {
            self.rect
        }
    }
    pub fn visible_rect(&self) -> Option<RectI32> {
        if self.edge_dock.is_some() {
            self.rect.intersection(self.display.work)
        } else {
            Some(self.rect)
        }
    }
    pub fn items(&self) -> &[BoxItemConfig] {
        if self.config.tabs.is_empty() {
            &self.config.items
        } else {
            self.config
                .tabs
                .get(self.active_tab)
                .map_or(&[], |t| &t.items)
        }
    }

    fn items_mut(&mut self) -> &mut Vec<BoxItemConfig> {
        if self.config.tabs.is_empty() {
            &mut self.config.items
        } else {
            &mut self.config.tabs[self.active_tab].items
        }
    }

    pub fn logical_size(&self) -> (i32, i32) {
        let to_dip = |v: i32| (v as f64 * 96.0 / self.display.dpi as f64).round() as i32;
        (to_dip(self.rect.width()), to_dip(self.rect.height()))
    }

    pub fn viewport(&self) -> RectI32 {
        let (w, h) = self.logical_size();
        layout::content_rect(w, h, !self.config.tabs.is_empty(), 96)
    }

    pub fn tiles(&self) -> Vec<(usize, RectI32)> {
        layout::visible_items(
            self.items().len(),
            self.config.view_mode,
            self.viewport(),
            self.scroll,
            96,
        )
    }

    pub fn max_scroll(&self) -> i32 {
        layout::max_scroll(
            self.items().len(),
            self.config.view_mode,
            self.viewport(),
            96,
        )
    }

    pub fn select(&mut self, index: usize, ctrl: bool, shift: bool) {
        let Some(item) = self.items().get(index) else {
            return;
        };
        let id = item.id.clone();
        if shift {
            let anchor = self
                .anchor
                .unwrap_or(index)
                .min(self.items().len().saturating_sub(1));
            let ids: Vec<_> = self.items()[anchor.min(index)..=anchor.max(index)]
                .iter()
                .map(|i| i.id.clone())
                .collect();
            if !ctrl {
                self.selected.clear();
            }
            self.selected.extend(ids);
        } else if ctrl {
            if !self.selected.remove(&id) {
                self.selected.insert(id);
            }
            self.anchor = Some(index);
        } else {
            self.selected.clear();
            self.selected.insert(id);
            self.anchor = Some(index);
        }
    }

    pub fn switch_tab(&mut self, tab: usize) -> Option<i32> {
        if tab >= self.config.tabs.len() || tab == self.active_tab {
            return None;
        }
        let direction = if tab > self.active_tab { 1 } else { -1 };
        self.active_tab = tab;
        self.selected.clear();
        self.anchor = None;
        self.scroll = 0;
        self.marquee = None;
        Some(direction)
    }

    pub fn marquee_event(&mut self, phase: i32, x: i32, y: i32, ctrl: bool) {
        let viewport = self.viewport();
        let point = (
            x.clamp(viewport.left, viewport.right),
            y.clamp(viewport.top, viewport.bottom),
        );
        if phase == 0 {
            self.marquee = Some(Marquee {
                origin: point,
                current: point,
                initial: self.selected.clone(),
                ctrl,
            });
            self.anchor = None;
        }
        if let Some(marquee) = &mut self.marquee {
            marquee.current = point;
        }
        if let Some(marquee) = &self.marquee {
            let area = RectI32::between(marquee.origin.0, marquee.origin.1, point.0, point.1);
            let mut selected = if marquee.ctrl {
                marquee.initial.clone()
            } else {
                HashSet::new()
            };
            for (index, tile) in self.tiles() {
                if tile.intersection_area(area) > 0 {
                    let id = self.items()[index].id.clone();
                    if !selected.remove(&id) {
                        selected.insert(id);
                    }
                }
            }
            self.selected = selected;
        }
        if phase == 2 {
            self.marquee = None;
        }
    }

    pub fn remove_selected(&mut self) -> usize {
        if self.selected.is_empty() {
            return 0;
        }
        let ids = std::mem::take(&mut self.selected);
        let items = self.items_mut();
        let before = items.len();
        items.retain(|item| !ids.contains(&item.id));
        for (order, item) in items.iter_mut().enumerate() {
            item.order = order as i32;
        }
        let removed = before - items.len();
        self.anchor = None;
        self.scroll = self.scroll.min(self.max_scroll());
        removed
    }
}

pub struct ResizeSession {
    pub active: usize,
    pub origin: RectI32,
    pub edges: ResizeEdges,
    pub followers: Vec<ResizeFollower>,
}

pub struct AppState {
    pub source: AppConfig,
    pub boxes: Vec<BoxState>,
    pub resize: Option<ResizeSession>,
    next_edge_group: u64,
}

impl AppState {
    pub fn new(mut config: AppConfig, displays: &[Display]) -> Result<Self, String> {
        if displays.is_empty() {
            return Err("没有可用显示器".into());
        }
        // UI callbacks use stable indices. Reject ambiguous IDs instead of silently
        // redirecting a file operation to another box/item.
        let mut box_ids = HashSet::new();
        let mut item_ids = HashSet::new();
        for b in &mut config.boxes {
            if b.id.is_empty() {
                b.id = management::new_id();
            }
            if !box_ids.insert(b.id.clone()) {
                return Err("配置含重复盒子 ID".into());
            }
            for item in b
                .items
                .iter_mut()
                .chain(b.tabs.iter_mut().flat_map(|t| t.items.iter_mut()))
            {
                if item.id.is_empty() {
                    item.id = management::new_id();
                }
                if !item_ids.insert(item.id.clone()) {
                    return Err("配置含重复条目 ID".into());
                }
            }
        }
        let boxes = config
            .boxes
            .iter()
            .cloned()
            .map(|config| {
                let rect = RectI32::from_xywh(
                    config.x.round() as i32,
                    config.y.round() as i32,
                    config.width.round().max(1.0) as i32,
                    config.height.round().max(1.0) as i32,
                );
                let bounds: Vec<_> = displays.iter().map(|d| d.bounds).collect();
                let index = config
                    .placement
                    .as_ref()
                    .and_then(|p| {
                        displays.iter().position(|d| {
                            !p.monitor_device.is_empty()
                                && d.device_name().eq_ignore_ascii_case(&p.monitor_device)
                        })
                    })
                    .or_else(|| {
                        desktopbox_core::geometry::monitor_with_largest_overlap(rect, &bounds)
                    })
                    .unwrap_or(0);
                let display = displays[index];
                let rect = config
                    .placement
                    .as_ref()
                    .map_or(rect, |p| project_placement(p, display));
                let mut rect = rect.clamp_inside(display.work, layout::px(12, display.dpi));
                if config.is_collapsed {
                    rect.bottom = rect.top + layout::px(layout::HEADER, display.dpi);
                }
                BoxState {
                    config,
                    rect,
                    display,
                    active_tab: 0,
                    selected: HashSet::new(),
                    anchor: None,
                    scroll: 0,
                    marquee: None,
                    edge_dock: None,
                }
            })
            .collect();
        let mut state = Self {
            source: config,
            boxes,
            resize: None,
            next_edge_group: 0,
        };
        if let Some(session) = state
            .source
            .source_document
            .as_ref()
            .and_then(|d| d.get("slintSession"))
        {
            for b in &mut state.boxes {
                if let Some(id) = session
                    .get(&b.config.id)
                    .and_then(|v| v.get("activeTabId"))
                    .and_then(|v| v.as_str())
                {
                    b.active_tab = b.config.tabs.iter().position(|t| t.id == id).unwrap_or(0);
                }
            }
        }
        state.restore_edges();
        Ok(state)
    }

    fn restore_edges(&mut self) {
        let mut groups: std::collections::BTreeMap<(u64, String), Vec<usize>> = Default::default();
        let session = self
            .source
            .source_document
            .as_ref()
            .and_then(|d| d.get("slintSession"));
        for (i, b) in self.boxes.iter().enumerate() {
            if let Some(group) = session
                .and_then(|s| s.get(&b.config.id))
                .and_then(|s| s.get("edgeGroup"))
                .and_then(serde_json::Value::as_u64)
            {
                groups
                    .entry((group, b.display.device_name()))
                    .or_default()
                    .push(i);
            }
        }
        for indices in groups.values() {
            let first = indices[0];
            let edge_name = |i: usize| {
                session
                    .and_then(|s| s.get(&self.boxes[i].config.id))
                    .and_then(|s| s.get("edge"))
                    .and_then(serde_json::Value::as_str)
            };
            let edge = match edge_name(first) {
                Some("left") => layout::ScreenEdge::Left,
                Some("top") => layout::ScreenEdge::Top,
                Some("right") => layout::ScreenEdge::Right,
                _ => continue,
            };
            let display = self.boxes[first].display;
            if indices.iter().any(|i| {
                self.boxes[*i].display.bounds != display.bounds || edge_name(*i) != edge_name(first)
            }) {
                continue;
            }
            let rects: Vec<_> = self.boxes.iter().map(|b| b.rect).collect();
            let delta = layout::edge_hidden_delta(
                &rects,
                indices,
                edge,
                display.work,
                layout::px(8, display.dpi),
            );
            self.next_edge_group += 1;
            for i in indices {
                let shown = self.boxes[*i].rect;
                self.boxes[*i].edge_dock = Some(EdgeDock {
                    group: self.next_edge_group,
                    edge,
                    shown,
                    hidden: shown.offset(delta.0, delta.1),
                    revealed: false,
                });
                self.boxes[*i].rect = shown.offset(delta.0, delta.1);
            }
        }
    }

    pub fn commit_layout(&mut self) {
        for b in &mut self.boxes {
            let rect = b.edge_dock.map_or(b.rect, |d| d.shown);
            let mut expected = b
                .config
                .placement
                .as_ref()
                .map(|p| project_placement(p, b.display))
                .unwrap_or_else(|| {
                    RectI32::from_xywh(
                        b.config.x.round() as i32,
                        b.config.y.round() as i32,
                        b.config.width.round() as i32,
                        b.config.height.round() as i32,
                    )
                })
                .clamp_inside(b.display.work, layout::px(12, b.display.dpi));
            if b.config.is_collapsed {
                expected.bottom = expected.top + layout::px(layout::HEADER, b.display.dpi);
            }
            // Passive work-area changes must not overwrite the canonical saved
            // geometry for a disconnected monitor or a smaller resolution.
            if rect == expected {
                continue;
            }
            let fraction = |start: i32, origin: i32, available: i32| {
                if available > 0 {
                    ((start - origin) as f64 / available as f64).clamp(0.0, 1.0)
                } else {
                    0.0
                }
            };
            b.config.placement = Some(desktopbox_core::config::BoxPlacement {
                monitor_device: b.display.device_name(),
                x_fraction: fraction(
                    rect.left,
                    b.display.work.left,
                    b.display.work.width() - rect.width(),
                ),
                y_fraction: fraction(
                    rect.top,
                    b.display.work.top,
                    b.display.work.height() - rect.height(),
                ),
                width: rect.width(),
                height: rect.height(),
            });
            b.config.x = rect.left as f64;
            b.config.y = rect.top as f64;
            b.config.width = rect.width() as f64;
            b.config.height = rect.height() as f64;
        }
    }
    pub fn snapshot(&self) -> AppConfig {
        let mut config = self.source.clone();
        config.boxes = self.boxes.iter().map(|b| b.config.clone()).collect();
        let doc = config
            .source_document
            .get_or_insert_with(|| serde_json::json!({}));
        if !doc.is_object() {
            *doc = serde_json::json!({});
        }
        let session = doc
            .as_object_mut()
            .unwrap()
            .entry("slintSession")
            .or_insert_with(|| serde_json::json!({}));
        if !session.is_object() {
            *session = serde_json::json!({});
        }
        for b in &self.boxes {
            let entry = &mut session[&b.config.id];
            if !entry.is_object() {
                *entry = serde_json::json!({});
            }
            entry["activeTabId"] =
                serde_json::json!(b.config.tabs.get(b.active_tab).map(|t| &t.id));
            if let Some(dock) = b.edge_dock {
                entry["edgeGroup"] = serde_json::json!(dock.group);
                entry["edge"] = serde_json::json!(match dock.edge {
                    layout::ScreenEdge::Left => "left",
                    layout::ScreenEdge::Top => "top",
                    layout::ScreenEdge::Right => "right",
                });
            } else {
                let object = entry.as_object_mut().unwrap();
                object.remove("edgeGroup");
                object.remove("edge");
            }
        }
        config
    }

    pub fn reconcile_index(&mut self, snapshot: &desktopbox_core::index::Snapshot) -> bool {
        // A reference deliberately moved into a manual box must not reappear in
        // the organizer after the next filesystem notification. No file moves.
        let normalize = |path: &str| {
            path.replace('/', "\\")
                .trim_end_matches('\\')
                .to_lowercase()
        };
        let manual: HashSet<_> = self
            .boxes
            .iter()
            .filter(|b| b.config.key.as_deref() != Some("box.organize"))
            .flat_map(|b| {
                b.config
                    .items
                    .iter()
                    .chain(b.config.tabs.iter().flat_map(|t| &t.items))
            })
            .map(|item| normalize(&item.target_path))
            .collect();
        let mut filtered = snapshot.clone();
        filtered
            .entries
            .retain(|entry| !manual.contains(&normalize(&entry.path.to_string_lossy())));
        let mut changed = false;
        for b in &mut self.boxes {
            let active_id = b.config.tabs.get(b.active_tab).map(|t| t.id.clone());
            changed |= desktopbox_core::index::reconcile(&mut b.config, &filtered);
            if let Some(id) = active_id {
                b.active_tab = b.config.tabs.iter().position(|t| t.id == id).unwrap_or(0);
            }
            let ids: HashSet<_> = b.items().iter().map(|i| i.id.clone()).collect();
            b.selected.retain(|id| ids.contains(id));
            b.scroll = b.scroll.clamp(0, b.max_scroll());
        }
        changed
    }

    pub fn capture_edge_group(&self, active: usize) -> Vec<(usize, RectI32)> {
        let dpi = self.boxes[active].display.dpi;
        let indices: Vec<_> = self
            .boxes
            .iter()
            .enumerate()
            .filter(|(_, b)| {
                b.edge_dock.is_none() && b.display.bounds == self.boxes[active].display.bounds
            })
            .map(|(i, _)| i)
            .collect();
        let rects: Vec<_> = indices.iter().map(|i| self.boxes[*i].rect).collect();
        let seed = indices.iter().position(|i| *i == active).unwrap();
        let group = if self.source.settings.enable_box_snap {
            layout::attached_group_indices(&rects, seed, layout::px(12, dpi), layout::px(2, dpi))
        } else {
            vec![seed]
        };
        group.into_iter().map(|i| (indices[i], rects[i])).collect()
    }

    pub fn dock_edge(
        &mut self,
        active: usize,
        captured: &[(usize, RectI32)],
        edge: layout::ScreenEdge,
    ) -> Vec<RectI32> {
        let display = self.boxes[active].display;
        let work = display
            .work
            .clamp_inside(display.work, layout::px(12, display.dpi));
        let active_origin = captured
            .iter()
            .find(|(i, _)| *i == active)
            .map(|(_, r)| *r)
            .unwrap_or(self.boxes[active].rect);
        let dx = self.boxes[active].rect.left - active_origin.left;
        let dy = self.boxes[active].rect.top - active_origin.top;
        let shifted: Vec<_> = captured
            .iter()
            .filter(|(i, _)| *i < self.boxes.len())
            .map(|(i, r)| (*i, r.offset(dx, dy)))
            .collect();
        let mut bounds = self.boxes[active].rect;
        for (_, r) in &shifted {
            bounds = RectI32::new(
                bounds.left.min(r.left),
                bounds.top.min(r.top),
                bounds.right.max(r.right),
                bounds.bottom.max(r.bottom),
            );
        }
        // A rigid group must fit; never silently resize it to make edge docking
        // appear to work. Oversized arrangements can still dock the active box.
        let shifted = if bounds.width() <= work.width() && bounds.height() <= work.height() {
            let clamped = bounds.clamp_inside(work, 0);
            shifted
                .into_iter()
                .map(|(i, r)| {
                    (
                        i,
                        r.offset(clamped.left - bounds.left, clamped.top - bounds.top),
                    )
                })
                .collect::<Vec<_>>()
        } else {
            vec![(active, self.boxes[active].rect)]
        };
        self.next_edge_group = self.next_edge_group.wrapping_add(1);
        let group = self.next_edge_group;
        let mut rects: Vec<_> = self.boxes.iter().map(|b| b.rect).collect();
        for (i, r) in &shifted {
            rects[*i] = *r;
        }
        let indices: Vec<_> = shifted.iter().map(|(i, _)| *i).collect();
        let delta = layout::edge_hidden_delta(
            &rects,
            &indices,
            edge,
            display.work,
            layout::px(8, display.dpi),
        );
        for (i, shown) in shifted {
            self.boxes[i].rect = shown;
            self.boxes[i].edge_dock = Some(EdgeDock {
                group,
                edge,
                shown,
                hidden: shown.offset(delta.0, delta.1),
                revealed: true,
            });
        }
        self.edge_plan(group, false)
    }

    pub fn edge_plan(&mut self, group: u64, revealing: bool) -> Vec<RectI32> {
        self.boxes
            .iter_mut()
            .map(|b| {
                if let Some(dock) = b.edge_dock.as_mut().filter(|d| d.group == group) {
                    dock.revealed = revealing;
                    if revealing { dock.shown } else { dock.hidden }
                } else {
                    b.rect
                }
            })
            .collect()
    }
    pub fn undock_edge(&mut self, active: usize) {
        let Some(group) = self.boxes[active].edge_dock.map(|d| d.group) else {
            return;
        };
        for b in &mut self.boxes {
            if let Some(dock) = b.edge_dock.filter(|d| d.group == group) {
                b.rect = dock
                    .shown
                    .clamp_inside(b.display.work, layout::px(12, b.display.dpi));
                b.edge_dock = None;
            }
        }
    }
    pub fn edge_contains(&self, group: u64, point: (i32, i32)) -> bool {
        self.boxes.iter().any(|b| {
            b.edge_dock.is_some_and(|d| d.group == group)
                && b.visible_rect()
                    .is_some_and(|r| r.contains(point.0, point.1))
        })
    }

    pub fn begin_resize(&mut self, active: usize, edges: ResizeEdges) {
        let rects: Vec<_> = self
            .boxes
            .iter()
            .map(|b| (b.rect, b.config.is_collapsed))
            .collect();
        let mut followers = if self.source.settings.enable_resize_follow {
            layout::capture_followers(&rects, active, edges, self.boxes[active].display.dpi)
        } else {
            Vec::new()
        };
        followers.retain(|f| self.boxes[f.index].edge_dock.is_none());
        self.resize = Some(ResizeSession {
            active,
            origin: self.boxes[active].rect,
            edges,
            followers,
        });
    }

    pub fn update_frame(&mut self, active: usize, frame: RectI32, display: Display) {
        self.boxes[active].display = display;
        let dpi = display.dpi;
        let work = display.work.clamp_inside(display.work, layout::px(12, dpi));
        let frame = if let Some(session) = &self.resize {
            if session.active == active {
                let desired = layout::constrain_for_followers(
                    session.origin,
                    frame,
                    &session.followers,
                    work,
                    dpi,
                );
                let desired = desired.clamp_inside(work, 0);
                for follower in &session.followers {
                    let (rect, collapsed) =
                        layout::follower_rect(*follower, session.origin, desired, work, dpi);
                    self.boxes[follower.index].rect = rect;
                    self.boxes[follower.index].config.is_collapsed = collapsed;
                }
                desired
            } else {
                frame.clamp_inside(work, 0)
            }
        } else {
            let neighbors: Vec<_> = self
                .boxes
                .iter()
                .enumerate()
                .filter(|(i, b)| {
                    *i != active && b.edge_dock.is_none() && b.display.bounds == display.bounds
                })
                .map(|(_, b)| b.rect)
                .collect();
            let moving = frame.clamp_inside(work, 0);
            if self.source.settings.enable_box_snap {
                snap_rect_to_neighbors(moving, &neighbors, layout::px(16, dpi), layout::px(12, dpi))
                    .clamp_inside(work, 0)
            } else {
                moving
            }
        };
        self.boxes[active].rect = frame;
        if self
            .resize
            .as_ref()
            .is_some_and(|s| s.active == active && s.edges.y != 0)
        {
            let item = &mut self.boxes[active];
            item.config.is_collapsed = frame.height() <= layout::px(layout::HEADER + 24, dpi);
            if item.config.is_collapsed {
                item.rect.bottom = item.rect.top + layout::px(layout::HEADER, dpi);
            } else {
                item.config.expanded_height = frame.height() as f64;
            }
        }
    }

    pub fn fold_plan(&mut self, active: usize) -> Vec<RectI32> {
        self.resize = None;
        let b = &mut self.boxes[active];
        let folding = !b.config.is_collapsed;
        if folding {
            b.config.expanded_height = b.rect.height() as f64;
        }
        b.config.is_collapsed = folding;
        let desired = if folding {
            layout::px(layout::HEADER, b.display.dpi)
        } else {
            b.config.expanded_height.round() as i32
        };
        let work = b
            .display
            .work
            .clamp_inside(b.display.work, layout::px(12, b.display.dpi));
        let dpi = b.display.dpi;
        let rects: Vec<_> = self.boxes.iter().map(|b| b.rect).collect();
        // Only boxes on this monitor participate; coordinates of other monitors
        // can overlap vertically despite being unrelated to this stack.
        let indices: Vec<_> = self
            .boxes
            .iter()
            .enumerate()
            .filter(|(_, b)| {
                b.edge_dock.is_none() && b.display.bounds == self.boxes[active].display.bounds
            })
            .map(|(i, _)| i)
            .collect();
        let local: Vec<_> = indices.iter().map(|i| rects[*i]).collect();
        let local_active = indices.iter().position(|i| *i == active).unwrap();
        let planned = layout::expansion_plan(
            &local,
            local_active,
            desired,
            work,
            layout::px(12, dpi),
            layout::px(2, dpi),
        );
        let mut result = rects;
        for (i, rect) in indices.into_iter().zip(planned) {
            result[i] = rect;
        }
        result
    }

    pub fn move_selection_to_next(&mut self, source: usize, copy: bool) -> usize {
        if self.boxes.len() < 2 {
            return 0;
        }
        let target = (source + 1) % self.boxes.len();
        let ids = self.boxes[source].selected.clone();
        let mut items: Vec<_> = self.boxes[source]
            .items()
            .iter()
            .filter(|i| ids.contains(&i.id))
            .cloned()
            .collect();
        let count = items.len();
        if !copy {
            self.boxes[source]
                .items_mut()
                .retain(|i| !ids.contains(&i.id));
        } else {
            for item in &mut items {
                item.id = management::new_id();
            }
        }
        let destination = self.boxes[target].items_mut();
        for mut item in items {
            item.order = destination.len() as i32;
            destination.push(item);
        }
        self.boxes[source].selected.clear();
        count
    }

    pub fn add_dropped_items(&mut self, target: usize, items: Vec<BoxItemConfig>) -> usize {
        let Some(box_state) = self.boxes.get_mut(target) else {
            return 0;
        };
        let mut added = 0;
        let dest = box_state.items_mut();
        for mut item in items {
            if item.target_path.trim().is_empty() {
                continue;
            }
            if dest
                .iter()
                .any(|existing| existing.target_path.eq_ignore_ascii_case(&item.target_path))
            {
                continue;
            }
            item.order = dest.len() as i32;
            dest.push(item);
            added += 1;
        }
        added
    }

    pub fn transfer_items(
        &mut self,
        source: usize,
        target: usize,
        ids: &[String],
        copy: bool,
    ) -> usize {
        if source == target
            || source >= self.boxes.len()
            || target >= self.boxes.len()
            || ids.is_empty()
        {
            return 0;
        }
        let id_set: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let mut moving: Vec<_> = self.boxes[source]
            .items()
            .iter()
            .filter(|item| id_set.contains(item.id.as_str()))
            .cloned()
            .collect();
        if moving.is_empty() {
            return 0;
        }
        if !copy {
            let src_items = self.boxes[source].items_mut();
            src_items.retain(|item| !id_set.contains(item.id.as_str()));
            for (order, item) in src_items.iter_mut().enumerate() {
                item.order = order as i32;
            }
        } else {
            for item in &mut moving {
                item.id = management::new_id();
            }
        }
        self.boxes[source].selected.clear();
        self.boxes[source].anchor = None;
        self.boxes[source].scroll = self.boxes[source].scroll.min(self.boxes[source].max_scroll());
        let dest = self.boxes[target].items_mut();
        let mut transferred = 0;
        for mut item in moving {
            if !item.target_path.is_empty()
                && dest
                    .iter()
                    .any(|existing| existing.target_path.eq_ignore_ascii_case(&item.target_path))
            {
                continue;
            }
            item.order = dest.len() as i32;
            dest.push(item);
            transferred += 1;
        }
        transferred
    }
}

pub fn fresh(display: Display) -> AppConfig {
    let mut config = demo(display);
    config.boxes.truncate(1);
    config.boxes[0].items.clear();
    config.boxes[0].tabs.clear();
    config.boxes[0].key = Some("box.organize".into());
    config.settings.use_acrylic_style = true;
    config
}
pub fn demo(display: Display) -> AppConfig {
    let dpi = display.dpi;
    let mut first = management::new_box("桌面整理");
    first.x = (display.work.left + layout::px(48, dpi)) as f64;
    first.y = (display.work.top + layout::px(48, dpi)) as f64;
    first.width = layout::px(440, dpi) as f64;
    first.height = layout::px(350, dpi) as f64;
    first.expanded_height = first.height;
    for (name, labels) in [
        (
            "文件夹",
            &["项目文件", "设计源文件", "图片", "文档", "归档", "素材"] as &[&str],
        ),
        ("快捷方式", &["应用程序", "工具"]),
        ("图片", &["壁纸", "参考"]),
    ] {
        let mut tab = management::new_tab(name);
        tab.items = labels
            .iter()
            .enumerate()
            .map(|(order, name)| BoxItemConfig {
                id: management::new_id(),
                display_name: (*name).into(),
                order: order as i32,
                target_path: std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()),
                ..Default::default()
            })
            .collect();
        first.tabs.push(tab);
    }
    let mut second = management::new_box("工作");
    second.x = first.x;
    second.y = first.y + first.height + layout::px(12, dpi) as f64;
    second.width = first.width;
    second.height = layout::px(220, dpi) as f64;
    second.expanded_height = second.height;
    second.items = ["待处理", "已完成"]
        .into_iter()
        .enumerate()
        .map(|(order, name)| BoxItemConfig {
            id: management::new_id(),
            display_name: name.into(),
            order: order as i32,
            ..Default::default()
        })
        .collect();
    let mut config = AppConfig {
        boxes: vec![first, second],
        ..Default::default()
    };
    // Until the native background bridge has passed its own regression, avoid
    // presenting an unblurred translucent panel as a working acrylic theme.
    config.settings.use_acrylic_style = false;
    config
}

#[cfg(test)]
mod tests {
    use super::*;
    fn display() -> Display {
        Display {
            bounds: RectI32::from_xywh(-1200, 0, 1200, 1000),
            work: RectI32::from_xywh(-1200, 0, 1200, 960),
            dpi: 144,
            device: [0; 32],
        }
    }
    fn state() -> AppState {
        AppState::new(demo(display()), &[display()]).unwrap()
    }
    #[test]
    fn auto_index_does_not_readd_references_moved_into_manual_boxes() {
        let mut s = state();
        s.boxes[0].config.key = Some("box.organize".into());
        s.boxes[0].config.tabs.clear();
        let root = std::path::PathBuf::from("C:\\isolated-desktop");
        let path = root.join("file.txt");
        let snapshot = desktopbox_core::index::Snapshot {
            roots: vec![root],
            entries: vec![desktopbox_core::index::Entry {
                path: path.clone(),
                directory: false,
                size: 1,
            }],
        };
        assert!(s.reconcile_index(&snapshot));
        s.boxes[0].active_tab = 0;
        s.boxes[0].select(0, false, false);
        assert_eq!(s.move_selection_to_next(0, false), 1);
        assert!(!s.reconcile_index(&snapshot));
        assert!(s.boxes[0].items().is_empty());
        assert_eq!(
            s.boxes[1].items().last().unwrap().target_path,
            path.to_string_lossy()
        );
    }
    #[test]
    fn canonical_placement_survives_smaller_or_missing_monitor_and_collapsed_restart() {
        let mut home = display();
        for (to, from) in home.device.iter_mut().zip("DISPLAY-home".encode_utf16()) {
            *to = from;
        }
        let mut s = AppState::new(demo(home), &[home]).unwrap();
        s.boxes[0].rect = s.boxes[0].rect.offset(70, 70);
        s.commit_layout();
        let canonical = s.boxes[0].config.placement.clone().unwrap();
        let old = s.boxes[0].rect;
        let mut small = home;
        small.work = RectI32::from_xywh(-1200, 0, 620, 580);
        small.bounds = small.work;
        for missing in [false, true] {
            let mut temporary = small;
            if missing {
                temporary.device = [0; 32];
            }
            let mut smaller = AppState::new(s.snapshot(), &[temporary]).unwrap();
            smaller.commit_layout();
            assert_eq!(smaller.boxes[0].config.placement.as_ref(), Some(&canonical));
            let back = AppState::new(smaller.snapshot(), &[home]).unwrap();
            assert_eq!(back.boxes[0].rect, old);
        }
        s.boxes[0].config.is_collapsed = true;
        s.boxes[0].rect.bottom = s.boxes[0].rect.top + layout::px(layout::HEADER, home.dpi);
        for _ in 0..8 {
            s.commit_layout();
            assert_eq!(s.boxes[0].config.placement.as_ref(), Some(&canonical));
            let before = s.boxes[0].rect;
            s = AppState::new(s.snapshot(), &[home]).unwrap();
            assert_eq!(s.boxes[0].rect, before);
        }
    }
    #[test]
    fn hidden_edge_session_restores_shown_geometry_not_offscreen_pixels() {
        for edge in [
            layout::ScreenEdge::Left,
            layout::ScreenEdge::Top,
            layout::ScreenEdge::Right,
        ] {
            let mut s = state();
            let captured = s.capture_edge_group(0);
            let targets = s.dock_edge(0, &captured, edge);
            apply_plan(&mut s, targets);
            s.commit_layout();
            let before: Vec<_> = s.boxes.iter().map(|b| b.edge_dock.unwrap().shown).collect();
            let mut restored = AppState::new(s.snapshot(), &[display()]).unwrap();
            for (b, shown) in restored.boxes.iter().zip(before) {
                let dock = b.edge_dock.unwrap();
                assert_eq!(dock.shown, shown);
                assert_eq!(dock.edge, edge);
                assert!(!dock.revealed);
                assert_eq!(b.rect, dock.hidden);
            }
            restored.undock_edge(0);
            let normal = AppState::new(restored.snapshot(), &[display()]).unwrap();
            assert!(normal.boxes.iter().all(|b| b.edge_dock.is_none()));
        }
    }
    fn apply_plan(state: &mut AppState, rects: Vec<RectI32>) {
        for (b, rect) in state.boxes.iter_mut().zip(rects) {
            b.rect = rect;
        }
    }
    #[test]
    fn each_edge_crops_inside_home_display_and_restores_size() {
        for edge in [
            layout::ScreenEdge::Left,
            layout::ScreenEdge::Right,
            layout::ScreenEdge::Top,
        ] {
            let mut s = state();
            s.source.settings.enable_box_snap = false;
            let captured = s.capture_edge_group(0);
            let shown = s.boxes[0].rect;
            let hidden = s.dock_edge(0, &captured, edge);
            apply_plan(&mut s, hidden);
            let visible = s.boxes[0].visible_rect().unwrap();
            let strip = layout::px(8, display().dpi);
            match edge {
                layout::ScreenEdge::Top => assert_eq!(visible.height(), strip),
                _ => assert_eq!(visible.width(), strip),
            }
            let native = s.boxes[0].native_rect();
            assert_eq!(native.intersection(display().work), Some(native));
            assert_eq!(
                (native.width(), native.height()),
                (shown.width(), shown.height())
            );
            let group = s.boxes[0].edge_dock.unwrap().group;
            let targets = s.edge_plan(group, true);
            apply_plan(&mut s, targets);
            assert_eq!(s.boxes[0].rect, shown);
            s.undock_edge(0);
            assert!(s.boxes[0].edge_dock.is_none());
        }
    }
    #[test]
    fn captured_group_keeps_gaps_after_normal_drag_unlocks_snap() {
        let mut s = state();
        s.source.settings.enable_box_snap = true;
        let captured = s.capture_edge_group(0);
        assert_eq!(captured.len(), 2);
        let relative = (
            s.boxes[1].rect.left - s.boxes[0].rect.left,
            s.boxes[1].rect.top - s.boxes[0].rect.top,
        );
        s.boxes[0].rect = s.boxes[0].rect.offset(-50, 0);
        let targets = s.dock_edge(0, &captured, layout::ScreenEdge::Left);
        apply_plan(&mut s, targets);
        assert_eq!(
            s.boxes[0].edge_dock.unwrap().group,
            s.boxes[1].edge_dock.unwrap().group
        );
        assert_eq!(
            (
                s.boxes[1].rect.left - s.boxes[0].rect.left,
                s.boxes[1].rect.top - s.boxes[0].rect.top
            ),
            relative
        );
        s.undock_edge(1);
        assert!(s.boxes.iter().all(|b| b.edge_dock.is_none()));
        assert_eq!(
            (
                s.boxes[1].rect.left - s.boxes[0].rect.left,
                s.boxes[1].rect.top - s.boxes[0].rect.top
            ),
            relative
        );
    }
    #[test]
    fn crossing_adjacent_monitor_does_not_hide_the_box() {
        let home = display();
        let other = Display {
            bounds: RectI32::from_xywh(0, 0, 1920, 1080),
            work: RectI32::from_xywh(0, 0, 1920, 1040),
            dpi: 96,
            device: [0; 32],
        };
        let start = RectI32::from_xywh(-(home.dpi as i32) - 18, 60, home.dpi as i32, 150);
        let desired = start.offset(80, 0);
        assert_eq!(
            edge_drag_candidate(start, desired, home, home, (-80, 100), &[home, other]),
            Some(layout::ScreenEdge::Right)
        );
        assert_eq!(
            edge_drag_candidate(start, desired, home, home, (20, 100), &[home, other]),
            None
        );
        assert_eq!(
            edge_drag_candidate(start, desired, home, other, (-80, 100), &[home, other]),
            None
        );
    }
    #[test]
    fn ctrl_and_shift_selection_use_stable_ids() {
        let mut state = state();
        let b = &mut state.boxes[0];
        b.select(0, false, false);
        b.select(2, false, true);
        assert_eq!(b.selected.len(), 3);
        b.select(1, true, false);
        assert_eq!(b.selected.len(), 2);
        b.select(999, false, false);
        assert_eq!(b.selected.len(), 2);
        assert_eq!(b.switch_tab(1), Some(1));
        assert!(b.selected.is_empty());
        assert_eq!(b.switch_tab(0), Some(-1));
    }
    #[test]
    fn fold_and_expand_keep_lower_stack_visible_with_gap() {
        let mut state = state();
        let folded = state.fold_plan(0);
        assert_eq!(folded[0].height(), layout::px(44, 144));
        assert_eq!(folded[1].top - folded[0].bottom, layout::px(12, 144));
        for (b, r) in state.boxes.iter_mut().zip(folded) {
            b.rect = r;
        }
        let expanded = state.fold_plan(0);
        assert!(
            expanded
                .iter()
                .all(|r| r.bottom <= display().work.bottom - layout::px(12, 144))
        );
        assert_eq!(expanded[1].top - expanded[0].bottom, layout::px(12, 144));
    }
    #[test]
    fn transfer_moves_only_index_and_copy_has_fresh_ids() {
        let mut state = state();
        let path = state.boxes[0].items()[0].target_path.clone();
        state.boxes[0].select(0, false, false);
        let id = state.boxes[0].items()[0].id.clone();
        assert_eq!(state.move_selection_to_next(0, true), 1);
        assert_eq!(state.boxes[0].items().len(), 6);
        assert_ne!(state.boxes[1].items().last().unwrap().id, id);
        state.boxes[0].select(0, false, false);
        assert_eq!(state.move_selection_to_next(0, false), 1);
        assert_eq!(state.boxes[0].items().len(), 5);
        assert_eq!(state.boxes[1].items().last().unwrap().target_path, path);
    }
    #[test]
    fn resize_followers_stay_inside_work_and_fold_when_compressed() {
        let mut state = state();
        state.begin_resize(0, ResizeEdges { x: 0, y: 1 });
        let b = state.boxes[0].rect;
        state.update_frame(0, RectI32::new(b.left, b.top, b.right, 2000), display());
        assert!(
            state
                .boxes
                .iter()
                .all(|b| b.rect.bottom <= display().work.bottom - layout::px(12, 144))
        );
        assert!(state.boxes[1].config.is_collapsed);
    }
    #[test]
    fn rejects_duplicate_ids_and_does_not_modify_imported_source_geometry() {
        let mut config = demo(display());
        config.boxes[0].x = 30000.0;
        let state = AppState::new(config.clone(), &[display()]).unwrap();
        assert_eq!(state.source.boxes[0].x, 30000.0);
        assert!(state.boxes[0].rect.right <= display().work.right);
        config.boxes[1].id = config.boxes[0].id.clone();
        assert!(AppState::new(config, &[display()]).is_err());
    }

    #[test]
    fn ctrl_marquee_toggles_against_initial_set_not_previous_frame() {
        let mut state = state();
        let b = &mut state.boxes[0];
        b.select(0, false, false);
        let (_, first) = b.tiles()[0];
        b.marquee_event(0, first.left + 1, first.top + 1, true);
        b.marquee_event(1, first.right - 1, first.bottom - 1, true);
        assert!(b.selected.is_empty());
        b.marquee_event(1, first.right - 2, first.bottom - 2, true);
        assert!(b.selected.is_empty());
        b.marquee_event(2, first.right - 2, first.bottom - 2, true);
        assert!(b.marquee.is_none());
    }

    #[test]
    fn virtualized_rows_keep_original_indices_after_scroll() {
        let mut state = state();
        let b = &mut state.boxes[0];
        b.config.view_mode = 3;
        for index in 6..50 {
            b.config.tabs[0].items.push(BoxItemConfig {
                id: format!("extra-{index}"),
                ..Default::default()
            });
        }
        b.scroll = b.max_scroll();
        let tiles = b.tiles();
        assert!(tiles.first().unwrap().0 > 0);
        assert_eq!(tiles.last().unwrap().0, 49);
        b.select(tiles[0].0, false, false);
        assert!(b.selected.contains(&b.items()[tiles[0].0].id));
    }

    #[test]
    fn remove_selected_and_drop_deduplicate_and_transfer_between_boxes() {
        let mut s = state();
        let dropped = BoxItemConfig {
            id: "drop-1".into(),
            target_path: "C:\\Temp\\Example.txt".into(),
            display_name: "Example.txt".into(),
            ..Default::default()
        };
        assert_eq!(s.add_dropped_items(0, vec![dropped.clone()]), 1);
        assert_eq!(s.add_dropped_items(0, vec![dropped]), 0);
        let id = s.boxes[0].items().last().unwrap().id.clone();
        assert_eq!(s.transfer_items(0, 1, std::slice::from_ref(&id), false), 1);
        assert!(!s.boxes[0].items().iter().any(|i| i.id == id));
        assert!(s.boxes[1].items().iter().any(|i| i.id == id));
        let last = s.boxes[1].items().len() - 1;
        s.boxes[1].select(last, false, false);
        assert_eq!(s.boxes[1].remove_selected(), 1);
        assert!(!s.boxes[1].items().iter().any(|i| i.id == id));
    }
}
