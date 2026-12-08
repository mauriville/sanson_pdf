//! Shared page workspace calculations for desktop frontends.

use std::collections::BTreeSet;

const MAX_HI_RES_PIXELS: f32 = 3_000_000.0;
const MAX_HI_RES_SIDE: f32 = 3_000.0;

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

/// Move the selected pages before the target page, keeping their document order.
/// Returns `None` for invalid drops or when the order would be unchanged.
pub fn page_order_after_drop(page_count: u32, dragged: &[u32], target: u32) -> Option<Vec<u32>> {
    if target >= page_count || dragged.is_empty() {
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
    let destination = order.iter().position(|page| *page == target)?;
    order.splice(destination..destination, moved);
    order.iter().copied().ne(0..page_count).then_some(order)
}

#[cfg(test)]
mod tests {
    use super::page_order_after_drop;

    #[test]
    fn drops_a_group_before_the_target_in_original_order() {
        assert_eq!(
            page_order_after_drop(5, &[3, 1], 4),
            Some(vec![0, 2, 1, 3, 4])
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
