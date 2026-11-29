use std::{io::Write, path::Path};

use super::*;

use sanson_core::tools::{
    CropMargins, ImageFormat, ImagesToPdfOptions, PageFit, PageNumberOptions, ProtectOptions,
    ProtectPermissions, RepairMethod, SplitMode, TextFormat, WatermarkOptions, add_page_numbers,
    add_text_watermark, crop_pdf, extract_text_from_document, images_to_pdf,
    pdf_to_images_from_document, protect_pdf, repair_pdf, split_pdf, unlock_pdf,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ToolPasswordAction {
    Protect,
    Unlock,
    Repair,
}

impl Workspace {
    pub(super) fn open_tools_dialog(&mut self, cx: &mut Context<Self>) {
        if self.document.is_some() {
            self.active_dialog = Some(WorkspaceDialog::Tools);
            cx.notify();
        }
    }

    pub(super) fn begin_protect_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.current_doc.is_none() {
            return;
        }
        self.tool_password_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        self.tool_password_action = Some(ToolPasswordAction::Protect);
        self.active_dialog = Some(WorkspaceDialog::ToolPassword);
        cx.notify();
    }

    pub(super) fn begin_unlock_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.current_path.is_none() {
            return;
        }
        self.tool_password_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        self.tool_password_action = Some(ToolPasswordAction::Unlock);
        self.active_dialog = Some(WorkspaceDialog::ToolPassword);
        cx.notify();
    }

    pub(super) fn submit_tool_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = self.tool_password_action.take() else {
            self.active_dialog = Some(WorkspaceDialog::Tools);
            cx.notify();
            return;
        };
        let password = self.tool_password_input.read(cx).unmask_value().to_string();
        if password.is_empty() {
            window.push_notification(
                Notification::error("Enter a non-empty password.".to_owned()),
                cx,
            );
            self.tool_password_action = Some(action);
            return;
        }
        self.tool_password_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        match action {
            ToolPasswordAction::Protect => {
                let password = password.clone();
                self.run_current_file_tool(
                    window,
                    cx,
                    "protected.pdf",
                    "Protect PDF",
                    move |input, output| {
                        protect_pdf(
                            input,
                            output,
                            ProtectOptions {
                                user_password: &password,
                                owner_password: None,
                                permissions: ProtectPermissions::default(),
                            },
                        )?;
                        Ok("Protected PDF saved.".to_owned())
                    },
                );
            }
            ToolPasswordAction::Unlock => {
                self.run_unlock_tool(password, window, cx);
            }
            ToolPasswordAction::Repair => {
                self.run_repair_tool(Some(password), window, cx);
            }
        }
    }

    pub(super) fn start_split_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose a folder for split pages".into()),
        });
        self.active_dialog = None;
        self.status = "Choose a destination folder…".to_owned();
        cx.notify();
        let (Some(engine), Some(doc), Some(source_path)) = (
            self.engine.clone(),
            self.current_doc,
            self.current_path.clone(),
        ) else {
            return;
        };
        let edits = self.pending_form_edits();
        let window_handle = window.window_handle();
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(directory) = paths.into_iter().next() else {
                return;
            };
            let staged_source = source_path.clone();
            let result = cx
                .background_spawn(async move {
                    let temp = tempfile::tempdir().map_err(|error| {
                        PdfError::Io(format!("could not create a temporary directory: {error}"))
                    })?;
                    let input = staged_pdf_path(&temp, &staged_source);
                    apply_form_edits(&engine, doc, edits).await?;
                    engine.save(doc, input.clone()).await?;
                    let outputs = split_pdf(&input, &directory, SplitMode::EveryPage)?;
                    Ok::<_, PdfError>(format!("Split PDF into {} files.", outputs.len()))
                })
                .await;
            finish_tool(
                view,
                window_handle,
                Some(doc),
                result,
                "Could not split PDF",
                cx,
            );
        })
        .detach();
    }

    pub(super) fn start_pdf_to_images_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose a folder for rendered pages".into()),
        });
        self.active_dialog = None;
        self.status = "Choose an image destination folder…".to_owned();
        cx.notify();
        let (Some(engine), Some(document)) = (self.engine.clone(), self.document.clone()) else {
            return;
        };
        let doc = document.id;
        let edits = self.pending_form_edits();
        let window_handle = window.window_handle();
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(directory) = paths.into_iter().next() else {
                return;
            };
            let operation_engine = engine.clone();
            let result = cx
                .background_spawn(async move {
                    apply_form_edits(&operation_engine, doc, edits).await?;
                    let outputs = pdf_to_images_from_document(
                        &operation_engine,
                        &document,
                        directory,
                        150.0,
                        ImageFormat::Png,
                    )
                    .await?;
                    Ok::<_, PdfError>(format!("Rendered {} page images.", outputs.len()))
                })
                .await;
            finish_tool(
                view,
                window_handle,
                Some(doc),
                result,
                "Could not render PDF pages",
                cx,
            );
        })
        .detach();
    }

    pub(super) fn start_images_to_pdf_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let images = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Choose images to combine into a PDF".into()),
        });
        let directory = self
            .current_path
            .as_ref()
            .and_then(|path| path.parent())
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let source_path = self.current_path.clone();
        self.active_dialog = None;
        self.status = "Choose images and a destination…".to_owned();
        cx.notify();
        let window_handle = window.window_handle();
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(images))) = images.await else {
                return;
            };
            let Some(save_path) = view
                .update(cx, |_, cx| {
                    cx.prompt_for_new_path(&directory, Some("images.pdf"))
                })
                .ok()
            else {
                return;
            };
            let Ok(Ok(Some(output))) = save_path.await else {
                return;
            };
            let result = if source_path
                .as_ref()
                .is_some_and(|source| same_path(&output, source))
            {
                Err(PdfError::Tool(
                    "choose a new output path so the open source file is not replaced".to_owned(),
                ))
            } else {
                cx.background_spawn(async move {
                    images_to_pdf(
                        &images,
                        &output,
                        ImagesToPdfOptions {
                            dpi: 150.0,
                            page_fit: PageFit::A4,
                        },
                    )?;
                    Ok::<_, PdfError>(format!("Created PDF at {}.", output.display()))
                })
                .await
            };
            finish_tool(
                view,
                window_handle,
                None,
                result,
                "Could not create PDF from images",
                cx,
            );
        })
        .detach();
    }

    pub(super) fn start_page_numbers_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_current_file_tool(
            window,
            cx,
            "numbered.pdf",
            "Add page numbers",
            |input, output| {
                add_page_numbers(input, output, &PageNumberOptions::default())?;
                Ok("Page-numbered PDF saved.".to_owned())
            },
        );
    }

    pub(super) fn start_watermark_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_current_file_tool(
            window,
            cx,
            "watermarked.pdf",
            "Add watermark",
            |input, output| {
                add_text_watermark(input, output, &WatermarkOptions::default())?;
                Ok("Watermarked PDF saved.".to_owned())
            },
        );
    }

    pub(super) fn start_crop_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_current_file_tool(window, cx, "cropped.pdf", "Crop pages", |input, output| {
            crop_pdf(
                input,
                output,
                CropMargins {
                    left: 24.0,
                    top: 24.0,
                    right: 24.0,
                    bottom: 24.0,
                },
            )?;
            Ok("Cropped PDF saved (MediaBox preserved).".to_owned())
        });
    }

    pub(super) fn start_repair_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .document
            .as_ref()
            .is_some_and(|document| document.encrypted)
        {
            self.tool_password_input.update(cx, |input, cx| {
                input.set_value("", window, cx);
            });
            self.tool_password_action = Some(ToolPasswordAction::Repair);
            self.active_dialog = Some(WorkspaceDialog::ToolPassword);
            cx.notify();
            return;
        }
        self.run_repair_tool(None, window, cx);
    }

    fn run_repair_tool(
        &mut self,
        password: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        self.run_current_async_tool(
            window,
            cx,
            "repaired.pdf",
            "Repair PDF",
            move |engine, input, output| async move {
                let report = repair_pdf(&engine, input, output, password.as_deref()).await?;
                Ok(format!(
                    "Repaired {} pages using {}.",
                    report.page_count,
                    match report.method {
                        RepairMethod::Pdfium => "PDFium",
                        RepairMethod::LopdfFallback => "lopdf fallback",
                    }
                ))
            },
            Some(engine),
        );
    }

    pub(super) fn start_text_tool(
        &mut self,
        markdown: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let format = if markdown {
            TextFormat::Markdown
        } else {
            TextFormat::Plain
        };
        let extension = if markdown { "md" } else { "txt" };
        let suggestion = format!("extracted-text.{extension}");
        let (Some(engine), Some(document)) = (self.engine.clone(), self.document.clone()) else {
            return;
        };
        let Some(source_path) = self.current_path.as_ref() else {
            return;
        };
        let directory = source_path
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let save_path = cx.prompt_for_new_path(&directory, Some(&suggestion));
        let source_path_for_check = source_path.clone();
        let doc = document.id;
        let edits = self.pending_form_edits();
        self.active_dialog = None;
        self.status = "Extracting text…".to_owned();
        cx.notify();
        let window_handle = window.window_handle();
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(output))) = save_path.await else {
                return;
            };
            let result = if same_path(&output, &source_path_for_check) {
                Err(PdfError::Tool(
                    "choose a new output path so the open source file is not replaced".to_owned(),
                ))
            } else {
                let operation_engine = engine.clone();
                cx.background_spawn(async move {
                    apply_form_edits(&operation_engine, doc, edits).await?;
                    let text =
                        extract_text_from_document(&operation_engine, &document, format).await?;
                    write_text_file(&output, text.as_bytes())?;
                    Ok::<_, PdfError>(format!("Text saved to {}.", output.display()))
                })
                .await
            };
            finish_tool(
                view,
                window_handle,
                Some(doc),
                result,
                "Could not extract text",
                cx,
            );
        })
        .detach();
    }

    fn run_unlock_tool(&mut self, password: String, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(engine), Some(doc), Some(input)) = (
            self.engine.clone(),
            self.current_doc,
            self.current_path.clone(),
        ) else {
            return;
        };
        let directory = input
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let suggestion = default_output_name(&input, "unlocked.pdf");
        let save_path = cx.prompt_for_new_path(&directory, Some(&suggestion));
        let source_path = input.clone();
        let edits = self.pending_form_edits();
        self.active_dialog = None;
        self.status = "Choose where to save the unlocked PDF…".to_owned();
        cx.notify();
        let window_handle = window.window_handle();
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(output))) = save_path.await else {
                return;
            };
            let result = if same_path(&output, &source_path) {
                Err(PdfError::Tool(
                    "choose a new output path so the open source file is not replaced".to_owned(),
                ))
            } else {
                cx.background_spawn(async move {
                    let temp = tempfile::tempdir().map_err(|error| {
                        PdfError::Io(format!("could not create a temporary directory: {error}"))
                    })?;
                    let staged = staged_pdf_path(&temp, &input);
                    apply_form_edits(&engine, doc, edits).await?;
                    engine.save(doc, staged.clone()).await?;
                    unlock_pdf(&staged, &output, &password)?;
                    Ok::<_, PdfError>(format!("Unlocked PDF saved to {}.", output.display()))
                })
                .await
            };
            finish_tool(
                view,
                window_handle,
                Some(doc),
                result,
                "Could not unlock PDF",
                cx,
            );
        })
        .detach();
    }

    fn run_current_file_tool<F>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        suggested_name: &str,
        label: &'static str,
        operation: F,
    ) where
        F: FnOnce(PathBuf, PathBuf) -> Result<String, PdfError> + Send + 'static,
    {
        let (Some(engine), Some(doc), Some(source_path)) = (
            self.engine.clone(),
            self.current_doc,
            self.current_path.clone(),
        ) else {
            return;
        };
        let directory = source_path
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let suggestion = default_output_name(&source_path, suggested_name);
        let save_path = cx.prompt_for_new_path(&directory, Some(&suggestion));
        let edits = self.pending_form_edits();
        self.active_dialog = None;
        self.status = format!("{label}…");
        cx.notify();
        let window_handle = window.window_handle();
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(output))) = save_path.await else {
                return;
            };
            let result = if same_path(&output, &source_path) {
                Err(PdfError::Tool(
                    "choose a new output path so the open source file is not replaced".to_owned(),
                ))
            } else {
                let staged_source = source_path.clone();
                cx.background_spawn(async move {
                    let temp = tempfile::tempdir().map_err(|error| {
                        PdfError::Io(format!("could not create a temporary directory: {error}"))
                    })?;
                    let input = staged_pdf_path(&temp, &staged_source);
                    apply_form_edits(&engine, doc, edits).await?;
                    engine.save(doc, input.clone()).await?;
                    operation(input, output)
                })
                .await
            };
            finish_tool(view, window_handle, Some(doc), result, label, cx);
        })
        .detach();
    }

    fn run_current_async_tool<F, Fut>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        suggested_name: &str,
        label: &'static str,
        operation: F,
        engine_override: Option<Engine>,
    ) where
        F: FnOnce(Engine, PathBuf, PathBuf) -> Fut + Send + 'static,
        Fut: Future<Output = Result<String, PdfError>> + Send + 'static,
    {
        let (Some(engine), Some(doc), Some(source_path)) = (
            engine_override.or_else(|| self.engine.clone()),
            self.current_doc,
            self.current_path.clone(),
        ) else {
            return;
        };
        let directory = source_path
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let suggestion = default_output_name(&source_path, suggested_name);
        let save_path = cx.prompt_for_new_path(&directory, Some(&suggestion));
        let edits = self.pending_form_edits();
        self.active_dialog = None;
        self.status = format!("{label}…");
        cx.notify();
        let window_handle = window.window_handle();
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(output))) = save_path.await else {
                return;
            };
            let result = if same_path(&output, &source_path) {
                Err(PdfError::Tool(
                    "choose a new output path so the open source file is not replaced".to_owned(),
                ))
            } else {
                let staged_source = source_path.clone();
                let operation_engine = engine.clone();
                cx.background_spawn(async move {
                    let temp = tempfile::tempdir().map_err(|error| {
                        PdfError::Io(format!("could not create a temporary directory: {error}"))
                    })?;
                    let input = staged_pdf_path(&temp, &staged_source);
                    apply_form_edits(&operation_engine, doc, edits).await?;
                    operation_engine.save(doc, input.clone()).await?;
                    operation(engine, input, output).await
                })
                .await
            };
            finish_tool(view, window_handle, Some(doc), result, label, cx);
        })
        .detach();
    }
}

fn staged_pdf_path(temp: &tempfile::TempDir, source: &Path) -> PathBuf {
    let file_name = source
        .file_name()
        .unwrap_or_else(|| std::ffi::OsStr::new("document.pdf"));
    temp.path().join(file_name)
}

fn default_output_name(source: &Path, suffix: &str) -> String {
    let stem = source
        .file_stem()
        .map(|value| value.to_string_lossy().into_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "document".to_owned());
    if suffix.starts_with('.') {
        format!("{stem}{suffix}")
    } else {
        format!("{stem}-{suffix}")
    }
}

fn same_path(left: &Path, right: &Path) -> bool {
    left == right
        || (left.exists()
            && right.exists()
            && fs::canonicalize(left).ok() == fs::canonicalize(right).ok())
}

fn write_text_file(path: &Path, bytes: &[u8]) -> Result<(), PdfError> {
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

fn finish_tool(
    view: gpui_kit::WeakEntity<Workspace>,
    window_handle: gpui_kit::AnyWindowHandle,
    doc: Option<DocId>,
    result: Result<String, PdfError>,
    label: &str,
    cx: &mut gpui_kit::AsyncApp,
) {
    let notification = view.update(cx, |workspace, cx| {
        if doc.is_some() && workspace.current_doc != doc {
            return None;
        }
        match result {
            Ok(message) => {
                workspace.status = message;
                cx.notify();
                None
            }
            Err(error) => {
                tracing::error!(%error, tool = label, "PDF tool failed");
                let message = format!("{label} failed: {error}");
                workspace.status = message.clone();
                cx.notify();
                Some(message)
            }
        }
    });
    if let Ok(Some(message)) = notification {
        cx.update_window(window_handle, |_, window, cx| {
            window.push_notification(Notification::error(message), cx);
        })
        .ok();
    }
}
