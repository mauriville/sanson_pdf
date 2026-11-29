use std::{
    fs,
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    process,
};

use anyhow::{Context as _, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use futures::executor::block_on;
use sanson_core::{
    Engine, PdfError,
    tools::{
        CropMargins, ImageFormat, ImagesToPdfOptions, PageFit, PageNumberOptions,
        PageNumberPosition, ProtectOptions, ProtectPermissions, SplitMode, TextFormat,
        WatermarkOptions, add_page_numbers, add_text_watermark, crop_pdf, extract_text,
        images_to_pdf, pdf_to_images, protect_pdf, repair_pdf, split_pdf, unlock_pdf,
    },
};

#[derive(Debug, Parser)]
#[command(
    name = "sanson-cli",
    version,
    about = "Batch PDF tools from Sanson PDF"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Merge another PDF into an input PDF.
    Merge {
        input: PathBuf,
        other: PathBuf,
        output: PathBuf,
        /// Zero-based insertion point; omit to append.
        #[arg(long)]
        insert_at: Option<u32>,
    },
    /// Split a PDF into one-page or fixed-size groups.
    Split {
        input: PathBuf,
        output_directory: PathBuf,
        /// Consecutive pages per file. Defaults to one page per file.
        #[arg(long, default_value_t = 1)]
        pages_per_file: usize,
    },
    /// Protect a PDF using AES-256 Revision 6.
    Protect {
        input: PathBuf,
        output: PathBuf,
        /// Read the user password from stdin instead of a hidden terminal prompt.
        #[arg(long)]
        password_stdin: bool,
        #[arg(long)]
        deny_print: bool,
        #[arg(long)]
        deny_high_quality_print: bool,
        #[arg(long)]
        deny_modify: bool,
        #[arg(long)]
        deny_copy: bool,
        #[arg(long)]
        deny_annotations: bool,
        #[arg(long)]
        deny_form_filling: bool,
        #[arg(long)]
        deny_assembly: bool,
    },
    /// Remove encryption after validating the password.
    Unlock {
        input: PathBuf,
        output: PathBuf,
        #[arg(long)]
        password_stdin: bool,
    },
    /// Convert images to a PDF, one image per page.
    #[command(name = "images-to-pdf")]
    ImagesToPdf {
        #[arg(required = true, num_args = 1..)]
        images: Vec<PathBuf>,
        #[arg(long)]
        output: PathBuf,
        #[arg(long, default_value_t = 150.0)]
        dpi: f32,
        #[arg(long, value_enum, default_value_t = FitArgument::A4)]
        fit: FitArgument,
    },
    /// Render every PDF page to PNG or JPEG files.
    #[command(name = "to-images")]
    ToImages {
        input: PathBuf,
        output_directory: PathBuf,
        #[arg(long, default_value_t = 150.0)]
        dpi: f32,
        #[arg(long, value_enum, default_value_t = ImageFormatArgument::Png)]
        format: ImageFormatArgument,
        #[arg(long)]
        password_stdin: bool,
    },
    /// Add page numbers to a PDF.
    #[command(name = "page-numbers")]
    PageNumbers {
        input: PathBuf,
        output: PathBuf,
        #[arg(long, default_value = "{page} / {total}")]
        format: String,
        #[arg(long, default_value_t = 10.0)]
        font_size: f32,
        #[arg(long, default_value_t = 24.0)]
        margin: f32,
        #[arg(long, value_enum, default_value_t = PositionArgument::BottomRight)]
        position: PositionArgument,
    },
    /// Add a translucent text watermark to every page.
    Watermark {
        input: PathBuf,
        output: PathBuf,
        #[arg(long, default_value = "DRAFT")]
        text: String,
        #[arg(long, default_value_t = 64.0)]
        font_size: f32,
        #[arg(long, default_value_t = 0.22)]
        opacity: f32,
        /// Rotation as seen on the page; positive values rotate clockwise.
        #[arg(long, default_value_t = -45.0)]
        rotation: f32,
    },
    /// Set non-destructive CropBox margins while preserving MediaBox.
    Crop {
        input: PathBuf,
        output: PathBuf,
        #[arg(long, default_value_t = 24.0)]
        left: f32,
        #[arg(long, default_value_t = 24.0)]
        top: f32,
        #[arg(long, default_value_t = 24.0)]
        right: f32,
        #[arg(long, default_value_t = 24.0)]
        bottom: f32,
    },
    /// Rewrite a PDF with PDFium, falling back to lopdf's lenient parser.
    Repair {
        input: PathBuf,
        output: PathBuf,
        #[arg(long)]
        password_stdin: bool,
    },
    /// Extract text as plain text or best-effort Markdown.
    Text {
        input: PathBuf,
        output: PathBuf,
        #[arg(long, value_enum, default_value_t = TextFormatArgument::Plain)]
        format: TextFormatArgument,
        #[arg(long)]
        password_stdin: bool,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
enum FitArgument {
    Image,
    A4,
    Letter,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
enum ImageFormatArgument {
    Png,
    Jpeg,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
enum PositionArgument {
    BottomCenter,
    BottomRight,
    TopCenter,
    TopRight,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
enum TextFormatArgument {
    Plain,
    Markdown,
}

fn main() {
    let cli = Cli::parse_from(wild::args_os());
    if let Err(error) = run(cli) {
        eprintln!("Error: {error:#}");
        process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Merge {
            input,
            other,
            output,
            insert_at,
        } => {
            let engine = Engine::start().context("could not start the PDF engine")?;
            let meta = block_on(engine.open(input, None)).context("could not open input PDF")?;
            let result = block_on(async {
                let operation = async {
                    engine
                        .merge_from(meta.id, other, insert_at.unwrap_or(meta.page_count))
                        .await?;
                    engine.save(meta.id, output.clone()).await
                }
                .await;
                let close = engine.close(meta.id).await;
                operation?;
                close
            });
            result.context("could not merge PDFs")?;
            println!("Merged PDF saved to {}.", output.display());
        }
        Command::Split {
            input,
            output_directory,
            pages_per_file,
        } => {
            let mode = if pages_per_file == 1 {
                SplitMode::EveryPage
            } else {
                SplitMode::PagesPerFile(pages_per_file)
            };
            let outputs =
                split_pdf(&input, &output_directory, mode).context("could not split PDF")?;
            println!("Created {} PDF files.", outputs.len());
        }
        Command::Protect {
            input,
            output,
            password_stdin,
            deny_print,
            deny_high_quality_print,
            deny_modify,
            deny_copy,
            deny_annotations,
            deny_form_filling,
            deny_assembly,
        } => {
            let password = read_password(password_stdin, "PDF user password")?;
            protect_pdf(
                &input,
                &output,
                ProtectOptions {
                    user_password: &password,
                    owner_password: None,
                    permissions: ProtectPermissions {
                        allow_print: !deny_print,
                        allow_high_quality_print: !deny_high_quality_print,
                        allow_modify: !deny_modify,
                        allow_copy: !deny_copy,
                        allow_annotations: !deny_annotations,
                        allow_form_filling: !deny_form_filling,
                        allow_assembly: !deny_assembly,
                    },
                },
            )
            .context("could not protect PDF")?;
            println!("Protected PDF saved to {}.", output.display());
        }
        Command::Unlock {
            input,
            output,
            password_stdin,
        } => {
            let password = read_password(password_stdin, "PDF password")?;
            unlock_pdf(&input, &output, &password).context("could not unlock PDF")?;
            println!("Unlocked PDF saved to {}.", output.display());
        }
        Command::ImagesToPdf {
            images,
            output,
            dpi,
            fit,
        } => {
            images_to_pdf(
                &images,
                &output,
                ImagesToPdfOptions {
                    dpi,
                    page_fit: match fit {
                        FitArgument::Image => PageFit::ImageSize,
                        FitArgument::A4 => PageFit::A4,
                        FitArgument::Letter => PageFit::Letter,
                    },
                },
            )
            .context("could not create PDF from images")?;
            println!("Created PDF at {}.", output.display());
        }
        Command::ToImages {
            input,
            output_directory,
            dpi,
            format,
            password_stdin,
        } => {
            let engine = Engine::start().context("could not start the PDF engine")?;
            let password = block_on(password_for_path(&engine, &input, password_stdin))?;
            let paths = block_on(pdf_to_images(
                &engine,
                &input,
                &output_directory,
                dpi,
                match format {
                    ImageFormatArgument::Png => ImageFormat::Png,
                    ImageFormatArgument::Jpeg => ImageFormat::Jpeg,
                },
                password.as_deref(),
            ))
            .context("could not render PDF pages")?;
            println!("Rendered {} page images.", paths.len());
        }
        Command::PageNumbers {
            input,
            output,
            format,
            font_size,
            margin,
            position,
        } => {
            add_page_numbers(
                &input,
                &output,
                &PageNumberOptions {
                    format,
                    font_size,
                    margin,
                    position: match position {
                        PositionArgument::BottomCenter => PageNumberPosition::BottomCenter,
                        PositionArgument::BottomRight => PageNumberPosition::BottomRight,
                        PositionArgument::TopCenter => PageNumberPosition::TopCenter,
                        PositionArgument::TopRight => PageNumberPosition::TopRight,
                    },
                },
            )
            .context("could not add page numbers")?;
            println!("Page-numbered PDF saved to {}.", output.display());
        }
        Command::Watermark {
            input,
            output,
            text,
            font_size,
            opacity,
            rotation,
        } => {
            add_text_watermark(
                &input,
                &output,
                &WatermarkOptions {
                    text,
                    font_size,
                    opacity,
                    rotation_degrees: rotation,
                },
            )
            .context("could not add watermark")?;
            println!("Watermarked PDF saved to {}.", output.display());
        }
        Command::Crop {
            input,
            output,
            left,
            top,
            right,
            bottom,
        } => {
            crop_pdf(
                &input,
                &output,
                CropMargins {
                    left,
                    top,
                    right,
                    bottom,
                },
            )
            .context("could not crop PDF")?;
            println!("Cropped PDF saved to {}.", output.display());
        }
        Command::Repair {
            input,
            output,
            password_stdin,
        } => {
            let engine = Engine::start().context("could not start the PDF engine")?;
            let report = match block_on(repair_pdf(&engine, &input, &output, None)) {
                Ok(report) => report,
                Err(PdfError::PasswordRequired) => {
                    let password = read_password(password_stdin, "PDF password")?;
                    block_on(repair_pdf(&engine, &input, &output, Some(&password)))
                        .context("could not repair PDF")?
                }
                Err(error) => return Err(error).context("could not repair PDF"),
            };
            println!(
                "Repaired {} pages with {:?}; saved to {}.",
                report.page_count,
                report.method,
                output.display()
            );
        }
        Command::Text {
            input,
            output,
            format,
            password_stdin,
        } => {
            let engine = Engine::start().context("could not start the PDF engine")?;
            let password = block_on(password_for_path(&engine, &input, password_stdin))?;
            let text = block_on(extract_text(
                &engine,
                &input,
                match format {
                    TextFormatArgument::Plain => TextFormat::Plain,
                    TextFormatArgument::Markdown => TextFormat::Markdown,
                },
                password.as_deref(),
            ))
            .context("could not extract text")?;
            write_text_atomically(&output, text.as_bytes())
                .with_context(|| format!("could not write {}", output.display()))?;
            println!("Text saved to {}.", output.display());
        }
    }
    Ok(())
}

async fn password_for_path(
    engine: &Engine,
    path: &Path,
    password_stdin: bool,
) -> Result<Option<String>> {
    match engine.open(path.to_path_buf(), None).await {
        Ok(meta) => {
            let requires_password = meta.encrypted;
            engine
                .close(meta.id)
                .await
                .context("could not close the PDF after checking protection")?;
            if requires_password {
                read_password(password_stdin, "PDF password").map(Some)
            } else {
                Ok(None)
            }
        }
        Err(PdfError::PasswordRequired) => read_password(password_stdin, "PDF password").map(Some),
        Err(error) => Err(error).context("could not inspect PDF protection"),
    }
}

fn read_password(from_stdin: bool, prompt: &str) -> Result<String> {
    let password = if from_stdin {
        let mut line = String::new();
        io::stdin()
            .lock()
            .read_line(&mut line)
            .context("could not read password from stdin")?;
        line.trim_end_matches(['\r', '\n']).to_owned()
    } else {
        rpassword::prompt_password(format!("{prompt}: "))
            .context("could not read password from terminal")?
    };
    if password.is_empty() {
        bail!("password must not be empty");
    }
    Ok(password)
}

fn write_text_atomically(path: &Path, contents: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).with_context(|| format!("could not create {}", parent.display()))?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)
        .with_context(|| format!("could not create temporary file in {}", parent.display()))?;
    temporary.write_all(contents)?;
    temporary.as_file().sync_all()?;
    temporary
        .persist(path)
        .map_err(|error| error.error)
        .with_context(|| format!("could not replace {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line_accepts_the_batch_tool_commands() {
        let cli = Cli::try_parse_from([
            "sanson-cli",
            "page-numbers",
            "input.pdf",
            "output.pdf",
            "--position",
            "top-center",
        ])
        .expect("page-number options should parse");
        assert!(matches!(
            cli.command,
            Command::PageNumbers {
                position: PositionArgument::TopCenter,
                ..
            }
        ));

        let cli = Cli::try_parse_from([
            "sanson-cli",
            "images-to-pdf",
            "one.png",
            "two.jpg",
            "--output",
            "combined.pdf",
            "--fit",
            "letter",
        ])
        .expect("image arguments should parse");
        assert!(matches!(
            cli.command,
            Command::ImagesToPdf {
                fit: FitArgument::Letter,
                images,
                ..
            } if images.len() == 2
        ));
    }
}
