use super::*;

use gpui_kit::assets::IconName;

pub(super) fn toolbar_button(
    id: impl Into<gpui_kit::ElementId>,
    label: impl Into<gpui_kit::SharedString>,
    icon: IconName,
) -> Button {
    secondary_button(id, label).icon(icon)
}

pub(super) fn secondary_button(
    id: impl Into<gpui_kit::ElementId>,
    label: impl Into<gpui_kit::SharedString>,
) -> Button {
    Button::new(id)
        .ghost()
        .label(label)
        .h(px(theme::CONTROL_HEIGHT))
        .rounded(px(theme::BUTTON_RADIUS))
        .px_3()
        .text_sm()
}

pub(super) fn icon_button(
    id: impl Into<gpui_kit::ElementId>,
    label: impl Into<gpui_kit::SharedString>,
    icon: IconName,
) -> Button {
    let label = label.into();
    Button::new(id)
        .ghost()
        .icon(icon)
        .accessibility_label(label.clone())
        .tooltip(label)
        .h(px(theme::CONTROL_HEIGHT))
        .w(px(theme::CONTROL_HEIGHT))
        .rounded(px(theme::BUTTON_RADIUS))
}

pub(super) fn primary_button(
    id: impl Into<gpui_kit::ElementId>,
    label: impl Into<gpui_kit::SharedString>,
) -> Button {
    Button::new(id)
        .label(label)
        .bg(theme::accent())
        .text_color(theme::accent_text())
        .h(px(theme::CONTROL_HEIGHT))
        .rounded(px(theme::BUTTON_RADIUS))
        .px_3()
        .text_sm()
}
