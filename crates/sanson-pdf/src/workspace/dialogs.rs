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
