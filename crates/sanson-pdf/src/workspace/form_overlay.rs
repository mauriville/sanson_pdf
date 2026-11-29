use super::*;
use gpui_kit::{
    component::{Disableable as _, scroll::ScrollableElement as _},
    prelude::FluentBuilder as _,
};

pub(super) fn render_page(
    workspace: &mut Workspace,
    page_index: u32,
    zoom: f32,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Div {
    let page_fields = workspace
        .form_fields
        .iter()
        .filter(|field| field.id.page_index == page_index)
        .cloned()
        .collect::<Vec<_>>();
    let mut overlay = div().absolute().top_0().left_0().w_full().h_full();
    for field in page_fields {
        if field.read_only
            && matches!(
                field.kind,
                FormFieldKind::Text | FormFieldKind::Checkbox | FormFieldKind::RadioButton
            )
        {
            continue;
        }
        let left = field.bounds.left * zoom;
        let top = field.bounds.top * zoom;
        let width = (field.bounds.right - field.bounds.left).max(12.0) * zoom;
        let height = (field.bounds.bottom - field.bounds.top).max(12.0) * zoom;
        let id = field.id;
        let tab_index = field_tab_index(id);
        let focus_handle = workspace.form_focus_handles.get(&id).cloned();
        let editor = match field.kind {
            FormFieldKind::Text => {
                let input = workspace.form_input(&field, window, cx);
                let input = match input {
                    FormInput::Text(input) => Input::new(&input)
                        .w_full()
                        .h_full()
                        .disabled(workspace.form_edits_locked)
                        .tab_index(tab_index)
                        .into_any_element(),
                    FormInput::Multiline(input) => Textarea::new(&input)
                        .w_full()
                        .h_full()
                        .disabled(workspace.form_edits_locked)
                        .tab_index(tab_index)
                        .into_any_element(),
                };
                Some(
                    div()
                        .absolute()
                        .left(px(left))
                        .top(px(top))
                        .w(px(width.max(40.0)))
                        .h(px(height.max(18.0)))
                        .border_1()
                        .border_color(gpui_kit::hsla(212.0, 0.7, 0.45, 0.75))
                        .bg(gpui_kit::hsla(0.0, 0.0, 1.0, 0.88))
                        .child(input)
                        .into_any_element(),
                )
            }
            FormFieldKind::Checkbox => {
                let checked = match workspace.form_edits.get(&id) {
                    Some(FieldValue::Checked(value)) => *value,
                    _ => field.checked,
                };
                let mut button = Button::new(format!(
                    "form-checkbox-{}-{}",
                    id.page_index, id.annotation_index
                ))
                .ghost()
                .w_full()
                .h_full()
                .disabled(workspace.form_edits_locked)
                .tab_index(tab_index)
                .label(if checked { "✓" } else { "" });
                if let Some(focus_handle) = focus_handle.as_ref() {
                    button = button.track_focus(focus_handle);
                }
                if !field.read_only {
                    button = button.on_click(cx.listener(move |workspace, _, _, cx| {
                        workspace.set_form_edit(id, FieldValue::Checked(!checked), cx);
                    }));
                }
                Some(
                    div()
                        .absolute()
                        .left(px(left))
                        .top(px(top))
                        .w(px(width.max(16.0)))
                        .h(px(height.max(16.0)))
                        .border_1()
                        .border_color(gpui_kit::hsla(212.0, 0.55, 0.4, 0.75))
                        .bg(gpui_kit::hsla(0.0, 0.0, 1.0, 0.82))
                        .child(button)
                        .into_any_element(),
                )
            }
            FormFieldKind::RadioButton => {
                let edited_selection =
                    workspace.form_edits.iter().find_map(|(edited_id, value)| {
                        let candidate = workspace
                            .form_fields
                            .iter()
                            .find(|candidate| candidate.id == *edited_id)?;
                        (candidate.name == field.name).then_some(value).and_then(
                            |value| match value {
                                FieldValue::Checked(true) => Some(*edited_id),
                                _ => None,
                            },
                        )
                    });
                let checked =
                    edited_selection.map_or(field.checked, |selected_id| selected_id == id);
                let mut button = Button::new(format!(
                    "form-radio-{}-{}",
                    id.page_index, id.annotation_index
                ))
                .ghost()
                .w_full()
                .h_full()
                .disabled(workspace.form_edits_locked)
                .tab_index(tab_index)
                .label(if checked { "●" } else { "○" })
                .when(!field.read_only, |button| {
                    button.on_click(cx.listener(move |workspace, _, _, cx| {
                        workspace.set_form_edit(id, FieldValue::Checked(true), cx);
                    }))
                });
                if let Some(focus_handle) = focus_handle.as_ref() {
                    button = button.track_focus(focus_handle);
                }
                Some(
                    div()
                        .absolute()
                        .left(px(left))
                        .top(px(top))
                        .w(px(width.max(16.0)))
                        .h(px(height.max(16.0)))
                        .items_center()
                        .justify_center()
                        .child(button)
                        .into_any_element(),
                )
            }
            FormFieldKind::ComboBox | FormFieldKind::ListBox => {
                let selected = match workspace.form_edits.get(&id) {
                    Some(FieldValue::Selected(index)) => *index as usize,
                    _ => field
                        .options
                        .iter()
                        .position(|option| option.selected)
                        .unwrap_or(0),
                };
                let label = field
                    .options
                    .get(selected)
                    .map(|option| option.label.clone())
                    .unwrap_or_else(|| field.value.clone());
                let mut button = Button::new(format!(
                    "form-choice-{}-{}",
                    id.page_index, id.annotation_index
                ))
                .ghost()
                .w_full()
                .h_full()
                .disabled(workspace.form_edits_locked)
                .tab_index(tab_index)
                .label(format!("{label} ▾"))
                .when(!field.read_only, |button| {
                    button.on_click(cx.listener(move |workspace, _, _, cx| {
                        workspace.active_choice = Some(id);
                        cx.notify();
                    }))
                });
                if let Some(focus_handle) = focus_handle.as_ref() {
                    button = button.track_focus(focus_handle);
                }

                let active = workspace.active_choice == Some(id);
                let field_height = height.max(20.0);
                let menu_height = (field.options.len() as f32 * 30.0).min(240.0);
                let mut control = div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(width.max(64.0)))
                    .h(px(field_height + if active { menu_height } else { 0.0 }))
                    .border_1()
                    .border_color(gpui_kit::hsla(212.0, 0.55, 0.4, 0.75))
                    .bg(gpui_kit::hsla(0.0, 0.0, 1.0, 0.9))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .w_full()
                            .h(px(field_height))
                            .child(button),
                    );
                if active {
                    control = control.on_mouse_down_out(cx.listener(|workspace, _, _, cx| {
                        workspace.active_choice = None;
                        cx.notify();
                    }));
                    let mut options = v_flex()
                        .absolute()
                        .left_0()
                        .top(px(field_height))
                        .w(px(width.max(120.0)))
                        .h(px(menu_height))
                        .overflow_y_scrollbar()
                        .bg(gpui_kit::rgb(0xf8f9fb))
                        .border_1()
                        .border_color(theme::glass_border())
                        .shadow_lg();
                    for (index, option) in field.options.iter().enumerate() {
                        let selected_index = index as u32;
                        let label = option.label.clone();
                        options = options.child(
                            Button::new(format!(
                                "form-choice-option-{}-{}-{index}",
                                id.page_index, id.annotation_index
                            ))
                            .ghost()
                            .w_full()
                            .h(px(30.0))
                            .disabled(workspace.form_edits_locked)
                            .label(label)
                            .on_click(cx.listener(
                                move |workspace, _, _, cx| {
                                    workspace.set_form_edit(
                                        id,
                                        FieldValue::Selected(selected_index),
                                        cx,
                                    );
                                    workspace.active_choice = None;
                                    cx.notify();
                                },
                            )),
                        );
                    }
                    control = control.child(options);
                }
                Some(control.into_any_element())
            }
            FormFieldKind::PushButton | FormFieldKind::Signature | FormFieldKind::Unknown => None,
        };
        if let Some(editor) = editor {
            overlay = overlay.child(editor);
        }
        workspace.focus_pending_form_field(id, window, cx);
    }
    overlay
}

fn field_tab_index(field: FieldId) -> isize {
    let order = u64::from(field.page_index)
        .saturating_mul(1_000_000)
        .saturating_add(u64::from(field.annotation_index))
        .saturating_add(1);
    isize::try_from(order).unwrap_or(isize::MAX)
}
