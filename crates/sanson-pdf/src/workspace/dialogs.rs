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
    Settings,
    Signatures,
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
        overlays.push(centered_overlay(
            workspace.frosted_panel(render_password_prompt(workspace, cx), theme::PANEL_RADIUS),
            0.45,
        ));
    }

    if let Some(dialog) = workspace.active_dialog {
        let panel = match dialog {
            WorkspaceDialog::Extract => render_extract_dialog(workspace, cx),
            WorkspaceDialog::Merge => render_merge_dialog(cx),
            WorkspaceDialog::Tools => render_tools_dialog(cx),
            WorkspaceDialog::ToolPassword => render_tool_password_dialog(workspace, cx),
            WorkspaceDialog::Settings => render_settings_dialog(workspace, cx),
            WorkspaceDialog::Signatures => render_signatures_dialog(workspace, cx),
        };
        overlays.push(centered_overlay(
            workspace.frosted_panel(panel, theme::PANEL_RADIUS),
            0.45,
        ));
    }

    if let Some(action) = workspace.pending_action.as_ref() {
        overlays.push(centered_overlay(
            workspace.frosted_panel(render_pending_prompt(action, cx), theme::PANEL_RADIUS),
            0.55,
        ));
    }

    overlays
}

#[inline(never)]
fn render_password_prompt(workspace: &Workspace, cx: &mut Context<Workspace>) -> Div {
    v_flex()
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
                    ui::secondary_button("password-cancel", "Cancel").on_click(cx.listener(
                        |workspace, _, _, cx| {
                            workspace.open_generation = workspace.open_generation.wrapping_add(1);
                            workspace.password_path = None;
                            cx.notify();
                        },
                    )),
                )
                .child(ui::primary_button("password-submit", "Open").on_click(
                    cx.listener(|workspace, _, window, cx| workspace.submit_password(window, cx)),
                )),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme::secondary_text())
                .child(workspace.status.clone()),
        )
}

#[inline(never)]
fn render_pending_prompt(action: &PendingAction, cx: &mut Context<Workspace>) -> Div {
    let action_label = match action {
        PendingAction::Open(path) => format!(
            "Save changes before opening {}?",
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string())
        ),
        PendingAction::Close => "Save changes before closing?".to_owned(),
    };
    v_flex()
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
                .child(ui::secondary_button("unsaved-cancel", "Cancel").on_click(
                    cx.listener(|workspace, _, _, cx| workspace.cancel_pending_action(cx)),
                ))
                .child(
                    ui::secondary_button("unsaved-discard", "Don’t Save").on_click(cx.listener(
                        |workspace, _, window, cx| workspace.continue_without_saving(window, cx),
                    )),
                )
                .child(ui::primary_button("unsaved-save", "Save").on_click(
                    cx.listener(|workspace, _, window, cx| workspace.save_pending(window, cx)),
                )),
        )
}

#[inline(never)]
fn render_extract_dialog(workspace: &Workspace, cx: &mut Context<Workspace>) -> Div {
    v_flex()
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
                    ui::secondary_button("extract-cancel", "Cancel").on_click(cx.listener(
                        |workspace, _, _, cx| {
                            workspace.active_dialog = None;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    ui::primary_button("extract-confirm", "Choose destination…").on_click(
                        cx.listener(|workspace, _, window, cx| workspace.extract_range(window, cx)),
                    ),
                ),
        )
}

#[inline(never)]
fn render_merge_dialog(cx: &mut Context<Workspace>) -> Div {
    v_flex()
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
                    ui::secondary_button("merge-cancel", "Cancel").on_click(cx.listener(
                        |workspace, _, _, cx| {
                            workspace.active_dialog = None;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    ui::secondary_button("merge-start", "At start").on_click(cx.listener(
                        |workspace, _, window, cx| {
                            workspace.merge_with_picker(MergePlacement::Start, window, cx)
                        },
                    )),
                )
                .child(
                    ui::secondary_button("merge-end", "At end").on_click(cx.listener(
                        |workspace, _, window, cx| {
                            workspace.merge_with_picker(MergePlacement::End, window, cx)
                        },
                    )),
                )
                .child(
                    ui::primary_button("merge-after-current", "After current").on_click(
                        cx.listener(|workspace, _, window, cx| {
                            workspace.merge_with_picker(MergePlacement::AfterCurrent, window, cx)
                        }),
                    ),
                ),
        )
}

#[inline(never)]
fn render_tools_dialog(cx: &mut Context<Workspace>) -> Div {
    v_flex()
        .w(px(460.0))
        .gap_3()
        .p_5()
        .child(Label::new("PDF tools").text_color(theme::primary_text()))
        .child(
            div()
                .text_sm()
                .text_color(theme::secondary_text())
                .child("Create a new output file; the open document is left unchanged."),
        )
        .child(div().text_xs().text_color(theme::secondary_text()).child(
            "Defaults: A4 at 150 DPI, PNG at 150 DPI, DRAFT watermark, and 24 pt crop margins.",
        ))
        .child(
            h_flex()
                .gap_2()
                .child(
                    ui::toolbar_button(
                        "tool-split",
                        "Split pages",
                        gpui_kit::assets::IconName::Scissors,
                    )
                    .flex_1()
                    .on_click(cx.listener(|workspace, _, window, cx| {
                        workspace.start_split_tool(window, cx)
                    })),
                )
                .child(
                    ui::toolbar_button(
                        "tool-to-images",
                        "PDF to images",
                        gpui_kit::assets::IconName::Images,
                    )
                    .flex_1()
                    .on_click(cx.listener(|workspace, _, window, cx| {
                        workspace.start_pdf_to_images_tool(window, cx)
                    })),
                )
                .child(
                    ui::toolbar_button(
                        "tool-images-to-pdf",
                        "Images to PDF",
                        gpui_kit::assets::IconName::Image,
                    )
                    .flex_1()
                    .on_click(cx.listener(|workspace, _, window, cx| {
                        workspace.start_images_to_pdf_tool(window, cx)
                    })),
                ),
        )
        .child(
            h_flex()
                .gap_2()
                .child(
                    ui::toolbar_button(
                        "tool-protect",
                        "Protect",
                        gpui_kit::assets::IconName::LockKeyhole,
                    )
                    .flex_1()
                    .on_click(cx.listener(|workspace, _, window, cx| {
                        workspace.begin_protect_tool(window, cx)
                    })),
                )
                .child(
                    ui::toolbar_button(
                        "tool-unlock",
                        "Unlock",
                        gpui_kit::assets::IconName::LockKeyholeOpen,
                    )
                    .flex_1()
                    .on_click(cx.listener(|workspace, _, window, cx| {
                        workspace.begin_unlock_tool(window, cx)
                    })),
                )
                .child(
                    ui::toolbar_button(
                        "tool-page-numbers",
                        "Page numbers",
                        gpui_kit::assets::IconName::ListOrdered,
                    )
                    .flex_1()
                    .on_click(cx.listener(|workspace, _, window, cx| {
                        workspace.start_page_numbers_tool(window, cx)
                    })),
                ),
        )
        .child(
            h_flex()
                .gap_2()
                .child(
                    ui::toolbar_button(
                        "tool-watermark",
                        "Watermark",
                        gpui_kit::assets::IconName::Stamp,
                    )
                    .flex_1()
                    .on_click(cx.listener(|workspace, _, window, cx| {
                        workspace.start_watermark_tool(window, cx)
                    })),
                )
                .child(
                    ui::toolbar_button("tool-crop", "Crop", gpui_kit::assets::IconName::Crop)
                        .flex_1()
                        .on_click(cx.listener(|workspace, _, window, cx| {
                            workspace.start_crop_tool(window, cx)
                        })),
                )
                .child(
                    ui::toolbar_button("tool-repair", "Repair", gpui_kit::assets::IconName::Wrench)
                        .flex_1()
                        .on_click(cx.listener(|workspace, _, window, cx| {
                            workspace.start_repair_tool(window, cx)
                        })),
                ),
        )
        .child(
            h_flex()
                .gap_2()
                .child(
                    ui::toolbar_button(
                        "tool-text",
                        "PDF to text",
                        gpui_kit::assets::IconName::FileText,
                    )
                    .flex_1()
                    .on_click(cx.listener(|workspace, _, window, cx| {
                        workspace.start_text_tool(false, window, cx)
                    })),
                )
                .child(
                    ui::toolbar_button(
                        "tool-markdown",
                        "PDF to Markdown",
                        gpui_kit::assets::IconName::FileText,
                    )
                    .flex_1()
                    .on_click(cx.listener(|workspace, _, window, cx| {
                        workspace.start_text_tool(true, window, cx)
                    })),
                ),
        )
        .child(
            h_flex()
                .justify_end()
                .child(
                    ui::primary_button("tools-done", "Done").on_click(cx.listener(
                        |workspace, _, _, cx| {
                            workspace.active_dialog = None;
                            cx.notify();
                        },
                    )),
                ),
        )
}

#[inline(never)]
fn render_tool_password_dialog(workspace: &Workspace, cx: &mut Context<Workspace>) -> Div {
    v_flex()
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
                Some(super::tools::ToolPasswordAction::Unlock)
                | Some(super::tools::ToolPasswordAction::Repair) => {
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
                    ui::secondary_button("tool-password-cancel", "Cancel").on_click(cx.listener(
                        |workspace, _, _, cx| {
                            workspace.tool_password_action = None;
                            workspace.active_dialog = Some(WorkspaceDialog::Tools);
                            cx.notify();
                        },
                    )),
                )
                .child(
                    ui::primary_button("tool-password-submit", "Continue…").on_click(cx.listener(
                        |workspace, _, window, cx| workspace.submit_tool_password(window, cx),
                    )),
                ),
        )
}

#[inline(never)]
fn render_settings_dialog(workspace: &Workspace, cx: &mut Context<Workspace>) -> Div {
    let appearance_choice = |id, label, appearance| {
        let selected = workspace.appearance_preference == appearance;
        let button = if selected {
            ui::primary_button(id, label)
        } else {
            ui::secondary_button(id, label)
        };
        button.on_click(cx.listener(move |workspace, _, window, cx| {
            workspace.set_appearance(appearance, window, cx);
        }))
    };
    v_flex()
        .w(px(380.0))
        .gap_3()
        .p_5()
        .child(Label::new("Settings").text_color(theme::primary_text()))
        .child(
            div()
                .text_sm()
                .text_color(theme::secondary_text())
                .child("Choose the appearance of Sanson PDF. PDF pages are not affected."),
        )
        .child(Label::new("Appearance").text_color(theme::primary_text()))
        .child(
            h_flex()
                .gap_2()
                .child(appearance_choice(
                    "appearance-system",
                    "System",
                    AppearancePreference::System,
                ))
                .child(appearance_choice(
                    "appearance-light",
                    "Light",
                    AppearancePreference::Light,
                ))
                .child(appearance_choice(
                    "appearance-dark",
                    "Dark",
                    AppearancePreference::Dark,
                )),
        )
        .child(Label::new("Color theme").text_color(theme::primary_text()))
        .child(
            theme::ColorTheme::ALL
                .into_iter()
                .fold(h_flex().gap_2(), |choices, color_theme| {
                    let label = color_theme.label();
                    let selected = workspace.color_theme == color_theme;
                    choices.child(
                        Button::new(format!("color-theme-{}", color_theme.key()))
                            .ghost()
                            .accessibility_label(format!("{label} color theme"))
                            .tooltip(label)
                            .h(px(36.0))
                            .w(px(36.0))
                            .px_2()
                            .rounded(px(18.0))
                            .border_2()
                            .border_color(if selected {
                                theme::accent()
                            } else {
                                theme::glass_border()
                            })
                            .child(
                                div()
                                    .size(px(16.0))
                                    .rounded(px(8.0))
                                    .bg(theme::color_theme_swatch(color_theme)),
                            )
                            .on_click(cx.listener(move |workspace, _, window, cx| {
                                workspace.set_color_theme(color_theme, window, cx);
                            })),
                    )
                }),
        )
        .child(
            if workspace.reduce_transparency {
                ui::primary_button("reduce-transparency", "✓ Reduce transparency")
            } else {
                ui::secondary_button("reduce-transparency", "Reduce transparency")
            }
            .on_click(cx.listener(|workspace, _, window, cx| {
                workspace.set_reduce_transparency(!workspace.reduce_transparency, window, cx);
            })),
        )
        .child(h_flex().justify_end().child(
            ui::secondary_button("settings-done", "Done").on_click(cx.listener(
                |workspace, _, _, cx| {
                    workspace.active_dialog = None;
                    cx.notify();
                },
            )),
        ))
}

#[inline(never)]
fn render_signatures_dialog(workspace: &Workspace, cx: &mut Context<Workspace>) -> Div {
    let mut choices = v_flex().gap_2();
    for (index, path) in workspace.signatures.iter().cloned().enumerate() {
        let label = path
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("Signature {}", index + 1));
        choices = choices.child(
            ui::toolbar_button(
                format!("saved-signature-{index}"),
                label,
                gpui_kit::assets::IconName::Signature,
            )
            .on_click(cx.listener(move |workspace, _, _, cx| {
                workspace.active_dialog = None;
                workspace.choose_saved_signature(path.clone(), cx);
            })),
        );
    }
    v_flex()
        .w(px(390.0))
        .gap_3()
        .p_5()
        .child(Label::new("Sign document").text_color(theme::primary_text()))
        .child(
            div()
                .text_sm()
                .text_color(theme::secondary_text())
                .child("Import a signature or place one you have already saved."),
        )
        .child(
            h_flex()
                .gap_2()
                .child(
                    ui::toolbar_button(
                        "import-signature",
                        "Import signature",
                        gpui_kit::assets::IconName::FilePlus,
                    )
                    .on_click(cx.listener(|workspace, _, _, cx| {
                        workspace.active_dialog = None;
                        workspace.import_signature(false, cx);
                    })),
                )
                .child(
                    ui::toolbar_button(
                        "import-signature-remove-white",
                        "Remove white",
                        gpui_kit::assets::IconName::Eraser,
                    )
                    .on_click(cx.listener(|workspace, _, _, cx| {
                        workspace.active_dialog = None;
                        workspace.import_signature(true, cx);
                    })),
                ),
        )
        .child(choices)
        .child(h_flex().justify_end().child(
            ui::secondary_button("signatures-done", "Done").on_click(cx.listener(
                |workspace, _, _, cx| {
                    workspace.active_dialog = None;
                    cx.notify();
                },
            )),
        ))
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
