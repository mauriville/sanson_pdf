use std::{
    fs,
    io::{Cursor, Write},
    path::{Path, PathBuf},
};

use crate::PdfError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SplitMode {
    /// Create one output PDF for each input page.
    EveryPage,
    /// Create output PDFs containing up to this many consecutive pages each.
    PagesPerFile(usize),
}

/// Splits a PDF into pages or consecutive page groups.
///
/// Output names use the input stem and a one-based, zero-padded chunk number.
pub fn split_pdf(
    input: impl AsRef<Path>,
    output_directory: impl AsRef<Path>,
    mode: SplitMode,
) -> Result<Vec<PathBuf>, PdfError> {
    split_with(input.as_ref(), output_directory.as_ref(), |page_count| {
        let pages_per_file = match mode {
            SplitMode::EveryPage => 1,
            SplitMode::PagesPerFile(0) => {
                return Err(PdfError::Tool(
                    "pages per split file must be greater than zero".to_owned(),
                ));
            }
            SplitMode::PagesPerFile(pages) => pages,
        };
        Ok((1..=page_count)
            .step_by(pages_per_file)
            .map(|first| {
                let last = first
                    .saturating_add(u32::try_from(pages_per_file - 1).unwrap_or(u32::MAX))
                    .min(page_count);
                (first..=last).collect()
            })
            .collect())
    })
}

/// Creates one PDF per semicolon-separated page group, in source page order.
pub fn split_pdf_ranges(
    input: &Path,
    output_directory: &Path,
    ranges: &str,
) -> Result<Vec<PathBuf>, PdfError> {
    split_with(input, output_directory, |count| {
        ranges
            .split(';')
            .map(|range| {
                crate::parse_page_range(range, count)
                    .map(|pages| pages.into_iter().map(|page| page + 1).collect())
            })
            .collect()
    })
}

fn split_with(
    input: &Path,
    output_directory: &Path,
    groups: impl FnOnce(u32) -> Result<Vec<Vec<u32>>, PdfError>,
) -> Result<Vec<PathBuf>, PdfError> {
    let bytes = fs::read(input).map_err(|error| PdfError::Io(error.to_string()))?;
    let document =
        lopdf::Document::load_mem(&bytes).map_err(|error| PdfError::Tool(error.to_string()))?;
    let page_count = document.get_pages().len() as u32;
    if page_count == 0 {
        return Err(PdfError::EmptyPageSelection);
    }
    let groups = groups(page_count)?;
    fs::create_dir_all(output_directory).map_err(|error| PdfError::Io(error.to_string()))?;
    let stem = input
        .file_stem()
        .map(|value| value.to_string_lossy().into_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "split".to_owned());
    let mut output_paths = Vec::new();

    for (chunk_index, keep) in groups.into_iter().enumerate() {
        let keep: std::collections::HashSet<_> = keep.into_iter().collect();
        let delete: Vec<u32> = (1..=page_count)
            .filter(|page| !keep.contains(page))
            .collect();
        let mut chunk = document.clone();
        chunk.delete_pages(&delete);
        chunk.prune_objects();

        let mut output = Cursor::new(Vec::new());
        chunk
            .save_to(&mut output)
            .map_err(|error| PdfError::Tool(error.to_string()))?;
        let path = output_directory.join(format!("{stem}-{:03}.pdf", chunk_index + 1));
        write_atomically(&path, output.get_ref())?;
        output_paths.push(path);
    }
    Ok(output_paths)
}

fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), PdfError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|error| PdfError::Io(error.to_string()))?;
    let mut temporary =
        tempfile::NamedTempFile::new_in(parent).map_err(|error| PdfError::Io(error.to_string()))?;
    temporary
        .write_all(bytes)
        .map_err(|error| PdfError::Io(error.to_string()))?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|error| PdfError::Io(error.to_string()))?;
    temporary
        .persist(path)
        .map_err(|error| PdfError::Io(error.error.to_string()))?;
    Ok(())
}
