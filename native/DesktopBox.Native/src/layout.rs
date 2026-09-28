//! 1.14 shared DIP metrics. Rendering and input must use this same layout.
use crate::geometry::RectI32;

pub const HEADER: i32 = 44;
pub const TABS: i32 = 28;
pub const CORNER: i32 = 14;
pub const MIN_WIDTH: i32 = 140;
pub const MIN_EXPANDED_HEIGHT: i32 = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenEdge {
    Left,
    Top,
    Right,
}

/// Requires the box to have started at the edge before overscroll can arm
/// auto-hide. Merely crossing an edge in one normal drag is not enough.
pub fn edge_hide_candidate(
    start: RectI32,
    raw: RectI32,
    work: RectI32,
    threshold: i32,
    tolerance: i32,
) -> Option<ScreenEdge> {
    let near = |first: i32, second: i32| (first - second).abs() <= tolerance.max(0);
    let candidates = [
        (
            ScreenEdge::Left,
            near(start.left, work.left).then_some(work.left.saturating_sub(raw.left)),
        ),
        (
            ScreenEdge::Top,
            near(start.top, work.top).then_some(work.top.saturating_sub(raw.top)),
        ),
        (
            ScreenEdge::Right,
            near(start.right, work.right).then_some(raw.right.saturating_sub(work.right)),
        ),
    ];
    candidates
        .into_iter()
        .filter_map(|(edge, amount)| amount.map(|amount| (edge, amount)))
        .filter(|(_, amount)| *amount >= threshold.max(1))
        .max_by_key(|(_, amount)| *amount)
        .map(|(edge, _)| edge)
}

/// Returns the transitive group connected by the configured snap gap.
pub fn attached_group_indices(
    rects: &[RectI32],
    seed: usize,
    gap: i32,
    tolerance: i32,
) -> Vec<usize> {
    if seed >= rects.len() {
        return Vec::new();
    }
    let near = |first: i32, second: i32| (first - second).abs() <= tolerance.max(0);
    let attached = |first: RectI32, second: RectI32| {
        let overlaps_x = first.right > second.left && second.right > first.left;
        let overlaps_y = first.bottom > second.top && second.bottom > first.top;
        overlaps_y && (near(first.right + gap, second.left) || near(second.right + gap, first.left))
            || overlaps_x
                && (near(first.bottom + gap, second.top) || near(second.bottom + gap, first.top))
    };

    let mut group = vec![seed];
    let mut cursor = 0;
    while cursor < group.len() {
        let current = group[cursor];
        for index in 0..rects.len() {
            if !group.contains(&index) && attached(rects[current], rects[index]) {
                group.push(index);
            }
        }
        cursor += 1;
    }
    group.sort_unstable();
    group
}

/// Calculates one rigid translation, preserving every snapped box's relative
/// position while leaving only a narrow activation strip inside the work area.
pub fn edge_hidden_delta(
    rects: &[RectI32],
    indices: &[usize],
    edge: ScreenEdge,
    work: RectI32,
    reveal: i32,
) -> (i32, i32) {
    let mut bounds = RectI32::new(i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for rect in indices.iter().filter_map(|index| rects.get(*index)) {
        bounds.left = bounds.left.min(rect.left);
        bounds.top = bounds.top.min(rect.top);
        bounds.right = bounds.right.max(rect.right);
        bounds.bottom = bounds.bottom.max(rect.bottom);
    }
    if bounds.left == i32::MAX {
        return (0, 0);
    }
    let reveal = reveal.max(1);
    match edge {
        ScreenEdge::Left => (work.left + reveal - bounds.right, 0),
        ScreenEdge::Top => (0, work.top + reveal - bounds.bottom),
        ScreenEdge::Right => (work.right - reveal - bounds.left, 0),
    }
}

pub fn px(dip: i32, dpi: u32) -> i32 {
    (dip as f64 * dpi as f64 / 96.0).round() as i32
}

pub fn content_rect(width: i32, height: i32, tabbed: bool, dpi: u32) -> RectI32 {
    let top = px(HEADER + if tabbed { TABS } else { 0 }, dpi).min(height);
    RectI32::new(
        px(4, dpi),
        top,
        (width - px(4, dpi)).max(px(4, dpi)),
        height,
    )
}

pub fn collapse_button(width: i32, dpi: u32) -> RectI32 {
    RectI32::from_xywh(width - px(68, dpi), px(10, dpi), px(24, dpi), px(24, dpi))
}

pub fn eye_button(width: i32, dpi: u32) -> RectI32 {
    RectI32::from_xywh(width - px(38, dpi), px(10, dpi), px(24, dpi), px(24, dpi))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResizeEdges {
    pub x: i8,
    pub y: i8,
}

#[derive(Clone, Copy, Debug)]
pub struct ResizeFollower {
    pub index: usize,
    pub origin: RectI32,
    pub edges: ResizeEdges,
    pub collapsed: bool,
}

pub fn capture_followers(
    rects: &[(RectI32, bool)],
    active: usize,
    edges: ResizeEdges,
    dpi: u32,
) -> Vec<ResizeFollower> {
    let origin = rects[active].0;
    let gap = px(12, dpi);
    let near = |a: i32, b: i32| (a - b).abs() <= px(2, dpi);
    rects
        .iter()
        .enumerate()
        .filter_map(|(index, (r, collapsed))| {
            if index == active {
                return None;
            }
            let overlaps_x = r.right > origin.left && r.left < origin.right;
            let overlaps_y = r.bottom > origin.top && r.top < origin.bottom;
            let side = near(r.left, origin.right + gap) || near(r.right + gap, origin.left);
            let x = if edges.x > 0 && overlaps_y && near(r.left, origin.right + gap) {
                1
            } else if edges.x < 0 && overlaps_y && near(r.right + gap, origin.left) {
                -1
            } else {
                0
            };
            let y = if edges.y > 0 && overlaps_x && near(r.top, origin.bottom + gap) {
                1
            } else if edges.y < 0
                && (overlaps_x && near(r.bottom + gap, origin.top)
                    || side && near(r.top, origin.top))
            {
                -1
            } else {
                0
            };
            (x != 0 || y != 0).then_some(ResizeFollower {
                index,
                origin: *r,
                edges: ResizeEdges { x, y },
                collapsed: *collapsed,
            })
        })
        .collect()
}

pub fn constrain_for_followers(
    origin: RectI32,
    mut desired: RectI32,
    followers: &[ResizeFollower],
    work: RectI32,
    dpi: u32,
) -> RectI32 {
    for follower in followers {
        let r = follower.origin;
        if follower.edges.x > 0 {
            desired.right = desired
                .right
                .min(origin.right + work.right - px(MIN_WIDTH, dpi) - r.left);
        }
        if follower.edges.x < 0 {
            desired.left = desired.left.max(origin.left + work.left - r.left);
        }
        if follower.edges.y > 0 {
            desired.bottom = desired
                .bottom
                .min(origin.bottom + work.bottom - px(HEADER, dpi) - r.top);
        }
        if follower.edges.y < 0 {
            desired.top = desired.top.max(origin.top + work.top - r.top);
        }
    }
    desired
}

pub fn follower_rect(
    follower: ResizeFollower,
    active_origin: RectI32,
    resized: RectI32,
    work: RectI32,
    dpi: u32,
) -> (RectI32, bool) {
    let dx = match follower.edges.x {
        -1 => resized.left - active_origin.left,
        1 => resized.right - active_origin.right,
        _ => 0,
    };
    let dy = match follower.edges.y {
        -1 => resized.top - active_origin.top,
        1 => resized.bottom - active_origin.bottom,
        _ => 0,
    };
    let mut result = follower.origin.offset(dx, dy);
    result.right = result.right.min(work.right);
    result.bottom = result.bottom.min(work.bottom);
    let collapse = follower.collapsed || result.height() < px(MIN_EXPANDED_HEIGHT, dpi);
    if collapse {
        result.bottom = result.top + px(HEADER, dpi);
    }
    (result, collapse)
}

pub fn resize_hit(rect: RectI32, x: i32, y: i32, dpi: u32) -> Option<ResizeEdges> {
    if !rect.contains(x, y) {
        return None;
    }
    let x = x - rect.left;
    let y = y - rect.top;
    // Header buttons take precedence over resize grips.
    if collapse_button(rect.width(), dpi).contains(x, y)
        || eye_button(rect.width(), dpi).contains(x, y)
    {
        return None;
    }
    let west = x < px(10, dpi);
    let east = x >= rect.width() - px(18, dpi);
    let north = y < px(10, dpi);
    let south = y >= rect.height() - px(18, dpi);
    let corner_w = x < px(24, dpi);
    let corner_e = x >= rect.width() - px(28, dpi);
    let corner_n = y < px(24, dpi);
    let corner_s = y >= rect.height() - px(28, dpi);
    let horizontal = if west || corner_w && (corner_n || corner_s) {
        -1
    } else if east || corner_e && corner_s {
        1
    } else {
        0
    };
    let vertical = if north || corner_n && corner_w {
        -1
    } else if south || corner_s && (corner_w || corner_e) {
        1
    } else {
        0
    };
    (horizontal != 0 || vertical != 0).then_some(ResizeEdges {
        x: horizontal,
        y: vertical,
    })
}

pub fn resize_rect(
    origin: RectI32,
    edges: ResizeEdges,
    dx: i32,
    dy: i32,
    work: RectI32,
    dpi: u32,
) -> RectI32 {
    let min_w = px(MIN_WIDTH, dpi).min(work.width());
    let min_h = px(HEADER, dpi).min(work.height());
    let mut result = origin;
    if edges.x < 0 {
        result.left = (origin.left + dx).clamp(work.left, origin.right - min_w);
    }
    if edges.x > 0 {
        result.right = (origin.right + dx).clamp(origin.left + min_w, work.right);
    }
    if edges.y < 0 {
        result.top = (origin.top + dy).clamp(work.top, origin.bottom - min_h);
    }
    if edges.y > 0 {
        result.bottom = (origin.bottom + dy).clamp(origin.top + min_h, work.bottom);
    }
    result
}

#[derive(Clone, Copy)]
pub struct ItemMetrics {
    pub cell_width: i32,
    pub cell_height: i32,
    pub icon: i32,
    pub horizontal: bool,
}

pub fn item_metrics(mode: i32, width: i32, dpi: u32) -> ItemMetrics {
    let (w, h, icon, horizontal) = match mode {
        1 => (84, 82, 38, false),
        2 => (180, 43, 22, true),
        3 | 4 => (0, 43, 22, true),
        5 => (240, 70, 38, true),
        _ => (100, 94, 50, false),
    };
    ItemMetrics {
        cell_width: if w == 0 { width } else { px(w, dpi).min(width) }.max(1),
        cell_height: px(h, dpi),
        icon: px(icon, dpi),
        horizontal,
    }
}

pub fn max_scroll(count: usize, mode: i32, viewport: RectI32, dpi: u32) -> i32 {
    let metrics = item_metrics(mode, viewport.width(), dpi);
    let columns = (viewport.width() / metrics.cell_width).max(1) as usize;
    let rows = count.div_ceil(columns);
    (rows as i32 * metrics.cell_height + px(8, dpi) - viewport.height()).max(0)
}

pub fn visible_items(
    count: usize,
    mode: i32,
    viewport: RectI32,
    scroll: i32,
    dpi: u32,
) -> Vec<(usize, RectI32)> {
    if viewport.height() <= 0 {
        return Vec::new();
    }
    let metrics = item_metrics(mode, viewport.width(), dpi);
    let columns = (viewport.width() / metrics.cell_width).max(1) as usize;
    let scroll = scroll.clamp(0, max_scroll(count, mode, viewport, dpi));
    let first_row = (scroll / metrics.cell_height) as usize;
    let last_row = ((scroll + viewport.height()) / metrics.cell_height + 1) as usize;
    let mut result = Vec::new();
    for index in (first_row * columns)..((last_row * columns).min(count)) {
        let left = viewport.left + (index % columns) as i32 * metrics.cell_width;
        let top =
            viewport.top + px(4, dpi) + (index / columns) as i32 * metrics.cell_height - scroll;
        let cell = RectI32::from_xywh(left, top, metrics.cell_width, metrics.cell_height);
        if cell.intersection_area(viewport) > 0 {
            result.push((index, cell));
        }
    }
    result
}

/// Expansion preserves all lower boxes' heights; collapse only pulls a connected stack.
/// Input and output rectangles are monitor-local physical pixels, including work-area inset.
pub fn expansion_plan(
    rects: &[RectI32],
    active: usize,
    desired: i32,
    work: RectI32,
    gap: i32,
    tolerance: i32,
) -> Vec<RectI32> {
    let origin = rects[active];
    let mut others: Vec<_> = rects
        .iter()
        .enumerate()
        .filter(|(i, r)| {
            *i != active
                && r.top >= origin.bottom - tolerance
                && r.right > origin.left
                && r.left < origin.right
        })
        .map(|(i, _)| i)
        .collect();
    others.sort_by_key(|i| rects[*i].top);
    let arrange = |height: i32| {
        let mut result = rects.to_vec();
        result[active].bottom = origin.top + height;
        let mut cursor = result[active].bottom;
        let mut original_bottom = origin.bottom;
        for &index in &others {
            let r = rects[index];
            let top = if height < origin.height() {
                if r.top - original_bottom > gap + tolerance {
                    break;
                }
                cursor + gap
            } else {
                r.top.max(cursor + gap)
            };
            result[index] = RectI32::from_xywh(r.left, top, r.width(), r.height());
            cursor = result[index].bottom;
            original_bottom = r.bottom;
        }
        result
    };
    let desired = desired.min(work.bottom - origin.top).max(1);
    if desired <= origin.height() {
        return arrange(desired);
    }
    let mut low = origin.height();
    let mut high = desired;
    while low < high {
        let middle = low + (high - low + 1) / 2;
        if arrange(middle).iter().all(|r| r.bottom <= work.bottom) {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    arrange(low)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edge_hide_requires_a_second_outward_drag_from_the_edge() {
        let work = RectI32::new(12, 12, 988, 788);
        let at_left = RectI32::from_xywh(12, 100, 320, 240);
        let at_top = RectI32::from_xywh(100, 12, 320, 240);
        let at_right = RectI32::from_xywh(668, 100, 320, 240);
        let at_bottom = RectI32::from_xywh(100, 548, 320, 240);
        let away_from_edge = RectI32::from_xywh(80, 100, 320, 240);

        assert_eq!(
            edge_hide_candidate(at_left, at_left.offset(-40, 0), work, 32, 2),
            Some(ScreenEdge::Left)
        );
        assert_eq!(
            edge_hide_candidate(at_top, at_top.offset(0, -40), work, 32, 2),
            Some(ScreenEdge::Top)
        );
        assert_eq!(
            edge_hide_candidate(at_right, at_right.offset(40, 0), work, 32, 2),
            Some(ScreenEdge::Right)
        );
        assert_eq!(
            edge_hide_candidate(at_bottom, at_bottom.offset(0, 40), work, 32, 2),
            None
        );
        assert_eq!(
            edge_hide_candidate(away_from_edge, away_from_edge.offset(-200, 0), work, 32, 2),
            None
        );
        assert_eq!(
            edge_hide_candidate(at_left, at_left.offset(-20, 0), work, 32, 2),
            None
        );
    }

    #[test]
    fn attached_edge_group_is_transitive_and_excludes_distant_boxes() {
        let rects = [
            RectI32::from_xywh(12, 12, 300, 180),
            RectI32::from_xywh(12, 204, 300, 180),
            RectI32::from_xywh(324, 204, 240, 180),
            RectI32::from_xywh(700, 500, 200, 180),
        ];
        assert_eq!(attached_group_indices(&rects, 0, 12, 2), vec![0, 1, 2]);
    }

    #[test]
    fn hidden_group_keeps_geometry_and_only_leaves_activation_strip() {
        let work = RectI32::new(0, 0, 1000, 800);
        let rects = [
            RectI32::from_xywh(12, 50, 300, 200),
            RectI32::from_xywh(12, 262, 300, 180),
        ];
        let delta = edge_hidden_delta(&rects, &[0, 1], ScreenEdge::Left, work, 8);
        let hidden = rects.map(|rect| rect.offset(delta.0, delta.1));

        assert_eq!(hidden[0].right, 8);
        assert_eq!(hidden[1].right, 8);
        assert_eq!(hidden[1].top - hidden[0].bottom, 12);
        assert_eq!(hidden[0].width(), rects[0].width());
        assert_eq!(hidden[1].height(), rects[1].height());

        let top_delta = edge_hidden_delta(&rects, &[0, 1], ScreenEdge::Top, work, 8);
        let top_hidden = rects.map(|rect| rect.offset(top_delta.0, top_delta.1));
        assert_eq!(top_hidden[1].bottom, 8);

        let right_delta = edge_hidden_delta(&rects, &[0, 1], ScreenEdge::Right, work, 8);
        let right_hidden = rects.map(|rect| rect.offset(right_delta.0, right_delta.1));
        assert_eq!(right_hidden[0].left, 992);
        assert_eq!(right_hidden[1].left, 992);
    }

    #[test]
    fn metrics_match_stable_at_mixed_dpi() {
        for dpi in [96, 120, 144, 192] {
            assert_eq!(content_rect(800, 900, true, dpi).top, px(72, dpi));
            assert_eq!(collapse_button(800, dpi).height(), px(24, dpi));
            let r = RectI32::from_xywh(0, 0, 800, 900);
            for (x, y, edge) in [
                (1, 300, (-1, 0)),
                (799, 300, (1, 0)),
                (400, 1, (0, -1)),
                (400, 899, (0, 1)),
                (1, 1, (-1, -1)),
                (799, 1, (1, -1)),
                (1, 899, (-1, 1)),
                (799, 899, (1, 1)),
            ] {
                assert_eq!(
                    resize_hit(r, x, y, dpi),
                    Some(ResizeEdges {
                        x: edge.0,
                        y: edge.1
                    })
                );
            }
            let button = collapse_button(800, dpi);
            assert_eq!(resize_hit(r, button.left + 1, button.top + 1, dpi), None);
        }
    }
    #[test]
    fn scrolling_can_reach_last_item_in_every_view() {
        for mode in 0..6 {
            let viewport = content_rect(480, 300, true, 144);
            let max = max_scroll(1000, mode, viewport, 144);
            let items = visible_items(1000, mode, viewport, max, 144);
            assert_eq!(items.last().unwrap().0, 999);
            assert!(items.len() < 30, "Only visible rows are materialized");
        }
    }
    #[test]
    fn resize_keeps_opposite_edge_fixed_and_stays_in_work_area() {
        let work = RectI32::new(-1900, 8, -8, 1000);
        let origin = RectI32::new(-900, 100, -400, 700);
        let resized = resize_rect(
            origin,
            ResizeEdges { x: -1, y: -1 },
            -9000,
            -9000,
            work,
            144,
        );
        assert_eq!(resized, RectI32::new(-1900, 8, -400, 700));
    }
    #[test]
    fn expansion_reserves_entire_lower_stack_then_collapse_pulls_it_back() {
        let rects = [
            RectI32::from_xywh(10, 10, 400, 44),
            RectI32::from_xywh(10, 66, 400, 300),
            RectI32::from_xywh(10, 378, 300, 200),
        ];
        let work = RectI32::new(8, 8, 900, 900);
        let expanded = expansion_plan(&rects, 0, 800, work, 12, 18);
        assert_eq!(expanded[2].bottom, 900);
        assert_eq!(expanded[0].height(), 366);
        assert_eq!(expansion_plan(&expanded, 0, 44, work, 12, 18), rects);
    }
    #[test]
    fn linked_resize_compresses_then_collapses_lower_box_without_losing_gap() {
        let rects = [
            (RectI32::from_xywh(12, 12, 400, 400), false),
            (RectI32::from_xywh(12, 424, 400, 400), false),
        ];
        let followers = capture_followers(&rects, 0, ResizeEdges { x: 0, y: 1 }, 96);
        let work = RectI32::new(12, 12, 988, 988);
        let desired = RectI32::new(12, 12, 412, 988);
        let active = constrain_for_followers(rects[0].0, desired, &followers, work, 96);
        let (other, collapsed) = follower_rect(followers[0], rects[0].0, active, work, 96);
        assert!(collapsed);
        assert_eq!(other.bottom, work.bottom);
        assert_eq!(other.top - active.bottom, 12);
        assert_eq!(other.height(), 44);
    }
    #[test]
    fn dragging_top_edge_keeps_side_attachment_top_aligned() {
        let rects = [
            (RectI32::from_xywh(12, 200, 400, 400), false),
            (RectI32::from_xywh(424, 200, 300, 500), false),
        ];
        let followers = capture_followers(&rects, 0, ResizeEdges { x: 0, y: -1 }, 144);
        // At 150% the gap must be 18 physical px, not 12.
        assert!(followers.is_empty());
        let followers = capture_followers(&rects, 0, ResizeEdges { x: 0, y: -1 }, 96);
        let work = RectI32::new(12, 12, 988, 988);
        let active = constrain_for_followers(
            rects[0].0,
            RectI32::new(12, 50, 412, 600),
            &followers,
            work,
            96,
        );
        let (other, _) = follower_rect(followers[0], rects[0].0, active, work, 96);
        assert_eq!(other.top, active.top);
        assert_eq!(other.left, 424);
    }
}
