use std::{
    fs,
    io::{Cursor, Write},
    path::Path,
};

use lopdf::{Document, LoadOptions};

use crate::{Engine, PdfError};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RepairMethod {
    Pdfium,
    LopdfFallback,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RepairReport {
    pub page_count: u32,
    pub method: RepairMethod,
}

/// Rewrites a PDF with PDFium, falling back to lopdf's lenient parser if needed.
pub async fn repair_pdf(
    engine: &Engine,
    input: impl AsRef<Path>,
    output: impl AsRef<Path>,
    password: Option<&str>,
) -> Result<RepairReport, PdfError> {
    let input = input.as_ref().to_path_buf();
    let output = output.as_ref().to_path_buf();
    match engine
        .open(input.clone(), password.map(str::to_owned))
        .await
    {
        Ok(meta) => {
            if meta.page_count == 0 {
                let _ = engine.close(meta.id).await;
                return Err(PdfError::EmptyPageSelection);
            }
            let page_count = meta.page_count;
            let save_result = engine.save(meta.id, output.clone()).await;
            let _ = engine.close(meta.id).await;
            match save_result {
                Ok(()) => Ok(RepairReport {
                    page_count,
                    method: RepairMethod::Pdfium,
                }),
                Err(pdfium_error) => {
                    fallback_repair(&input, &output, password, Some(pdfium_error.to_string()))
                }
            }
        }
        Err(PdfError::PasswordRequired) if password.is_none() => Err(PdfError::PasswordRequired),
        Err(pdfium_error) => {
            fallback_repair(&input, &output, password, Some(pdfium_error.to_string()))
        }
    }
}

fn fallback_repair(
    input: &Path,
    output: &Path,
    password: Option<&str>,
    pdfium_error: Option<String>,
) -> Result<RepairReport, PdfError> {
    let bytes = fs::read(input).map_err(|error| PdfError::Io(error.to_string()))?;
    let options = password.map_or_else(LoadOptions::default, LoadOptions::with_password);
    let mut document = Document::load_mem_with_options(&bytes, options).map_err(|error| {
        if matches!(error, lopdf::Error::InvalidPassword) {
            return PdfError::PasswordRequired;
        }
        let fallback_error = error.to_string();
        match pdfium_error {
            Some(pdfium_error) => PdfError::Tool(format!(
                "PDFium could not repair the input ({pdfium_error}); lopdf fallback failed ({fallback_error})"
            )),
            None => PdfError::Tool(fallback_error),
        }
    })?;
    let page_count = u32::try_from(document.get_pages().len())
        .map_err(|_| PdfError::Tool("page count exceeds the supported range".to_owned()))?;
    if page_count == 0 {
        return Err(PdfError::EmptyPageSelection);
    }
    let mut bytes = Cursor::new(Vec::new());
    document
        .save_to(&mut bytes)
        .map_err(|error| PdfError::Tool(error.to_string()))?;
    write_atomically(output, bytes.get_ref())?;
    Ok(RepairReport {
        page_count,
        method: RepairMethod::LopdfFallback,
    })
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

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{Dictionary, Object};

    #[test]
    fn lopdf_fallback_rewrites_a_valid_document() {
        let directory = tempfile::tempdir().expect("temporary directory should be created");
        let input = directory.path().join("input.pdf");
        let output = directory.path().join("output.pdf");
        let mut document = Document::with_version("1.4");
        let pages_id = document.new_object_id();
        let mut page = Dictionary::new();
        page.set("Type", Object::Name(b"Page".to_vec()));
        page.set("Parent", Object::Reference(pages_id));
        page.set(
            "MediaBox",
            Object::Array(vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Integer(612),
                Object::Integer(792),
            ]),
        );
        let page_id = document.add_object(Object::Dictionary(page));
        let mut pages = Dictionary::new();
        pages.set("Type", Object::Name(b"Pages".to_vec()));
        pages.set("Kids", Object::Array(vec![Object::Reference(page_id)]));
        pages.set("Count", Object::Integer(1));
        document.objects.insert(pages_id, Object::Dictionary(pages));
        let mut catalog = Dictionary::new();
        catalog.set("Type", Object::Name(b"Catalog".to_vec()));
        catalog.set("Pages", Object::Reference(pages_id));
        let catalog_id = document.add_object(Object::Dictionary(catalog));
        document.trailer.set("Root", Object::Reference(catalog_id));
        document
            .save(&input)
            .expect("fallback fixture should be written");

        let report = fallback_repair(
            &input,
            &output,
            None,
            Some("injected PDFium failure".to_owned()),
        )
        .expect("lopdf fallback should rewrite the document");
        assert_eq!(
            report,
            RepairReport {
                page_count: 1,
                method: RepairMethod::LopdfFallback,
            }
        );
        assert_eq!(
            Document::load(&output)
                .expect("repaired fallback output should parse")
                .get_pages()
                .len(),
            1
        );
    }
}
