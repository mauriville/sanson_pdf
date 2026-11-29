use super::*;

#[derive(Clone)]
pub(super) enum PendingAction {
    Open(PathBuf),
    Close,
}

#[derive(Clone, Copy)]
pub(super) enum WorkspaceDialog {
    Extract,
    Merge,
    Tools,
    ToolPassword,
}

#[derive(Clone, Copy)]
pub(super) enum MergePlacement {
    Start,
    End,
    AfterCurrent,
}

pub(super) fn render(
    workspace: &mut Workspace,
    cx: &mut Context<Workspace>,
) -> Vec<gpui_kit::AnyElement> {
    let mut overlays = Vec::new();
    if workspace.password_path.is_some() {
        let prompt = v_flex()
            .w(px(360.0))
            .gap_3()
            .p_5()
            .child(Label::new("Password required").text_color(theme::primary_text()))
            .child(
                div()
                    .text_sm()
                    .text_color(theme::secondary_text())
                    .child("Enter the password to open this PDF."),
            )
            .child(Input::new(&workspace.password_input).mask_toggle())
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("password-cancel")
                            .ghost()
                            .label("Cancel")
                            .on_click(cx.listener(|workspace, _, _, cx| {
                                workspace.open_generation =
                                    workspace.open_generation.wrapping_add(1);
                                workspace.password_path = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("password-submit")
                            .label("Open")
                            .on_click(cx.listener(|workspace, _, window, cx| {
                                workspace.submit_password(window, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme::secondary_text())
                    .child(workspace.status.clone()),
            );
        overlays.push(centered_overlay(crate::glass::panel(prompt, 16.0), 0.45));
    }

    if let Some(dialog) = workspace.active_dialog {
        let panel = match dialog {
            WorkspaceDialog::Extract => v_flex()
                .w(px(380.0))
                .gap_3()
                .p_5()
                .child(Label::new("Extract pages").text_color(theme::primary_text()))
                .child(
                    div()
                        .text_sm()
                        .text_color(theme::secondary_text())
                        .child("Enter pages or ranges, such as 1-3, 5. Page numbers start at 1."),
                )
                .child(Input::new(&workspace.extract_range_input))
                .child(
                    h_flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("extract-cancel")
                                .ghost()
                                .label("Cancel")
                                .on_click(cx.listener(|workspace, _, _, cx| {
                                    workspace.active_dialog = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("extract-confirm")
                                .label("Choose destination…")
                                .on_click(cx.listener(|workspace, _, window, cx| {
                                    workspace.extract_range(window, cx)
                                })),
                        ),
                ),
            WorkspaceDialog::Merge => v_flex()
                .w(px(390.0))
                .gap_3()
                .p_5()
                .child(Label::new("Merge PDF").text_color(theme::primary_text()))
                .child(
                    div()
                        .text_sm()
                        .text_color(theme::secondary_text())
                        .child("Choose where to insert the pages from another PDF."),
                )
                .child(
                    h_flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("merge-cancel")
                                .ghost()
                                .label("Cancel")
                                .on_click(cx.listener(|workspace, _, _, cx| {
                                    workspace.active_dialog = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("merge-start")
                                .ghost()
                                .label("At start")
                                .on_click(cx.listener(|workspace, _, window, cx| {
                                    workspace.merge_with_picker(MergePlacement::Start, window, cx)
                                })),
                        )
                        .child(Button::new("merge-end").ghost().label("At end").on_click(
                            cx.listener(|workspace, _, window, cx| {
                                workspace.merge_with_picker(MergePlacement::End, window, cx)
                            }),
                        ))
                        .child(
                            Button::new("merge-after-current")
                                .label("After current")
                                .on_click(cx.listener(|workspace, _, window, cx| {
                                    workspace.merge_with_picker(
                                        MergePlacement::AfterCurrent,
                                        window,
                                        cx,
                                    )
                                })),
                        ),
                ),
            WorkspaceDialog::Tools => {
                v_flex()
                    .w(px(460.0))
                    .gap_3()
                    .p_5()
                    .child(Label::new("PDF tools").text_color(theme::primary_text()))
                    .child(
                        div().text_sm().text_color(theme::secondary_text()).child(
                            "Create a new output file; the open document is left unchanged.",
                        ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::secondary_text())
                            .child(
                                "Defaults: A4 at 150 DPI, PNG at 150 DPI, DRAFT watermark, and 24 pt crop margins.",
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("tool-split")
                                    .ghost()
                                    .label("Split pages…")
                                    .on_click(cx.listener(|workspace, _, window, cx| {
                                        workspace.start_split_tool(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("tool-to-images")
                                    .ghost()
                                    .label("PDF → Images…")
                                    .on_click(cx.listener(|workspace, _, window, cx| {
                                        workspace.start_pdf_to_images_tool(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("tool-images-to-pdf")
                                    .ghost()
                                    .label("Images → PDF…")
                                    .on_click(cx.listener(|workspace, _, window, cx| {
                                        workspace.start_images_to_pdf_tool(window, cx)
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("tool-protect")
                                    .ghost()
                                    .label("Protect…")
                                    .on_click(cx.listener(|workspace, _, window, cx| {
                                        workspace.begin_protect_tool(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("tool-unlock")
                                    .ghost()
                                    .label("Unlock…")
                                    .on_click(cx.listener(|workspace, _, window, cx| {
                                        workspace.begin_unlock_tool(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("tool-page-numbers")
                                    .ghost()
                                    .label("Page numbers…")
                                    .on_click(cx.listener(|workspace, _, window, cx| {
                                        workspace.start_page_numbers_tool(window, cx)
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("tool-watermark")
                                    .ghost()
                                    .label("Watermark…")
                                    .on_click(cx.listener(|workspace, _, window, cx| {
                                        workspace.start_watermark_tool(window, cx)
                                    })),
                            )
                            .child(Button::new("tool-crop").ghost().label("Crop…").on_click(
                                cx.listener(|workspace, _, window, cx| {
                                    workspace.start_crop_tool(window, cx)
                                }),
                            ))
                            .child(
                                Button::new("tool-repair")
                                    .ghost()
                                    .label("Repair…")
                                    .on_click(cx.listener(|workspace, _, window, cx| {
                                        workspace.start_repair_tool(window, cx)
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("tool-text")
                                    .ghost()
                                    .label("PDF → Text…")
                                    .on_click(cx.listener(|workspace, _, window, cx| {
                                        workspace.start_text_tool(false, window, cx)
                                    })),
                            )
                            .child(
                                Button::new("tool-markdown")
                                    .ghost()
                                    .label("PDF → Markdown…")
                                    .on_click(cx.listener(|workspace, _, window, cx| {
                                        workspace.start_text_tool(true, window, cx)
                                    })),
                            ),
                    )
                    .child(
                        h_flex().justify_end().child(
                            Button::new("tools-done")
                                .label("Done")
                                .on_click(cx.listener(|workspace, _, _, cx| {
                                    workspace.active_dialog = None;
                                    cx.notify();
                                })),
                        ),
                    )
            }
            WorkspaceDialog::ToolPassword => v_flex()
                .w(px(360.0))
                .gap_3()
                .p_5()
                .child(
                    Label::new(match workspace.tool_password_action {
                        Some(super::tools::ToolPasswordAction::Protect) => "Protect PDF",
                        Some(super::tools::ToolPasswordAction::Unlock) => "Unlock PDF",
                        Some(super::tools::ToolPasswordAction::Repair) => "Repair PDF",
                        None => "PDF password",
                    })
                    .text_color(theme::primary_text()),
                )
                .child(div().text_sm().text_color(theme::secondary_text()).child(
                    match workspace.tool_password_action {
                        Some(super::tools::ToolPasswordAction::Protect) => {
                            "Set a user password for a protected copy."
                        }
                        Some(super::tools::ToolPasswordAction::Unlock) => {
                            "Enter the password for the currently open PDF."
                        }
                        Some(super::tools::ToolPasswordAction::Repair) => {
                            "Enter the password for the currently open PDF."
                        }
                        None => "Enter a PDF password.",
                    },
                ))
                .child(Input::new(&workspace.tool_password_input).mask_toggle())
                .child(
                    h_flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("tool-password-cancel")
                                .ghost()
                                .label("Cancel")
                                .on_click(cx.listener(|workspace, _, _, cx| {
                                    workspace.tool_password_action = None;
                                    workspace.active_dialog = Some(WorkspaceDialog::Tools);
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("tool-password-submit")
                                .label("Continue…")
                                .on_click(cx.listener(|workspace, _, window, cx| {
                                    workspace.submit_tool_password(window, cx)
                                })),
                        ),
                ),
        };
        overlays.push(centered_overlay(crate::glass::panel(panel, 16.0), 0.45));
    }

    if let Some(action) = workspace.pending_action.as_ref() {
        let action_label = match action {
            PendingAction::Open(path) => format!(
                "Save changes before opening {}?",
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string())
            ),
            PendingAction::Close => "Save changes before closing?".to_owned(),
        };
        let prompt = v_flex()
            .w(px(380.0))
            .gap_3()
            .p_5()
            .child(Label::new("Unsaved changes").text_color(theme::primary_text()))
            .child(
                div()
                    .text_sm()
                    .text_color(theme::secondary_text())
                    .child(action_label),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("unsaved-cancel")
                            .ghost()
                            .label("Cancel")
                            .on_click(cx.listener(|workspace, _, _, cx| {
                                workspace.cancel_pending_action(cx)
                            })),
                    )
                    .child(
                        Button::new("unsaved-discard")
                            .ghost()
                            .label("Don’t Save")
                            .on_click(cx.listener(|workspace, _, window, cx| {
                                workspace.continue_without_saving(window, cx)
                            })),
                    )
                    .child(Button::new("unsaved-save").label("Save").on_click(
                        cx.listener(|workspace, _, window, cx| workspace.save_pending(window, cx)),
                    )),
            );
        overlays.push(centered_overlay(crate::glass::panel(prompt, 16.0), 0.55));
    }

    overlays
}

fn centered_overlay(content: impl IntoElement, alpha: f32) -> gpui_kit::AnyElement {
    div()
        .absolute()
        .top_0()
        .right_0()
        .bottom_0()
        .left_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui_kit::hsla(220.0, 0.2, 0.08, alpha))
        .child(content)
        .into_any_element()
}
