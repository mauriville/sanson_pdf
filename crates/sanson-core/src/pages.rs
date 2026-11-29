use std::collections::HashSet;

use crate::PdfError;

/// Parses a one-based page range such as `1-3,7` into zero-based page indices.
/// The caller's order is preserved, and duplicate pages are rejected.
pub fn parse_page_range(input: &str, page_count: u32) -> Result<Vec<u32>, PdfError> {
    let input = input.trim();
    if input.is_empty() {
        return Err(PdfError::InvalidPageRange(
            "enter one or more page numbers".to_owned(),
        ));
    }

    let mut pages = Vec::new();
    let mut seen = HashSet::new();
    for part in input.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err(PdfError::InvalidPageRange(
                "empty page range component".to_owned(),
            ));
        }

        let (start, end) = match part.split_once('-') {
            Some((start, end)) if !end.contains('-') => (
                parse_one_based_page(start.trim(), page_count)?,
                parse_one_based_page(end.trim(), page_count)?,
            ),
            Some(_) => {
                return Err(PdfError::InvalidPageRange(format!(
                    "malformed range {part:?}"
                )));
            }
            None => {
                let page = parse_one_based_page(part, page_count)?;
                (page, page)
            }
        };

        if start > end {
            return Err(PdfError::InvalidPageRange(format!(
                "range {part:?} is descending"
            )));
        }
        for page in start..=end {
            if !seen.insert(page) {
                return Err(PdfError::DuplicatePage { page: page + 1 });
            }
            pages.push(page);
        }
    }

    Ok(pages)
}

fn parse_one_based_page(input: &str, page_count: u32) -> Result<u32, PdfError> {
    let page = input.parse::<u32>().map_err(|_| {
        PdfError::InvalidPageRange(format!("expected a positive page number, got {input:?}"))
    })?;
    if page == 0 || page > page_count {
        return Err(PdfError::PageOutOfBounds {
            page: page.saturating_sub(1),
            page_count,
        });
    }
    Ok(page - 1)
}

#[cfg(test)]
mod tests {
    use super::parse_page_range;
    use crate::PdfError;

    #[test]
    fn parses_ranges_and_keeps_the_user_order() {
        assert_eq!(
            parse_page_range(" 4, 1-2, 5 ", 5).expect("range should parse"),
            vec![3, 0, 1, 4]
        );
    }

    #[test]
    fn rejects_invalid_and_repeated_pages() {
        assert!(matches!(
            parse_page_range("1,,3", 5),
            Err(PdfError::InvalidPageRange(_))
        ));
        assert!(matches!(
            parse_page_range("3-1", 5),
            Err(PdfError::InvalidPageRange(_))
        ));
        assert!(matches!(
            parse_page_range("1,1", 5),
            Err(PdfError::DuplicatePage { page: 1 })
        ));
        assert!(matches!(
            parse_page_range("6", 5),
            Err(PdfError::PageOutOfBounds {
                page: 5,
                page_count: 5
            })
        ));
    }
}
