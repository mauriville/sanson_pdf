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

pub fn pdf_to_ui_rect(rect: PdfRect, page_height_pt: f32) -> UiRect {
    UiRect {
        left: rect.left,
        top: page_height_pt - rect.top,
        right: rect.right,
        bottom: page_height_pt - rect.bottom,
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
            pdf_to_ui_rect(rect, 200.0),
            UiRect {
                left: 10.0,
                top: 130.0,
                right: 110.0,
                bottom: 180.0,
            }
        );
    }
}
