use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
};

use futures::executor::block_on;
use sanson_core::{PdfError, tools as pdf};

use crate::{DocumentSession, PdfEngine, SansonError};

#[derive(uniffi::Enum)]
pub enum NumberPosition {
    BottomLeft,
    TopLeft,
    BottomRight,
    BottomCenter,
    TopRight,
    TopCenter,
}

#[derive(uniffi::Enum)]
pub enum ImagePageFit {
    ImageSize,
    A4,
    Letter,
}

#[derive(uniffi::Record)]
pub struct Permissions {
    pub print: bool,
    pub copy: bool,
    pub modify: bool,
    pub annotate: bool,
    pub fill_forms: bool,
    pub assemble: bool,
}

#[derive(uniffi::Enum)]
pub enum PdfTool {
    CopyPdf,
    Protect {
        password: String,
        owner_password: Option<String>,
        permissions: Permissions,
    },
    Unlock {
        password: String,
    },
    Split {
        pages_per_file: u32,
        ranges: Option<String>,
    },
    PageNumbers {
        format: String,
        start: u32,
        font_size: f32,
        margin: f32,
        position: NumberPosition,
    },
    Watermark {
        text: String,
        font_size: f32,
        opacity: f32,
        angle: f32,
    },
    Crop {
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        page: Option<u32>,
    },
    Repair,
    ExportImages {
        dpi: f32,
        jpeg: bool,
    },
    CreatePdf {
        images: Vec<String>,
        dpi: f32,
        fit: ImagePageFit,
    },
    ExportText {
        markdown: bool,
    },
}

impl PdfTool {
    fn into_layout(self) -> Result<sanson_core::LayoutEdit, PdfError> {
        use sanson_core::LayoutEdit;
        Ok(match self {
            Self::PageNumbers {
                format,
                start,
                font_size,
                margin,
                position,
            } => {
                let position = match position {
                    NumberPosition::BottomLeft => pdf::PageNumberPosition::BottomLeft,
                    NumberPosition::TopLeft => pdf::PageNumberPosition::TopLeft,
                    NumberPosition::BottomRight => pdf::PageNumberPosition::BottomRight,
                    NumberPosition::BottomCenter => pdf::PageNumberPosition::BottomCenter,
                    NumberPosition::TopRight => pdf::PageNumberPosition::TopRight,
                    NumberPosition::TopCenter => pdf::PageNumberPosition::TopCenter,
                };
                LayoutEdit::Numbers(
                    pdf::PageNumberOptions {
                        format,
                        font_size,
                        margin,
                        position,
                    },
                    start,
                )
            }
            Self::Watermark {
                text,
                font_size,
                opacity,
                angle,
            } => LayoutEdit::Watermark(pdf::WatermarkOptions {
                text,
                font_size,
                opacity,
                rotation_degrees: angle,
            }),
            Self::Crop {
                left,
                top,
                right,
                bottom,
                page,
            } => LayoutEdit::Crop(
                pdf::CropMargins {
                    left,
                    top,
                    right,
                    bottom,
                },
                page,
            ),
            _ => {
                return Err(PdfError::Tool(
                    "This tool cannot change the open document".into(),
                ));
            }
        })
    }
}

#[uniffi::export]
impl DocumentSession {
    pub fn apply_layout_tool(&self, tool: PdfTool) -> Result<crate::SessionInfo, SansonError> {
        Ok(self.session.apply_layout(tool.into_layout()?)?.into())
    }
}

#[derive(uniffi::Record)]
pub struct ToolResult {
    pub paths: Vec<String>,
    pub summary: String,
}

#[uniffi::export]
impl PdfEngine {
    /// Blocking; run on a background thread. Open documents are never modified.
    pub fn run_tool(
        &self,
        tool: PdfTool,
        session: Option<Arc<DocumentSession>>,
        source: Option<String>,
        output: String,
    ) -> Result<ToolResult, SansonError> {
        Ok(self.execute_tool(
            tool,
            session.as_deref(),
            source.map(PathBuf::from),
            PathBuf::from(output),
        )?)
    }
}

impl PdfEngine {
    fn execute_tool(
        &self,
        tool: PdfTool,
        session: Option<&DocumentSession>,
        source: Option<PathBuf>,
        output: PathBuf,
    ) -> Result<ToolResult, PdfError> {
        let staging = tempfile::tempdir().map_err(io_error)?;
        let input = match (&tool, source.as_deref(), session) {
            (PdfTool::CreatePdf { .. }, _, _) => PathBuf::new(),
            (_, Some(source), _) if same_path(source, &output) => {
                return Err(PdfError::OutputIsSource);
            }
            (PdfTool::CopyPdf, _, _) => PathBuf::new(),
            (PdfTool::Unlock { .. }, Some(source), _) | (PdfTool::Repair, Some(source), None) => {
                source.to_owned()
            }
            (_, _, Some(session)) => {
                let name = source
                    .as_deref()
                    .and_then(Path::file_name)
                    .unwrap_or_else(|| "Document.pdf".as_ref());
                let input = staging.path().join(name);
                session.session.write_copy(input.clone())?;
                input
            }
            _ => return Err(PdfError::Tool("Choose a PDF first".into())),
        };
        let mut summary = "Export complete".to_owned();
        let paths = match tool {
            PdfTool::CopyPdf => {
                session
                    .ok_or_else(|| PdfError::Tool("Choose a PDF first".into()))?
                    .session
                    .write_copy(output.clone())?;
                vec![output]
            }
            PdfTool::Protect {
                password,
                owner_password,
                permissions,
            } => {
                pdf::protect_pdf(
                    &input,
                    &output,
                    pdf::ProtectOptions {
                        user_password: &password,
                        owner_password: owner_password.as_deref(),
                        permissions: pdf::ProtectPermissions {
                            allow_print: permissions.print,
                            allow_high_quality_print: permissions.print,
                            allow_modify: permissions.modify,
                            allow_copy: permissions.copy,
                            allow_annotations: permissions.annotate,
                            allow_form_filling: permissions.fill_forms,
                            allow_assembly: permissions.assemble,
                        },
                    },
                )?;
                vec![output]
            }
            PdfTool::Unlock { password } => {
                pdf::unlock_pdf(input, &output, &password)?;
                vec![output]
            }
            PdfTool::Split {
                pages_per_file,
                ranges,
            } => {
                let dir = output_folder(&output)?;
                let paths = if let Some(ranges) = ranges {
                    pdf::split_pdf_ranges(&input, dir.path(), &ranges)?
                } else {
                    pdf::split_pdf(
                        input,
                        dir.path(),
                        pdf::SplitMode::PagesPerFile(pages_per_file as usize),
                    )?
                };
                return Ok(publish_folder(dir, paths));
            }
            tool @ (PdfTool::PageNumbers { .. }
            | PdfTool::Watermark { .. }
            | PdfTool::Crop { .. }) => {
                tool.into_layout()?.export(&input, &output)?;
                vec![output]
            }
            PdfTool::Repair => {
                let report = block_on(pdf::repair_pdf(&self.engine, input, &output, None))?;
                let method = match report.method {
                    pdf::RepairMethod::Pdfium => "PDFium",
                    pdf::RepairMethod::LopdfFallback => "fallback parser",
                };
                summary = format!("Rewrote {} pages using {method}", report.page_count);
                vec![output]
            }
            PdfTool::ExportImages { dpi, jpeg } => {
                let dir = output_folder(&output)?;
                let format = if jpeg {
                    pdf::ImageFormat::Jpeg
                } else {
                    pdf::ImageFormat::Png
                };
                let paths = block_on(pdf::pdf_to_images(
                    &self.engine,
                    input,
                    dir.path(),
                    dpi,
                    format,
                    None,
                ))?;
                return Ok(publish_folder(dir, paths));
            }
            PdfTool::CreatePdf { images, dpi, fit } => {
                let images: Vec<_> = images.into_iter().map(PathBuf::from).collect();
                if images.iter().any(|image| same_path(image, &output)) {
                    return Err(PdfError::OutputIsSource);
                }
                let page_fit = match fit {
                    ImagePageFit::ImageSize => pdf::PageFit::ImageSize,
                    ImagePageFit::A4 => pdf::PageFit::A4,
                    ImagePageFit::Letter => pdf::PageFit::Letter,
                };
                pdf::images_to_pdf(&images, &output, pdf::ImagesToPdfOptions { dpi, page_fit })?;
                vec![output]
            }
            PdfTool::ExportText { markdown } => {
                let format = if markdown {
                    pdf::TextFormat::Markdown
                } else {
                    pdf::TextFormat::Plain
                };
                let text = block_on(pdf::extract_text(&self.engine, input, format, None))?;
                let parent = output
                    .parent()
                    .filter(|path| !path.as_os_str().is_empty())
                    .unwrap_or(Path::new("."));
                let mut file = tempfile::NamedTempFile::new_in(parent).map_err(io_error)?;
                file.write_all(text.as_bytes()).map_err(io_error)?;
                file.persist(&output)
                    .map_err(|error| io_error(error.error))?;
                vec![output]
            }
        };
        Ok(ToolResult {
            paths: paths.into_iter().map(path_string).collect(),
            summary,
        })
    }
}

fn same_path(left: &Path, right: &Path) -> bool {
    left == right
        || fs::canonicalize(left)
            .ok()
            .zip(fs::canonicalize(right).ok())
            .is_some_and(|(a, b)| a == b)
}

fn output_folder(parent: &Path) -> Result<tempfile::TempDir, PdfError> {
    tempfile::Builder::new()
        .prefix("Sanson PDF Export ")
        .rand_bytes(6)
        .tempdir_in(parent)
        .map_err(io_error)
}

fn publish_folder(folder: tempfile::TempDir, paths: Vec<PathBuf>) -> ToolResult {
    let summary = format!("Exported {} files", paths.len());
    ToolResult {
        paths: vec![path_string(folder.keep())],
        summary,
    }
}

fn path_string(path: PathBuf) -> String {
    path.to_string_lossy().into_owned()
}
fn io_error(error: std::io::Error) -> PdfError {
    PdfError::Io(error.to_string())
}
