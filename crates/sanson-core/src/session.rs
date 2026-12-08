//! Shared page workspace calculations for desktop frontends.

use std::collections::BTreeSet;

use crate::PageSize;

const MAX_HI_RES_PIXELS: f32 = 3_000_000.0;
const MAX_HI_RES_SIDE: f32 = 3_000.0;
pub const MIN_ZOOM: f32 = 0.25;
pub const MAX_ZOOM: f32 = 4.0;

pub fn clamp_zoom(zoom: f32) -> f32 {
    if zoom.is_nan() {
        return 1.0;
    }
    zoom.clamp(MIN_ZOOM, MAX_ZOOM)
}

pub fn fit_zoom(page: PageSize, width: f32, height: Option<f32>) -> Option<f32> {
    if page.width_pt <= 0.0 || page.height_pt <= 0.0 {
        return None;
    }
    let width_zoom = width / page.width_pt;
    Some(height.map_or(width_zoom, |height| width_zoom.min(height / page.height_pt)))
}

#[derive(Clone, Copy)]
pub struct PageFrame {
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

pub struct PageLayout {
    pub frames: Vec<PageFrame>,
    pub width: f32,
    pub height: f32,
}

impl PageLayout {
    pub fn new(pages: &[PageSize], zoom: f32, gap: f32) -> Self {
        let zoom = clamp_zoom(zoom);
        let gap = gap.max(0.0);
        let mut top = gap;
        let mut width: f32 = 0.0;
        let frames = pages
            .iter()
            .map(|page| {
                let frame = PageFrame {
                    top,
                    width: page.width_pt * zoom,
                    height: page.height_pt * zoom,
                };
                top += frame.height + gap;
                width = width.max(frame.width);
                frame
            })
            .collect();
        Self {
            frames,
            width: width + 2.0 * gap,
            height: top,
        }
    }

    pub fn visible_pages(&self, top: f32, height: f32) -> std::ops::Range<usize> {
        let start = self
            .frames
            .partition_point(|frame| frame.top + frame.height <= top);
        if height <= 0.0 {
            return start..start;
        }
        let end = self
            .frames
            .partition_point(|frame| frame.top < top + height);
        start..end.max(start)
    }
}

/// Group nearby render scales in hundredths.
pub fn render_bucket(scale: f32) -> u32 {
    (scale * 100.0).round().max(1.0) as u32
}

/// Convert logical zoom to a device render scale subject to texture size limits.
pub fn bounded_render_scale(width_pt: f32, height_pt: f32, zoom: f32, scale_factor: f32) -> f32 {
    let width = width_pt.max(1.0);
    let height = height_pt.max(1.0);
    let side_limit = MAX_HI_RES_SIDE / width.max(height);
    let area_limit = (MAX_HI_RES_PIXELS / (width * height)).sqrt();
    (zoom * scale_factor)
        .min(side_limit)
        .min(area_limit)
        .max(0.01)
}

/// Move the selected pages before the target page, or append at `page_count`,
/// keeping their document order.
/// Returns `None` for invalid drops or when the order would be unchanged.
pub fn page_order_after_drop(page_count: u32, dragged: &[u32], target: u32) -> Option<Vec<u32>> {
    if target > page_count || dragged.is_empty() {
        return None;
    }
    let moved = dragged.iter().copied().collect::<BTreeSet<_>>();
    if moved.len() != dragged.len()
        || moved.iter().any(|page| *page >= page_count)
        || moved.contains(&target)
    {
        return None;
    }

    let mut order = (0..page_count)
        .filter(|page| !moved.contains(page))
        .collect::<Vec<_>>();
    let destination = if target == page_count {
        order.len()
    } else {
        order.iter().position(|page| *page == target)?
    };
    order.splice(destination..destination, moved);
    order.iter().copied().ne(0..page_count).then_some(order)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lays_out_mixed_pages_and_excludes_gaps_from_visibility() {
        let pages = [
            PageSize {
                width_pt: 100.0,
                height_pt: 200.0,
            },
            PageSize {
                width_pt: 200.0,
                height_pt: 100.0,
            },
        ];
        let layout = PageLayout::new(&pages, 0.5, 20.0);
        assert_eq!((layout.width, layout.height), (140.0, 210.0));
        assert_eq!(layout.frames[1].top, 140.0);
        assert_eq!(layout.visible_pages(120.0, 20.0), 1..1);
        assert_eq!(layout.visible_pages(40.0, 0.0), 0..0);
        assert_eq!(layout.visible_pages(119.0, 22.0), 0..2);
        assert_eq!(fit_zoom(pages[0], 100.0, Some(100.0)), Some(0.5));
    }

    #[test]
    fn drops_a_group_before_the_target_in_original_order() {
        assert_eq!(
            page_order_after_drop(5, &[3, 1], 4),
            Some(vec![0, 2, 1, 3, 4])
        );
        assert_eq!(
            page_order_after_drop(5, &[3, 1], 5),
            Some(vec![0, 2, 4, 1, 3])
        );
    }

    #[test]
    fn ignores_noop_and_invalid_drag_targets() {
        assert_eq!(page_order_after_drop(4, &[1], 2), None);
        assert_eq!(page_order_after_drop(4, &[2], 2), None);
        assert_eq!(page_order_after_drop(4, &[1, 1], 3), None);
        assert_eq!(page_order_after_drop(4, &[4], 1), None);
        assert_eq!(page_order_after_drop(4, &[0], 9), None);
    }
}
