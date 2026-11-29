use std::path::Path;

use crate::{DocMeta, Engine, PdfError, engine::ExtractedTextLine};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextFormat {
    Plain,
    Markdown,
}

/// Extracts best-effort document text using PDFium's text layer.
pub async fn extract_text(
    engine: &Engine,
    input: impl AsRef<Path>,
    format: TextFormat,
    password: Option<&str>,
) -> Result<String, PdfError> {
    let meta = engine
        .open(input.as_ref().to_path_buf(), password.map(str::to_owned))
        .await?;
    let text_result = extract_text_from_document(engine, &meta, format).await;
    let close_result = engine.close(meta.id).await;
    match (text_result, close_result) {
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error),
        (Ok(text), Ok(())) => Ok(text),
    }
}

/// Extracts text from a document that is already open in the PDFium worker.
pub async fn extract_text_from_document(
    engine: &Engine,
    document: &DocMeta,
    format: TextFormat,
) -> Result<String, PdfError> {
    let pages = engine.extract_text_lines(document.id).await?;
    Ok(match format {
        TextFormat::Plain => plain_text(&pages),
        TextFormat::Markdown => markdown_text(&pages),
    })
}

fn plain_text(pages: &[Vec<ExtractedTextLine>]) -> String {
    pages
        .iter()
        .map(|lines| {
            lines
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n\u{000c}\n")
}

fn markdown_text(pages: &[Vec<ExtractedTextLine>]) -> String {
    pages
        .iter()
        .map(|lines| markdown_page(lines))
        .collect::<Vec<_>>()
        .join("\n\n---\n\n")
}

fn markdown_page(lines: &[ExtractedTextLine]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut sizes: Vec<f32> = lines
        .iter()
        .map(|line| line.font_size)
        .filter(|size| size.is_finite() && *size > 0.0)
        .collect();
    sizes.sort_by(f32::total_cmp);
    let typical_font_size = median(&sizes).unwrap_or(0.0);

    let mut gaps: Vec<f32> = lines
        .windows(2)
        .filter(|pair| {
            let size = pair[0].font_size.max(pair[1].font_size);
            size <= 0.0 || (pair[0].font_size - pair[1].font_size).abs() <= size * 0.15
        })
        .map(|pair| pair[0].baseline_y - pair[1].baseline_y)
        .filter(|gap| gap.is_finite() && *gap > 0.0)
        .collect();
    gaps.sort_by(f32::total_cmp);
    let typical_line_gap = median(&gaps).unwrap_or(typical_font_size.max(1.0));

    let mut paragraphs = Vec::new();
    let mut current = String::new();
    for (index, line) in lines.iter().enumerate() {
        let heading_level = if typical_font_size > 0.0
            && line.font_size >= typical_font_size * 1.8
            && line.text.len() < 100
        {
            1
        } else if typical_font_size > 0.0
            && line.font_size >= typical_font_size * 1.35
            && line.text.len() < 140
        {
            2
        } else {
            0
        };
        if heading_level > 0 {
            if !current.is_empty() {
                paragraphs.push(std::mem::take(&mut current));
            }
            paragraphs.push(format!("{} {}", "#".repeat(heading_level), line.text));
            continue;
        }

        let gap = index
            .checked_sub(1)
            .map(|previous| lines[previous].baseline_y - line.baseline_y)
            .unwrap_or(0.0);
        let paragraph_gap = (typical_line_gap * 1.2).max(typical_font_size * 1.7);
        if !current.is_empty() && gap > paragraph_gap {
            paragraphs.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(&line.text);
    }
    if !current.is_empty() {
        paragraphs.push(current);
    }
    paragraphs.join("\n\n")
}

fn median(values: &[f32]) -> Option<f32> {
    match values.len() {
        0 => None,
        count if count % 2 == 1 => Some(values[count / 2]),
        count => Some((values[count / 2 - 1] + values[count / 2]) / 2.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_uses_larger_font_lines_as_headings_and_large_gaps_as_paragraphs() {
        let page = vec![
            ExtractedTextLine {
                text: "Overview".to_owned(),
                font_size: 24.0,
                baseline_y: 700.0,
            },
            ExtractedTextLine {
                text: "First line".to_owned(),
                font_size: 12.0,
                baseline_y: 660.0,
            },
            ExtractedTextLine {
                text: "continued".to_owned(),
                font_size: 12.0,
                baseline_y: 646.0,
            },
            ExtractedTextLine {
                text: "New paragraph".to_owned(),
                font_size: 12.0,
                baseline_y: 610.0,
            },
        ];

        assert_eq!(
            markdown_page(&page),
            "# Overview\n\nFirst line continued\n\nNew paragraph"
        );
    }

    #[test]
    fn plain_text_separates_pages_with_a_form_feed() {
        let pages = vec![
            vec![ExtractedTextLine {
                text: "Page one".to_owned(),
                font_size: 12.0,
                baseline_y: 700.0,
            }],
            vec![ExtractedTextLine {
                text: "Page two".to_owned(),
                font_size: 12.0,
                baseline_y: 700.0,
            }],
        ];
        assert_eq!(plain_text(&pages), "Page one\n\u{000c}\nPage two");
    }
}
