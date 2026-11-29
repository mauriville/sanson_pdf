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
    let input = input.as_ref();
    let output_directory = output_directory.as_ref();
    let bytes = fs::read(input).map_err(|error| PdfError::Io(error.to_string()))?;
    let document =
        lopdf::Document::load_mem(&bytes).map_err(|error| PdfError::Tool(error.to_string()))?;
    let page_count = document.get_pages().len() as u32;
    if page_count == 0 {
        return Err(PdfError::EmptyPageSelection);
    }
    let pages_per_file = match mode {
        SplitMode::EveryPage => 1,
        SplitMode::PagesPerFile(0) => {
            return Err(PdfError::Tool(
                "pages per split file must be greater than zero".to_owned(),
            ));
        }
        SplitMode::PagesPerFile(pages) => pages,
    };
    fs::create_dir_all(output_directory).map_err(|error| PdfError::Io(error.to_string()))?;
    let stem = input
        .file_stem()
        .map(|value| value.to_string_lossy().into_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "split".to_owned());
    let mut output_paths = Vec::new();

    for (chunk_index, first) in (1..=page_count).step_by(pages_per_file).enumerate() {
        let last = first
            .saturating_add(pages_per_file.saturating_sub(1) as u32)
            .min(page_count);
        let keep: Vec<u32> = (first..=last).collect();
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
