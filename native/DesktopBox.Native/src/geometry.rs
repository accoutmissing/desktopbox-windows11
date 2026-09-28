#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RectI32 {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl RectI32 {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn from_xywh(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self::new(x, y, x.saturating_add(width), y.saturating_add(height))
    }

    pub fn width(self) -> i32 {
        (self.right - self.left).max(0)
    }
    pub fn height(self) -> i32 {
        (self.bottom - self.top).max(0)
    }

    pub fn intersection_area(self, other: Self) -> i64 {
        let width = (self.right.min(other.right) - self.left.max(other.left)).max(0) as i64;
        let height = (self.bottom.min(other.bottom) - self.top.max(other.top)).max(0) as i64;
        width * height
    }

    pub fn intersection(self, other: Self) -> Option<Self> {
        let intersection = Self::new(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        );
        (intersection.width() > 0 && intersection.height() > 0).then_some(intersection)
    }

    pub fn between(first_x: i32, first_y: i32, second_x: i32, second_y: i32) -> Self {
        Self::new(
            first_x.min(second_x),
            first_y.min(second_y),
            first_x.max(second_x),
            first_y.max(second_y),
        )
    }

    pub fn clamp_inside(self, work: Self, inset: i32) -> Self {
        let available = RectI32::new(
            work.left.saturating_add(inset),
            work.top.saturating_add(inset),
            work.right.saturating_sub(inset),
            work.bottom.saturating_sub(inset),
        );
        let width = self.width().min(available.width());
        let height = self.height().min(available.height());
        let left = self.left.clamp(available.left, available.right - width);
        let top = self.top.clamp(available.top, available.bottom - height);
        RectI32::from_xywh(left, top, width, height)
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    pub fn offset(self, delta_x: i32, delta_y: i32) -> Self {
        Self::new(
            self.left.saturating_add(delta_x),
            self.top.saturating_add(delta_y),
            self.right.saturating_add(delta_x),
            self.bottom.saturating_add(delta_y),
        )
    }
}

pub fn monitor_with_largest_overlap(rect: RectI32, monitors: &[RectI32]) -> Option<usize> {
    let best_overlap = monitors
        .iter()
        .enumerate()
        .max_by_key(|(_, monitor)| rect.intersection_area(**monitor))
        .map(|(index, monitor)| (index, rect.intersection_area(*monitor)));
    match best_overlap {
        Some((index, area)) if area > 0 => Some(index),
        Some(_) => monitors
            .iter()
            .enumerate()
            .min_by_key(|(_, monitor)| squared_gap_between(rect, **monitor))
            .map(|(index, _)| index),
        None => None,
    }
}

pub fn snap_rect_to_neighbors(
    moving: RectI32,
    neighbors: &[RectI32],
    threshold: i32,
    gap: i32,
) -> RectI32 {
    let threshold = threshold.max(0);
    let gap = gap.max(0);
    let mut best_x = None;
    let mut best_y = None;

    for stationary in neighbors {
        if ranges_overlap_or_near(
            moving.top,
            moving.bottom,
            stationary.top,
            stationary.bottom,
            threshold.saturating_add(gap),
        ) {
            for delta in [
                stationary.left - gap - moving.right,
                stationary.right + gap - moving.left,
                stationary.left - moving.left,
                stationary.right - moving.right,
            ] {
                choose_closest_delta(&mut best_x, delta, threshold);
            }
        }

        if ranges_overlap_or_near(
            moving.left,
            moving.right,
            stationary.left,
            stationary.right,
            threshold.saturating_add(gap),
        ) {
            for delta in [
                stationary.top - gap - moving.bottom,
                stationary.bottom + gap - moving.top,
                stationary.top - moving.top,
                stationary.bottom - moving.bottom,
            ] {
                choose_closest_delta(&mut best_y, delta, threshold);
            }
        }
    }

    moving.offset(best_x.unwrap_or(0), best_y.unwrap_or(0))
}

fn choose_closest_delta(best: &mut Option<i32>, candidate: i32, threshold: i32) {
    if candidate.abs() > threshold {
        return;
    }
    if best.is_none_or(|current| candidate.abs() < current.abs()) {
        *best = Some(candidate);
    }
}

fn ranges_overlap_or_near(
    first_start: i32,
    first_end: i32,
    second_start: i32,
    second_end: i32,
    threshold: i32,
) -> bool {
    first_end.saturating_add(threshold) >= second_start
        && second_end.saturating_add(threshold) >= first_start
}

fn squared_gap_between(first: RectI32, second: RectI32) -> i64 {
    let horizontal = if first.right < second.left {
        (second.left - first.right) as i64
    } else if second.right < first.left {
        (first.left - second.right) as i64
    } else {
        0
    };
    let vertical = if first.bottom < second.top {
        (second.top - first.bottom) as i64
    } else if second.bottom < first.top {
        (first.top - second.bottom) as i64
    } else {
        0
    };
    horizontal * horizontal + vertical * vertical
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chooses_secondary_monitor_by_physical_overlap() {
        let monitors = [
            RectI32::new(0, 0, 1920, 1040),
            RectI32::new(1920, -200, 4480, 1240),
        ];
        let box_rect = RectI32::from_xywh(3000, 20, 640, 800);
        assert_eq!(monitor_with_largest_overlap(box_rect, &monitors), Some(1));
    }

    #[test]
    fn clamps_large_box_into_inset_work_area() {
        let work = RectI32::new(1920, -200, 4480, 1240);
        let rect = RectI32::from_xywh(4300, 1000, 900, 900);
        let result = rect.clamp_inside(work, 8);
        assert_eq!(result, RectI32::from_xywh(3572, 332, 900, 900));
    }

    #[test]
    fn chooses_nearest_monitor_when_saved_position_is_off_screen() {
        let monitors = [
            RectI32::new(0, 0, 2560, 1392),
            RectI32::new(482, 1440, 1762, 2240),
        ];
        let old_right_side_position = RectI32::from_xywh(3154, 40, 680, 700);
        assert_eq!(
            monitor_with_largest_overlap(old_right_side_position, &monitors),
            Some(0)
        );
    }

    #[test]
    fn converts_between_monitor_coordinate_spaces_without_scaling() {
        let source_local = RectI32::from_xywh(3200, 400, 500, 700);
        let global = source_local.offset(0, 0);
        let secondary_local = global.offset(-723, -2160);

        assert_eq!(secondary_local, RectI32::from_xywh(2477, -1760, 500, 700));
        assert_eq!(secondary_local.width(), source_local.width());
        assert_eq!(secondary_local.height(), source_local.height());
    }

    #[test]
    fn snaps_small_box_to_large_box_left_bottom_with_gap() {
        let large = RectI32::from_xywh(200, 100, 400, 500);
        let small = RectI32::from_xywh(75, 490, 100, 100);

        let snapped = snap_rect_to_neighbors(small, &[large], 18, 12);

        assert_eq!(snapped, RectI32::from_xywh(88, 500, 100, 100));
    }

    #[test]
    fn does_not_snap_when_box_is_outside_threshold() {
        let stationary = RectI32::from_xywh(500, 500, 300, 300);
        let moving = RectI32::from_xywh(20, 20, 100, 100);
        assert_eq!(
            snap_rect_to_neighbors(moving, &[stationary], 18, 12),
            moving
        );
    }

    #[test]
    fn normalizes_and_intersects_reverse_drag_rectangles() {
        let marquee = RectI32::between(900, 700, 100, 200);
        let monitor = RectI32::new(0, 0, 640, 480);

        assert_eq!(marquee, RectI32::new(100, 200, 900, 700));
        assert_eq!(
            marquee.intersection(monitor),
            Some(RectI32::new(100, 200, 640, 480))
        );
    }
}
