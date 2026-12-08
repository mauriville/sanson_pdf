/// A rectangle in PDF points, using the PDF's bottom-left origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PdfRect {
    pub left: f32,
    pub bottom: f32,
    pub right: f32,
    pub top: f32,
}

/// A rectangle in PDF points, using a top-left origin for UI overlays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// Converts a visible top-left UI rectangle into PDF coordinates for the page's
/// CropBox and clockwise rotation.
pub fn ui_to_pdf_rect(rect: UiRect, crop_box: PdfRect, rotation_degrees: i32) -> Option<PdfRect> {
    let width = crop_box.right - crop_box.left;
    let height = crop_box.top - crop_box.bottom;
    if ![width, height, rect.left, rect.top, rect.right, rect.bottom]
        .into_iter()
        .all(f32::is_finite)
        || width <= 0.0
        || height <= 0.0
        || rect.left < 0.0
        || rect.top < 0.0
        || rect.right <= rect.left
        || rect.bottom <= rect.top
    {
        return None;
    }
    let (display_width, display_height) = match rotation_degrees.rem_euclid(360) {
        0 | 180 => (width, height),
        90 | 270 => (height, width),
        _ => return None,
    };
    if rect.right > display_width || rect.bottom > display_height {
        return None;
    }

    let result = match rotation_degrees.rem_euclid(360) {
        0 => PdfRect {
            left: crop_box.left + rect.left,
            bottom: crop_box.top - rect.bottom,
            right: crop_box.left + rect.right,
            top: crop_box.top - rect.top,
        },
        90 => PdfRect {
            left: crop_box.left + rect.top,
            bottom: crop_box.bottom + rect.left,
            right: crop_box.left + rect.bottom,
            top: crop_box.bottom + rect.right,
        },
        180 => PdfRect {
            left: crop_box.left + width - rect.right,
            bottom: crop_box.bottom + rect.top,
            right: crop_box.left + width - rect.left,
            top: crop_box.bottom + rect.bottom,
        },
        270 => PdfRect {
            left: crop_box.left + width - rect.bottom,
            bottom: crop_box.bottom + height - rect.right,
            right: crop_box.left + width - rect.top,
            top: crop_box.bottom + height - rect.left,
        },
        _ => return None,
    };
    Some(result)
}

pub fn pdf_to_ui_rect(rect: PdfRect, page_height_pt: f32) -> UiRect {
    pdf_to_visible_rect(
        rect,
        PdfRect {
            left: 0.0,
            bottom: 0.0,
            right: 0.0,
            top: page_height_pt,
        },
        0,
    )
}

/// Maps a PDF widget to the same visible page coordinates used for rendering.
pub fn pdf_to_visible_rect(rect: PdfRect, crop: PdfRect, rotation: i32) -> UiRect {
    match rotation.rem_euclid(360) {
        90 => UiRect {
            left: rect.bottom - crop.bottom,
            top: rect.left - crop.left,
            right: rect.top - crop.bottom,
            bottom: rect.right - crop.left,
        },
        180 => UiRect {
            left: crop.right - rect.right,
            top: rect.bottom - crop.bottom,
            right: crop.right - rect.left,
            bottom: rect.top - crop.bottom,
        },
        270 => UiRect {
            left: crop.top - rect.top,
            top: crop.right - rect.right,
            right: crop.top - rect.bottom,
            bottom: crop.right - rect.left,
        },
        _ => UiRect {
            left: rect.left - crop.left,
            top: crop.top - rect.top,
            right: rect.right - crop.left,
            bottom: crop.top - rect.bottom,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_bottom_left_pdf_coordinates_to_top_left_ui_coordinates() {
        let rect = PdfRect {
            left: 10.0,
            bottom: 20.0,
            right: 110.0,
            top: 70.0,
        };

        assert_eq!(
            pdf_to_visible_rect(
                rect,
                PdfRect {
                    left: 0.0,
                    bottom: 0.0,
                    right: 200.0,
                    top: 200.0
                },
                0
            ),
            UiRect {
                left: 10.0,
                top: 130.0,
                right: 110.0,
                bottom: 180.0,
            }
        );
    }

    #[test]
    fn form_coordinates_round_trip_for_offset_crop_and_rotations() {
        let crop = PdfRect {
            left: 20.0,
            bottom: 30.0,
            right: 520.0,
            top: 730.0,
        };
        let widget = PdfRect {
            left: 60.0,
            bottom: 500.0,
            right: 180.0,
            top: 550.0,
        };
        for rotation in [0, 90, 180, 270] {
            let visible = pdf_to_visible_rect(widget, crop, rotation);
            assert_eq!(ui_to_pdf_rect(visible, crop, rotation), Some(widget));
        }
    }

    #[test]
    fn maps_visible_rectangles_through_crop_box_and_page_rotation() {
        let crop = PdfRect {
            left: 10.0,
            bottom: 20.0,
            right: 110.0,
            top: 220.0,
        };
        let visible = UiRect {
            left: 5.0,
            top: 15.0,
            right: 25.0,
            bottom: 45.0,
        };
        assert_eq!(
            ui_to_pdf_rect(visible, crop, 0),
            Some(PdfRect {
                left: 15.0,
                bottom: 175.0,
                right: 35.0,
                top: 205.0,
            })
        );
        assert_eq!(
            ui_to_pdf_rect(visible, crop, 90),
            Some(PdfRect {
                left: 25.0,
                bottom: 25.0,
                right: 55.0,
                top: 45.0,
            })
        );
        assert_eq!(
            ui_to_pdf_rect(visible, crop, 180),
            Some(PdfRect {
                left: 85.0,
                bottom: 35.0,
                right: 105.0,
                top: 65.0,
            })
        );
        assert_eq!(
            ui_to_pdf_rect(visible, crop, 270),
            Some(PdfRect {
                left: 65.0,
                bottom: 195.0,
                right: 95.0,
                top: 215.0,
            })
        );
    }

    #[test]
    fn rejects_invalid_or_out_of_page_visible_rectangles() {
        let crop = PdfRect {
            left: 0.0,
            bottom: 0.0,
            right: 100.0,
            top: 200.0,
        };
        assert!(
            ui_to_pdf_rect(
                UiRect {
                    left: 90.0,
                    top: 10.0,
                    right: 110.0,
                    bottom: 30.0,
                },
                crop,
                0
            )
            .is_none()
        );
        assert!(
            ui_to_pdf_rect(
                UiRect {
                    left: 10.0,
                    top: 10.0,
                    right: 20.0,
                    bottom: 20.0,
                },
                crop,
                45
            )
            .is_none()
        );
    }
}
