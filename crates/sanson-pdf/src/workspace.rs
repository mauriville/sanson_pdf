use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs,
    future::Future,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use directories::ProjectDirs;
use gpui_kit::{
    AppContext as _, ClickEvent, Context, DispatchPhase, Div, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement as _, Render, RenderImage, ScrollDelta, ScrollStrategy,
    StatefulInteractiveElement as _, Styled as _, Window, canvas,
    component::{
        TitleBar, VirtualListScrollHandle, WindowExt,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputState, Textarea, TextareaState},
        label::Label,
        notification::Notification,
        theme::{Theme, ThemeMode},
        v_flex, v_virtual_list,
    },
    div, img, px, size,
};
use image::{Frame, ImageBuffer, Rgba};
use sanson_core::{
    Bitmap, DocId, DocMeta, Engine, FieldId, FieldValue, FormField, FormFieldKind, PdfError,
    RenderTicket, geometry::UiRect,
};
use serde::{Deserialize, Serialize};

mod dialogs;
mod form_overlay;
mod sidebar;
mod tools;
mod ui;
mod viewer;

use crate::theme;
use dialogs::{MergePlacement, PendingAction, WorkspaceDialog};

const PAGE_GAP: f32 = 28.0;
const THUMBNAIL_ROW_HEIGHT: f32 = 184.0;
const MAX_HI_RES_PIXELS: f32 = 3_000_000.0;
const MAX_HI_RES_SIDE: f32 = 3_000.0;
const MAX_PAGE_TEXTURES: usize = 8;
const MAX_THUMBNAIL_TEXTURES: usize = 72;
const MAX_RECENT_FILES: usize = 8;
const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 4.0;

struct CachedImage {
    image: Arc<RenderImage>,
    frosted_image: Option<Arc<RenderImage>>,
    scale_bucket: u32,
    last_used: u64,
}

#[derive(Clone)]
enum FormInput {
    Text(gpui_kit::Entity<InputState>),
    Multiline(gpui_kit::Entity<TextareaState>),
}

struct PageRowLayout {
    page: usize,
    row_width: f32,
    width: f32,
    height: f32,
    scale_bucket: u32,
    zoom: f32,
}

struct DragPreview {
    label: String,
}

struct SignaturePlacement {
    bytes: Vec<u8>,
    preview: Arc<RenderImage>,
    page: Option<u32>,
    drag_start: Option<(f32, f32)>,
    rect: UiRect,
    aspect_ratio: f32,
}

#[derive(Serialize, Deserialize, Default)]
struct RecentFiles(Vec<PathBuf>);

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum AppearancePreference {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Default, Deserialize, Serialize)]
struct AppSettings {
    #[serde(default)]
    appearance: AppearancePreference,
    #[serde(default)]
    color_theme: theme::ColorTheme,
    #[serde(default)]
    reduce_transparency: bool,
}

pub struct Workspace {
    engine: Option<Engine>,
    current_doc: Option<DocId>,
    current_path: Option<PathBuf>,
    document: Option<DocMeta>,
    page_images: HashMap<u32, CachedImage>,
    thumbnail_images: HashMap<u32, CachedImage>,
    pending_pages: HashMap<u32, (u32, RenderTicket)>,
    pending_thumbnails: HashMap<u32, RenderTicket>,
    failed_thumbnails: HashSet<u32>,
    failed_pages: HashMap<(u32, u32), String>,
    retired_images: Vec<Arc<RenderImage>>,
    signature_checkerboard: Arc<RenderImage>,
    recent_files: Vec<PathBuf>,
    selected_pages: BTreeSet<u32>,
    form_fields: Vec<FormField>,
    form_inputs: HashMap<FieldId, FormInput>,
    form_edits: HashMap<FieldId, FieldValue>,
    form_edit_versions: HashMap<FieldId, u64>,
    form_subscriptions: HashMap<FieldId, gpui_kit::Subscription>,
    form_focus_handles: HashMap<FieldId, FocusHandle>,
    pending_form_focus: Option<FieldId>,
    form_base_dirty: Option<bool>,
    form_edits_locked: bool,
    active_choice: Option<FieldId>,
    selection_anchor: Option<u32>,
    page_scroll: VirtualListScrollHandle,
    thumbnail_scroll: VirtualListScrollHandle,
    focus_handle: FocusHandle,
    visible_pages: std::ops::Range<usize>,
    visible_thumbnails: std::ops::Range<usize>,
    next_image_use: u64,
    page_origins: HashMap<u32, (f32, f32)>,
    signatures: Vec<PathBuf>,
    signature_placement: Option<SignaturePlacement>,
    zoom: f32,
    password_path: Option<PathBuf>,
    password_input: gpui_kit::Entity<InputState>,
    extract_range_input: gpui_kit::Entity<InputState>,
    tool_password_input: gpui_kit::Entity<InputState>,
    tool_password_action: Option<tools::ToolPasswordAction>,
    active_dialog: Option<WorkspaceDialog>,
    pending_action: Option<PendingAction>,
    appearance_preference: AppearancePreference,
    color_theme: theme::ColorTheme,
    reduce_transparency: bool,
    status: String,
    pdfium_error: Option<String>,
    open_generation: u64,
}

impl Workspace {
    pub fn new(
        window: &mut Window,
        engine: Option<Engine>,
        pdfium_error: Option<String>,
        initial_path: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings = read_app_settings();
        let password_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("PDF password")
                .masked(true)
        });
        let extract_range_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("e.g. 1-3, 5"));
        let tool_password_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("PDF password")
                .masked(true)
        });
        let status = if pdfium_error.is_some() {
            "PDFium is missing. Install it with the script in scripts/.".to_owned()
        } else {
            "Open a PDF to get started.".to_owned()
        };
        let mut workspace = Self {
            engine,
            current_doc: None,
            current_path: None,
            document: None,
            page_images: HashMap::new(),
            thumbnail_images: HashMap::new(),
            pending_pages: HashMap::new(),
            pending_thumbnails: HashMap::new(),
            failed_thumbnails: HashSet::new(),
            failed_pages: HashMap::new(),
            retired_images: Vec::new(),
            signature_checkerboard: make_signature_checkerboard(),
            page_origins: HashMap::new(),
            signatures: read_signature_paths(),
            signature_placement: None,
            recent_files: read_recent_files(),
            selected_pages: BTreeSet::new(),
            form_fields: Vec::new(),
            form_inputs: HashMap::new(),
            form_edits: HashMap::new(),
            form_edit_versions: HashMap::new(),
            form_subscriptions: HashMap::new(),
            form_focus_handles: HashMap::new(),
            pending_form_focus: None,
            form_base_dirty: None,
            form_edits_locked: false,
            active_choice: None,
            selection_anchor: None,
            page_scroll: VirtualListScrollHandle::new(),
            thumbnail_scroll: VirtualListScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            visible_pages: 0..0,
            visible_thumbnails: 0..0,
            next_image_use: 0,
            zoom: 1.0,
            password_path: None,
            password_input,
            extract_range_input,
            tool_password_input,
            tool_password_action: None,
            active_dialog: None,
            pending_action: None,
            appearance_preference: settings.appearance,
            color_theme: settings.color_theme,
            reduce_transparency: settings.reduce_transparency,
            status,
            pdfium_error,
            open_generation: 0,
        };

        workspace.apply_appearance(window, cx);
        cx.observe_window_appearance(window, |workspace, window, cx| {
            if workspace.appearance_preference == AppearancePreference::System {
                workspace.apply_appearance(window, cx);
            }
        })
        .detach();

        if let Some(path) = initial_path {
            workspace.load_path(path, cx);
        }

        workspace
    }

    fn apply_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = match self.appearance_preference {
            AppearancePreference::System => window.appearance().into(),
            AppearancePreference::Light => ThemeMode::Light,
            AppearancePreference::Dark => ThemeMode::Dark,
        };
        theme::set_appearance(mode.is_dark(), self.reduce_transparency, self.color_theme);
        Theme::change(mode, None, cx);
        let palette = theme::Palette::for_theme(self.color_theme, mode.is_dark());
        Theme::update(cx, |kit_theme| {
            kit_theme.accent = palette.selection;
            kit_theme.accent_foreground = palette.primary_text;
            kit_theme.primary = palette.accent;
            kit_theme.primary_hover = palette.accent_hover;
            kit_theme.primary_active = palette.accent_active;
            kit_theme.primary_foreground = palette.accent_text;
            kit_theme.button_primary = palette.accent;
            kit_theme.button_primary_hover = palette.accent_hover;
            kit_theme.button_primary_active = palette.accent_active;
            kit_theme.button_primary_foreground = palette.accent_text;
            kit_theme.ring = palette.accent;
            kit_theme.selection = palette.selection;
            kit_theme.link = palette.accent;
            kit_theme.link_hover = palette.accent_hover;
            kit_theme.link_active = palette.accent_active;
            kit_theme.caret = palette.accent;
            kit_theme.list_active = palette.selection;
            kit_theme.list_active_border = palette.accent;
            kit_theme.sidebar_primary = palette.accent;
            kit_theme.sidebar_primary_foreground = palette.accent_text;
            kit_theme.sidebar_accent = palette.selection;
            kit_theme.sidebar_accent_foreground = palette.primary_text;
            kit_theme.progress_bar = palette.accent;
        });
    }

    fn update_settings(&self) {
        let settings = AppSettings {
            appearance: self.appearance_preference,
            color_theme: self.color_theme,
            reduce_transparency: self.reduce_transparency,
        };
        write_app_settings(&settings);
    }

    fn set_appearance(
        &mut self,
        appearance: AppearancePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.appearance_preference = appearance;
        self.apply_appearance(window, cx);
        self.update_settings();
        cx.notify();
    }

    fn set_reduce_transparency(
        &mut self,
        reduce_transparency: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reduce_transparency = reduce_transparency;
        self.apply_appearance(window, cx);
        self.update_settings();
        cx.notify();
    }

    fn set_color_theme(
        &mut self,
        color_theme: theme::ColorTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.color_theme = color_theme;
        self.apply_appearance(window, cx);
        self.update_settings();
        cx.notify();
    }

    fn load_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self
            .document
            .as_ref()
            .is_some_and(|document| document.dirty)
        {
            self.pending_action = Some(PendingAction::Open(path));
            self.status = "Save changes before opening another PDF?".to_owned();
            cx.notify();
            return;
        }
        self.load_path_now(path, cx);
    }

    fn form_input(
        &mut self,
        field: &FormField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FormInput {
        if let Some(input) = self.form_inputs.get(&field.id) {
            return input.clone();
        }
        let initial_value = field.value.clone();
        let masked = field.password;
        let field_id = field.id;
        let (input, subscription) = if field.multiline && !masked {
            let input = cx.new(|cx| TextareaState::new(window, cx).default_value(initial_value));
            let subscription = cx.observe(&input, move |workspace, input, cx| {
                let value = input.read(cx).value().to_string();
                workspace.set_form_edit(field_id, FieldValue::Text(value), cx);
            });
            (FormInput::Multiline(input), subscription)
        } else {
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(initial_value)
                    .placeholder(field.name.clone())
                    .masked(masked)
            });
            let subscription = cx.observe(&input, move |workspace, input, cx| {
                let value = input.read(cx).unmask_value().to_string();
                workspace.set_form_edit(field_id, FieldValue::Text(value), cx);
            });
            (FormInput::Text(input), subscription)
        };
        self.form_inputs.insert(field.id, input.clone());
        self.form_subscriptions.insert(field.id, subscription);
        let focus_handle = match &input {
            FormInput::Text(input) => input.read(cx).focus_handle(cx),
            FormInput::Multiline(input) => input.read(cx).focus_handle(cx),
        };
        self.form_focus_handles.insert(field.id, focus_handle);
        input
    }

    fn set_form_edit(&mut self, field: FieldId, value: FieldValue, cx: &mut Context<Self>) {
        if self.form_edits_locked {
            return;
        }
        if self.form_edits.get(&field) == Some(&value) {
            return;
        }
        let radio_selection = self
            .form_fields
            .iter()
            .find(|form_field| {
                form_field.id == field && form_field.kind == FormFieldKind::RadioButton
            })
            .filter(|_| value == FieldValue::Checked(true))
            .map(|form_field| {
                let group_ids = self
                    .form_fields
                    .iter()
                    .filter(|candidate| {
                        candidate.kind == FormFieldKind::RadioButton
                            && candidate.name == form_field.name
                    })
                    .map(|candidate| candidate.id)
                    .collect::<Vec<_>>();
                (group_ids, form_field.checked)
            });
        if let Some((group_ids, was_checked)) = radio_selection {
            if self.form_base_dirty.is_none() {
                self.form_base_dirty = self.document.as_ref().map(|document| document.dirty);
            }
            self.form_edits
                .retain(|edited_id, _| !group_ids.contains(edited_id));
            if !was_checked {
                self.form_edits.insert(field, FieldValue::Checked(true));
            }
            if self.form_edits.is_empty()
                && let (Some(document), Some(base_dirty)) =
                    (self.document.as_mut(), self.form_base_dirty)
            {
                document.dirty = base_dirty;
            } else if let Some(document) = self.document.as_mut() {
                document.dirty = true;
            }
            self.schedule_live_form_value(field, value, cx);
            self.status = if self.form_edits.is_empty() {
                "Radio selection restored to its saved value".to_owned()
            } else {
                "Unsaved form changes".to_owned()
            };
            cx.notify();
            return;
        }
        let matches_original = self
            .form_fields
            .iter()
            .find(|form_field| form_field.id == field)
            .is_some_and(|form_field| match (&form_field.kind, &value) {
                (FormFieldKind::Text, FieldValue::Text(value)) => value == &form_field.value,
                (FormFieldKind::Checkbox, FieldValue::Checked(value)) => {
                    *value == form_field.checked
                }
                (FormFieldKind::ComboBox | FormFieldKind::ListBox, FieldValue::Selected(index)) => {
                    form_field.options.iter().position(|option| option.selected)
                        == usize::try_from(*index).ok()
                }
                _ => false,
            });
        if matches_original {
            if self.form_edits.remove(&field).is_some() {
                if self.form_edits.is_empty()
                    && let (Some(document), Some(base_dirty)) =
                        (self.document.as_mut(), self.form_base_dirty)
                {
                    document.dirty = base_dirty;
                }
                self.schedule_live_form_value(field, value, cx);
                self.status = if self.form_edits.is_empty() {
                    if self
                        .document
                        .as_ref()
                        .is_some_and(|document| document.dirty)
                    {
                        "The PDF has other unsaved changes".to_owned()
                    } else {
                        "Form fields restored to their saved values".to_owned()
                    }
                } else {
                    "Unsaved form changes".to_owned()
                };
                cx.notify();
            }
            return;
        }
        if self.form_base_dirty.is_none() {
            self.form_base_dirty = self.document.as_ref().map(|document| document.dirty);
        }
        self.form_edits.insert(field, value.clone());
        if let Some(document) = self.document.as_mut() {
            document.dirty = true;
        }
        self.schedule_live_form_value(field, value, cx);
        self.status = "Unsaved form changes".to_owned();
        cx.notify();
    }

    fn schedule_live_form_value(
        &mut self,
        field: FieldId,
        value: FieldValue,
        cx: &mut Context<Self>,
    ) {
        let Some((engine, doc)) = self.engine.clone().zip(self.current_doc) else {
            return;
        };
        let version = self
            .form_edit_versions
            .entry(field)
            .and_modify(|version| *version = version.wrapping_add(1))
            .or_insert(1);
        let version = *version;
        let debounce_text = matches!(value, FieldValue::Text(_));
        let executor = cx.background_executor().clone();
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            if debounce_text {
                executor.timer(Duration::from_millis(180)).await;
            }
            let should_apply = view
                .update(cx, |workspace, _| {
                    workspace.current_doc == Some(doc)
                        && workspace.form_edit_versions.get(&field) == Some(&version)
                        && !workspace.form_edits_locked
                })
                .unwrap_or(false);
            if !should_apply {
                return;
            }
            let result = engine.set_field_value(doc, field, value).await;
            view.update(cx, |workspace, cx| {
                if workspace.current_doc != Some(doc)
                    || workspace.form_edit_versions.get(&field) != Some(&version)
                {
                    return;
                }
                match result {
                    Ok(mut meta) => {
                        let no_pending_edits = workspace.form_edits.is_empty();
                        meta.dirty = if no_pending_edits {
                            workspace.form_base_dirty.unwrap_or(meta.dirty)
                        } else {
                            true
                        };
                        if no_pending_edits {
                            workspace.form_base_dirty = None;
                        }
                        workspace.document = Some(meta);
                        workspace.clear_page_images(field.page_index);
                    }
                    Err(error) => {
                        tracing::error!(%error, ?field, "could not update form field");
                        workspace.status = format!("Could not update form field: {error}");
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn pending_form_edits(&self) -> Vec<(FieldId, FieldValue)> {
        self.form_edits
            .iter()
            .map(|(field, value)| (*field, value.clone()))
            .collect()
    }

    fn replay_form_edits(&mut self, cx: &mut Context<Self>) {
        self.form_edits_locked = false;
        self.form_edit_versions.clear();
        for (field, value) in self.pending_form_edits() {
            self.schedule_live_form_value(field, value, cx);
        }
    }

    fn clear_form_state(&mut self, fields: Vec<FormField>, cx: &mut Context<Self>) {
        self.form_fields = fields;
        self.form_inputs.clear();
        self.form_edit_versions.clear();
        self.form_subscriptions.clear();
        self.form_focus_handles.clear();
        for field in self.form_fields.iter().filter(|field| {
            matches!(
                field.kind,
                FormFieldKind::Checkbox
                    | FormFieldKind::RadioButton
                    | FormFieldKind::ComboBox
                    | FormFieldKind::ListBox
            )
        }) {
            self.form_focus_handles.insert(field.id, cx.focus_handle());
        }
        self.pending_form_focus = None;
        self.form_edits.clear();
        self.form_base_dirty = None;
        self.form_edits_locked = false;
        self.active_choice = None;
    }

    fn focus_next_form_field(
        &mut self,
        backwards: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focusable_fields = self
            .form_fields
            .iter()
            .filter(|field| {
                !field.read_only
                    && matches!(
                        field.kind,
                        FormFieldKind::Text
                            | FormFieldKind::Checkbox
                            | FormFieldKind::RadioButton
                            | FormFieldKind::ComboBox
                            | FormFieldKind::ListBox
                    )
            })
            .map(|field| field.id)
            .collect::<Vec<_>>();
        if focusable_fields.is_empty() {
            return;
        }
        let current = window.focused(cx).and_then(|focused| {
            self.form_focus_handles
                .iter()
                .find_map(|(field, handle)| (handle == &focused).then_some(*field))
        });
        let target_index = current
            .and_then(|current| focusable_fields.iter().position(|field| *field == current))
            .map_or_else(
                || {
                    if backwards {
                        focusable_fields.len() - 1
                    } else {
                        0
                    }
                },
                |index| {
                    if backwards {
                        (index + focusable_fields.len() - 1) % focusable_fields.len()
                    } else {
                        (index + 1) % focusable_fields.len()
                    }
                },
            );
        self.focus_form_field(focusable_fields[target_index], window, cx);
    }

    fn focus_form_field(&mut self, field: FieldId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self
            .form_fields
            .iter()
            .find(|form_field| form_field.id == field)
            .map(|form_field| form_field.id.page_index as usize)
        else {
            return;
        };
        let page_is_rendered = self.visible_pages.contains(&page);
        if !page_is_rendered {
            self.pending_form_focus = Some(field);
            self.page_scroll
                .scroll_to_item(page, ScrollStrategy::Nearest);
            cx.notify();
            return;
        }
        if let Some(handle) = self.form_focus_handles.get(&field) {
            window.focus(handle, cx);
            self.pending_form_focus = None;
        } else {
            self.pending_form_focus = Some(field);
            self.page_scroll
                .scroll_to_item(page, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    fn focus_pending_form_field(
        &mut self,
        field: FieldId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending_form_focus == Some(field)
            && let Some(handle) = self.form_focus_handles.get(&field)
        {
            window.focus(handle, cx);
            self.pending_form_focus = None;
        }
    }

    fn handle_form_key(
        &mut self,
        key: &str,
        backwards: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match key {
            "escape" if self.active_choice.take().is_some() => {
                cx.notify();
                true
            }
            "tab" => {
                let focused_form_field = window.focused(cx).is_some_and(|focused| {
                    self.form_focus_handles
                        .values()
                        .any(|handle| handle == &focused)
                });
                if !focused_form_field {
                    return false;
                }
                self.active_choice = None;
                self.focus_next_form_field(backwards, window, cx);
                true
            }
            _ => false,
        }
    }

    fn load_path_now(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        self.pending_action = None;
        self.open_generation = self.open_generation.wrapping_add(1);
        self.password_path = None;
        let generation = self.open_generation;
        self.status = format!("Opening {}…", path.display());
        cx.notify();
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            open_pdf_for_view(engine, path, None, generation, view, cx).await;
        })
        .detach();
    }

    fn open_dialog(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.engine.is_none() {
            return;
        }
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open PDF".into()),
        });
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                view.update(cx, |workspace, cx| workspace.load_path(path, cx))
                    .ok();
            }
        })
        .detach();
    }

    fn import_signature(&mut self, remove_white: bool, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(if remove_white {
                "Import signature (remove white background)".into()
            } else {
                "Import signature image".into()
            }),
        });
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(source) = paths.into_iter().next()
            {
                let result = cx
                    .background_spawn(async move {
                        let bytes = fs::read(&source).map_err(|error| error.to_string())?;
                        let bytes = if remove_white {
                            sanson_core::remove_white_background(&bytes, 235)
                                .map_err(|error| error.to_string())?
                        } else {
                            image::load_from_memory(&bytes)
                                .map_err(|error| format!("Unsupported signature image: {error}"))?;
                            bytes
                        };
                        let directory = signature_directory().ok_or_else(|| {
                            "Could not locate the Sanson PDF data folder.".to_owned()
                        })?;
                        fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
                        let stem = source
                            .file_stem()
                            .map(|stem| stem.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "signature".to_owned());
                        let extension = if remove_white {
                            "png".to_owned()
                        } else {
                            source
                                .extension()
                                .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
                                .filter(|extension| {
                                    matches!(extension.as_str(), "png" | "jpg" | "jpeg")
                                })
                                .unwrap_or_else(|| "png".to_owned())
                        };
                        let mut destination = directory.join(format!("{stem}.{extension}"));
                        let mut suffix = 2;
                        while destination.exists() {
                            destination = directory.join(format!("{stem}-{suffix}.{extension}"));
                            suffix += 1;
                        }
                        fs::write(&destination, &bytes).map_err(|error| error.to_string())?;
                        Ok::<_, String>((destination, bytes))
                    })
                    .await;
                let _ = view.update(cx, |workspace, cx| match result {
                    Ok((path, bytes)) => {
                        workspace.signatures.push(path);
                        workspace.begin_signature_placement(bytes, cx);
                    }
                    Err(error) => {
                        workspace.status = format!("Could not import signature: {error}");
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn begin_signature_placement(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        let Ok(image) = image::load_from_memory(&bytes) else {
            self.status = "That signature image could not be decoded.".to_owned();
            cx.notify();
            return;
        };
        let image = image.to_rgba8();
        let aspect_ratio = image.width() as f32 / image.height().max(1) as f32;
        let Some(buffer) =
            ImageBuffer::<Rgba<u8>, _>::from_raw(image.width(), image.height(), image.into_raw())
        else {
            self.status = "That signature image could not be previewed.".to_owned();
            cx.notify();
            return;
        };
        self.signature_placement = Some(SignaturePlacement {
            bytes,
            preview: Arc::new(RenderImage::new(vec![Frame::new(buffer)])),
            page: None,
            drag_start: None,
            rect: UiRect {
                left: 0.0,
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
            },
            aspect_ratio,
        });
        self.status =
            "Drag on a page to size the signature; press Enter to place, Esc to cancel.".to_owned();
        cx.notify();
    }

    fn choose_saved_signature(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        match fs::read(&path) {
            Ok(bytes) => self.begin_signature_placement(bytes, cx),
            Err(error) => {
                self.status = format!("Could not read signature image: {error}");
                cx.notify();
            }
        }
    }

    fn begin_signature_drag(
        &mut self,
        page: u32,
        pointer_x: f32,
        pointer_y: f32,
        cx: &mut Context<Self>,
    ) {
        let Some((origin_x, origin_y)) = self.page_origins.get(&page).copied() else {
            return;
        };
        let Some((page_width, page_height)) = self
            .document
            .as_ref()
            .and_then(|document| document.page_sizes.get(page as usize))
            .map(|size| (size.width_pt, size.height_pt))
        else {
            return;
        };
        let local_x = ((pointer_x - origin_x) / self.zoom).clamp(0.0, page_width);
        let local_y = ((pointer_y - origin_y) / self.zoom).clamp(0.0, page_height);
        let Some(placement) = self.signature_placement.as_mut() else {
            return;
        };
        placement.page = Some(page);
        placement.drag_start = Some((local_x, local_y));
        placement.rect = UiRect {
            left: local_x,
            top: local_y,
            right: local_x,
            bottom: local_y,
        };
        cx.notify();
    }

    fn update_signature_drag(
        &mut self,
        page: u32,
        pointer_x: f32,
        pointer_y: f32,
        cx: &mut Context<Self>,
    ) {
        let Some((origin_x, origin_y)) = self.page_origins.get(&page).copied() else {
            return;
        };
        let Some((page_width, page_height)) = self
            .document
            .as_ref()
            .and_then(|document| document.page_sizes.get(page as usize))
            .map(|size| (size.width_pt, size.height_pt))
        else {
            return;
        };
        let local_x = ((pointer_x - origin_x) / self.zoom).clamp(0.0, page_width);
        let local_y = ((pointer_y - origin_y) / self.zoom).clamp(0.0, page_height);
        let Some(placement) = self
            .signature_placement
            .as_mut()
            .filter(|placement| placement.page == Some(page))
        else {
            return;
        };
        let Some((start_x, start_y)) = placement.drag_start else {
            return;
        };
        let delta_x = (local_x - start_x).abs();
        let delta_y = (local_y - start_y).abs();
        let (width, height) = if delta_x >= delta_y * placement.aspect_ratio {
            (delta_x, delta_x / placement.aspect_ratio)
        } else {
            (delta_y * placement.aspect_ratio, delta_y)
        };
        let scale = 1.0_f32
            .min(page_width / width.max(f32::EPSILON))
            .min(page_height / height.max(f32::EPSILON));
        let width = width * scale;
        let height = height * scale;
        placement.rect = UiRect {
            left: start_x.min(local_x).min(page_width - width),
            top: start_y.min(local_y).min(page_height - height),
            right: start_x.min(local_x).min(page_width - width) + width,
            bottom: start_y.min(local_y).min(page_height - height) + height,
        };
        cx.notify();
    }

    fn end_signature_drag(&mut self, page: u32, cx: &mut Context<Self>) {
        let Some((page_width, page_height)) = self
            .document
            .as_ref()
            .and_then(|document| document.page_sizes.get(page as usize))
            .map(|size| (size.width_pt, size.height_pt))
        else {
            return;
        };
        let Some(placement) = self
            .signature_placement
            .as_mut()
            .filter(|placement| placement.page == Some(page))
        else {
            return;
        };
        if placement.rect.right - placement.rect.left < 2.0
            || placement.rect.bottom - placement.rect.top < 2.0
        {
            let width = 120.0_f32
                .min(page_width * 0.35)
                .min(page_height * 0.35 * placement.aspect_ratio);
            let height = width / placement.aspect_ratio;
            let left = placement.drag_start.map_or(0.0, |point| point.0);
            let top = placement.drag_start.map_or(0.0, |point| point.1);
            let left = left.min(page_width - width);
            let top = top.min(page_height - height);
            placement.rect = UiRect {
                left,
                top,
                right: left + width,
                bottom: top + height,
            };
        }
        placement.drag_start = None;
        cx.notify();
    }

    fn handle_signature_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.signature_placement.is_none() {
            return false;
        }
        if key.eq_ignore_ascii_case("escape") {
            self.signature_placement = None;
            self.status = "Signature placement cancelled.".to_owned();
            cx.notify();
            return true;
        }
        if !key.eq_ignore_ascii_case("enter") {
            return false;
        }
        let Some((engine, doc)) = self.engine.clone().zip(self.current_doc) else {
            return true;
        };
        let Some(placement) = self.signature_placement.take() else {
            return true;
        };
        let Some(page) = placement.page else {
            self.signature_placement = Some(placement);
            self.status = "Drag the signature onto a page before placing it.".to_owned();
            cx.notify();
            return true;
        };
        if placement.rect.right <= placement.rect.left
            || placement.rect.bottom <= placement.rect.top
        {
            self.signature_placement = Some(placement);
            self.status = "Drag to size the signature before placing it.".to_owned();
            cx.notify();
            return true;
        }
        let operation_engine = engine.clone();
        let operation = async move {
            operation_engine
                .place_image(doc, page, placement.bytes, placement.rect)
                .await
        };
        self.start_page_mutation(
            operation,
            "Placing signature stamp…",
            window.window_handle(),
            engine,
            doc,
            cx,
        );
        true
    }

    fn submit_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.password_path.clone() else {
            return;
        };
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let password = self.password_input.read(cx).unmask_value().to_string();
        self.open_generation = self.open_generation.wrapping_add(1);
        let generation = self.open_generation;
        self.status = "Checking password…".to_owned();
        cx.notify();
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            open_pdf_for_view(engine, path, Some(password), generation, view, cx).await;
        })
        .detach();
        self.password_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
    }

    fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        if (zoom - self.zoom).abs() < 0.001 {
            return;
        }
        self.zoom = zoom;
        self.failed_pages.clear();
        if self.document.is_some() {
            self.page_scroll
                .scroll_to_item(self.page_scroll.top_item(), ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    fn zoom_by(&mut self, factor: f32, cx: &mut Context<Self>) {
        self.set_zoom(self.zoom * factor, cx);
    }

    fn fit_zoom(&self, window: &Window, fit_page: bool) -> Option<f32> {
        let document = self.document.as_ref()?;
        let page = document.page_sizes.get(
            self.page_scroll
                .top_item()
                .min(document.page_sizes.len().saturating_sub(1)),
        )?;
        if page.width_pt <= 0.0 || page.height_pt <= 0.0 {
            return None;
        }
        let bounds = window.bounds();
        let available_width =
            (bounds.size.width.as_f32() - theme::SIDEBAR_WIDTH - theme::PAGE_GUTTER * 2.0 - 48.0)
                .max(120.0);
        let width_zoom = available_width / page.width_pt;
        if fit_page {
            let available_height = (bounds.size.height.as_f32() - 170.0).max(160.0);
            Some(width_zoom.min(available_height / page.height_pt))
        } else {
            Some(width_zoom)
        }
    }

    fn request_page_render(&mut self, page: u32, scale_bucket: u32, cx: &mut Context<Self>) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let Some(doc) = self.current_doc else {
            return;
        };
        if self
            .page_images
            .get(&page)
            .is_some_and(|cached| cached.scale_bucket == scale_bucket)
            || self
                .pending_pages
                .get(&page)
                .is_some_and(|(bucket, _)| *bucket == scale_bucket)
            || self.failed_pages.contains_key(&(page, scale_bucket))
        {
            return;
        }

        let ticket = engine.begin_render(doc, page);
        let request_id = ticket.id();
        self.pending_pages
            .insert(page, (scale_bucket, ticket.clone()));
        let view = cx.entity().downgrade();
        let scale = scale_bucket as f32 / 100.0;
        cx.spawn(async move |_, cx| {
            let result = engine.render_page_with_ticket(ticket, scale).await;
            let result = match result {
                Ok(Some(bitmap)) => match cx
                    .background_spawn(async move { make_render_image(bitmap) })
                    .await
                {
                    Ok(image) => Ok(image),
                    Err(error) => Err(error.to_string()),
                },
                Ok(None) => {
                    view.update(cx, |workspace, cx| {
                        workspace.finish_page_request(page, scale_bucket, request_id);
                        cx.notify();
                    })
                    .ok();
                    return;
                }
                Err(error) => Err(error.to_string()),
            };

            view.update(cx, |workspace, cx| {
                let is_current =
                    workspace
                        .pending_pages
                        .get(&page)
                        .is_some_and(|(bucket, ticket)| {
                            *bucket == scale_bucket && ticket.id() == request_id
                        });
                if !is_current {
                    return;
                }
                workspace.pending_pages.remove(&page);
                match result {
                    Ok(image) if workspace.current_doc == Some(doc) => {
                        let frosted_image = workspace
                            .thumbnail_images
                            .get(&page)
                            .map(|cached| cached.image.clone());
                        workspace.next_image_use = workspace.next_image_use.wrapping_add(1);
                        if let Some(previous) = workspace.page_images.insert(
                            page,
                            CachedImage {
                                image,
                                frosted_image,
                                scale_bucket,
                                last_used: workspace.next_image_use,
                            },
                        ) {
                            workspace.retire_cached_image(previous);
                        }
                        workspace.failed_pages.remove(&(page, scale_bucket));
                        workspace.evict_page_images();
                    }
                    Ok(_) => {}
                    Err(error) => {
                        workspace.failed_pages.insert((page, scale_bucket), error);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn finish_page_request(&mut self, page: u32, scale_bucket: u32, request_id: u64) {
        if self
            .pending_pages
            .get(&page)
            .is_some_and(|(bucket, ticket)| *bucket == scale_bucket && ticket.id() == request_id)
        {
            self.pending_pages.remove(&page);
        }
    }

    fn request_thumbnail(&mut self, page: u32, cx: &mut Context<Self>) {
        if self.thumbnail_images.contains_key(&page)
            || self.pending_thumbnails.contains_key(&page)
            || self.failed_thumbnails.contains(&page)
        {
            return;
        }
        let (Some(engine), Some(doc)) = (self.engine.clone(), self.current_doc) else {
            return;
        };
        let ticket = engine.begin_thumbnail(doc, page);
        let request_id = ticket.id();
        self.pending_thumbnails.insert(page, ticket.clone());
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let result = engine.thumbnail_with_ticket(ticket, 176).await;
            let result = match result {
                Ok(Some(bitmap)) => match cx
                    .background_spawn(async move { make_render_image(bitmap) })
                    .await
                {
                    Ok(image) => Ok(Some(image)),
                    Err(error) => Err(error.to_string()),
                },
                Ok(None) => Ok(None),
                Err(error) => Err(error.to_string()),
            };
            view.update(cx, |workspace, cx| {
                let is_current = workspace
                    .pending_thumbnails
                    .get(&page)
                    .is_some_and(|ticket| ticket.id() == request_id);
                if !is_current {
                    return;
                }
                workspace.pending_thumbnails.remove(&page);
                if workspace.current_doc == Some(doc) {
                    match result {
                        Ok(Some(image)) => {
                            workspace.next_image_use = workspace.next_image_use.wrapping_add(1);
                            let frosted_image = image.clone();
                            workspace.thumbnail_images.insert(
                                page,
                                CachedImage {
                                    image,
                                    frosted_image: None,
                                    scale_bucket: 0,
                                    last_used: workspace.next_image_use,
                                },
                            );
                            if let Some(cached) = workspace.page_images.get_mut(&page) {
                                cached.frosted_image = Some(frosted_image);
                            }
                            workspace.evict_thumbnail_images();
                        }
                        Ok(None) => {}
                        Err(error) => {
                            tracing::warn!(page, %error, "could not render PDF thumbnail");
                            workspace.failed_thumbnails.insert(page);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn cancel_offscreen_page_requests(&mut self, visible: &std::ops::Range<usize>) {
        let keep_start = visible.start.saturating_sub(1) as u32;
        let keep_end = visible.end.saturating_add(1) as u32;
        let stale: Vec<_> = self
            .pending_pages
            .iter()
            .filter_map(|(page, (_, ticket))| {
                ((*page < keep_start) || (*page >= keep_end)).then_some((*page, ticket.clone()))
            })
            .collect();
        for (page, ticket) in stale {
            ticket.cancel();
            self.pending_pages.remove(&page);
        }
    }

    fn cancel_offscreen_thumbnail_requests(&mut self) {
        let page_start = self.visible_pages.start.saturating_sub(1);
        let page_end = self.visible_pages.end.saturating_add(1);
        let thumb_start = self.visible_thumbnails.start.saturating_sub(1);
        let thumb_end = self.visible_thumbnails.end.saturating_add(1);
        let stale: Vec<_> = self
            .pending_thumbnails
            .iter()
            .filter_map(|(page, ticket)| {
                let page_index = *page as usize;
                let needed_for_viewer = (page_start..page_end).contains(&page_index);
                let needed_for_sidebar = (thumb_start..thumb_end).contains(&page_index);
                (!needed_for_viewer && !needed_for_sidebar).then_some((*page, ticket.clone()))
            })
            .collect();
        for (page, ticket) in stale {
            ticket.cancel();
            self.pending_thumbnails.remove(&page);
        }
    }

    fn evict_page_images(&mut self) {
        let limit = MAX_PAGE_TEXTURES.max(self.visible_pages.len().saturating_add(2));
        while self.page_images.len() > limit {
            let candidate = self
                .page_images
                .iter()
                .min_by_key(|(_, cached)| cached.last_used)
                .map(|(page, _)| *page);
            let Some(page) = candidate else { break };
            if let Some(cached) = self.page_images.remove(&page) {
                self.retire_cached_image(cached);
            }
        }
    }

    fn retire_cached_image(&mut self, cached: CachedImage) {
        let CachedImage {
            image,
            frosted_image,
            ..
        } = cached;
        self.retire_image_if_unused(image);
        if let Some(frosted_image) = frosted_image {
            self.retire_image_if_unused(frosted_image);
        }
    }

    fn retire_image_if_unused(&mut self, image: Arc<RenderImage>) {
        if self.image_is_cached(&image)
            || self
                .retired_images
                .iter()
                .any(|retired| Arc::ptr_eq(retired, &image))
        {
            return;
        }
        self.retired_images.push(image);
    }

    fn image_is_cached(&self, image: &Arc<RenderImage>) -> bool {
        self.page_images
            .values()
            .chain(self.thumbnail_images.values())
            .any(|cached| {
                Arc::ptr_eq(&cached.image, image)
                    || cached
                        .frosted_image
                        .as_ref()
                        .is_some_and(|frosted| Arc::ptr_eq(frosted, image))
            })
    }

    fn evict_thumbnail_images(&mut self) {
        while self.thumbnail_images.len() > MAX_THUMBNAIL_TEXTURES {
            let candidate = self
                .thumbnail_images
                .iter()
                .min_by_key(|(_, cached)| cached.last_used)
                .map(|(page, _)| *page);
            let Some(page) = candidate else { break };
            if let Some(cached) = self.thumbnail_images.remove(&page) {
                self.retire_cached_image(cached);
            }
        }
    }

    fn clear_document_images(&mut self) {
        for (_, (_, ticket)) in self.pending_pages.drain() {
            ticket.cancel();
        }
        for (_, ticket) in self.pending_thumbnails.drain() {
            ticket.cancel();
        }
        self.failed_thumbnails.clear();
        let mut cached_images: Vec<_> =
            self.page_images.drain().map(|(_, cached)| cached).collect();
        cached_images.extend(self.thumbnail_images.drain().map(|(_, cached)| cached));
        for cached in cached_images {
            self.retire_cached_image(cached);
        }
        self.page_origins.clear();
        self.failed_pages.clear();
    }

    fn clear_page_images(&mut self, page: u32) {
        if let Some((_, ticket)) = self.pending_pages.remove(&page) {
            ticket.cancel();
        }
        if let Some(ticket) = self.pending_thumbnails.remove(&page) {
            ticket.cancel();
        }
        if let Some(cached) = self.page_images.remove(&page) {
            self.retire_cached_image(cached);
        }
        if let Some(cached) = self.thumbnail_images.remove(&page) {
            self.retire_cached_image(cached);
        }
        self.page_origins.remove(&page);
        self.failed_thumbnails.remove(&page);
        self.failed_pages
            .retain(|(failed_page, _), _| *failed_page != page);
    }

    fn page_row(
        &mut self,
        layout: PageRowLayout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let PageRowLayout {
            page,
            row_width,
            width,
            height,
            scale_bucket,
            zoom,
        } = layout;
        self.next_image_use = self.next_image_use.wrapping_add(1);
        let now = self.next_image_use;
        let page_image = self.page_images.get_mut(&(page as u32)).map(|cached| {
            cached.last_used = now;
            cached.image.clone()
        });
        let thumbnail = self.thumbnail_images.get_mut(&(page as u32)).map(|cached| {
            cached.last_used = now;
            cached.image.clone()
        });
        let image = page_image.or(thumbnail);
        let error = self.failed_pages.get(&(page as u32, scale_bucket));
        let row_height = height + PAGE_GAP * 2.0;
        let page_surface = div()
            .id(format!("pdf-page-{page}"))
            .relative()
            .flex()
            .flex_shrink_0()
            .w(px(width.max(1.0)))
            .h(px(height.max(1.0)))
            .items_center()
            .justify_center()
            .bg(gpui_kit::rgb(0xffffff))
            .shadow_lg()
            .child(if let Some(image) = image {
                img(image).size_full().into_any_element()
            } else if let Some(error) = error {
                div()
                    .p_4()
                    .text_sm()
                    .text_color(theme::secondary_text())
                    .child(format!("Could not render page {}: {error}", page + 1))
                    .into_any_element()
            } else {
                div()
                    .text_sm()
                    .text_color(gpui_kit::rgb(0x6e7784))
                    .child("Rendering page…")
                    .into_any_element()
            });
        let page_origin_view = cx.entity().downgrade();
        let page_origin = canvas(
            |bounds, _, _| (bounds.origin.x.as_f32(), bounds.origin.y.as_f32()),
            move |_, origin, _, app| {
                let _ = page_origin_view.update(app, |workspace, _| {
                    workspace.page_origins.insert(page as u32, origin);
                });
            },
        )
        .absolute()
        .size_full();
        let mut page_surface = page_surface
            .child(page_origin)
            .child(form_overlay::render_page(
                self,
                page as u32,
                zoom,
                window,
                cx,
            ));
        if let Some((preview, rect)) = self
            .signature_placement
            .as_ref()
            .filter(|placement| placement.page == Some(page as u32))
            .map(|placement| (placement.preview.clone(), placement.rect))
        {
            page_surface = page_surface.child(
                div()
                    .absolute()
                    .left(px(rect.left * zoom))
                    .top(px(rect.top * zoom))
                    .w(px((rect.right - rect.left).max(1.0) * zoom))
                    .h(px((rect.bottom - rect.top).max(1.0) * zoom))
                    .border_1()
                    .border_color(gpui_kit::rgb(0x3478f6))
                    .child(
                        div()
                            .relative()
                            .size_full()
                            .child(
                                img(self.signature_checkerboard.clone())
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .size_full(),
                            )
                            .child(img(preview).absolute().top_0().left_0().size_full()),
                    ),
            );
        }
        page_surface = page_surface
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |workspace, event: &MouseDownEvent, _, cx| {
                    workspace.begin_signature_drag(
                        page as u32,
                        event.position.x.as_f32(),
                        event.position.y.as_f32(),
                        cx,
                    );
                }),
            )
            .on_mouse_move(
                cx.listener(move |workspace, event: &MouseMoveEvent, _, cx| {
                    workspace.update_signature_drag(
                        page as u32,
                        event.position.x.as_f32(),
                        event.position.y.as_f32(),
                        cx,
                    );
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |workspace, _, _, cx| {
                    workspace.end_signature_drag(page as u32, cx);
                }),
            );
        div()
            .w(px(row_width))
            .h(px(row_height))
            .flex()
            .items_center()
            .justify_center()
            .child(page_surface)
    }

    fn viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        viewer::render(self, window, cx)
    }

    fn sidebar(&mut self, cx: &mut Context<Self>) -> Div {
        sidebar::render(self, cx)
    }

    fn open_shortcut(
        &mut self,
        key: &str,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match key {
            "o" => self.open_dialog(window, cx),
            "s" if shift => self.save_as(window, false, cx),
            "s" => self.save_current(window, cx),
            "+" | "=" => self.zoom_by(1.1, cx),
            "-" => self.zoom_by(1.0 / 1.1, cx),
            "0" => self.set_zoom(1.0, cx),
            "1" => {
                if let Some(zoom) = self.fit_zoom(window, false) {
                    self.set_zoom(zoom, cx);
                }
            }
            "2" => {
                if let Some(zoom) = self.fit_zoom(window, true) {
                    self.set_zoom(zoom, cx);
                }
            }
            _ => {}
        }
    }

    fn add_recent_file(&mut self, path: PathBuf) {
        self.recent_files.retain(|recent| recent != &path);
        self.recent_files.insert(0, path);
        self.recent_files.truncate(MAX_RECENT_FILES);
        write_recent_files(&self.recent_files);
    }

    fn select_page(&mut self, page: u32, event: &ClickEvent, cx: &mut Context<Self>) {
        let (extend, toggle) = match event {
            ClickEvent::Mouse(event) => (
                event.down.modifiers.shift,
                event.down.modifiers.control || event.down.modifiers.platform,
            ),
            _ => (false, false),
        };

        if extend {
            let anchor = self.selection_anchor.unwrap_or(page);
            if !toggle {
                self.selected_pages.clear();
            }
            for selected in anchor.min(page)..=anchor.max(page) {
                self.selected_pages.insert(selected);
            }
        } else if toggle {
            if !self.selected_pages.remove(&page) {
                self.selected_pages.insert(page);
            }
            self.selection_anchor = Some(page);
        } else {
            self.selected_pages.clear();
            self.selected_pages.insert(page);
            self.selection_anchor = Some(page);
            self.page_scroll
                .scroll_to_item(page as usize, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    fn selected_page_indices(&self) -> Vec<u32> {
        self.selected_pages.iter().copied().collect()
    }

    fn reorder_drop(
        &mut self,
        dragged: &[u32],
        target: u32,
        window_handle: gpui_kit::AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        let Some((engine, doc, document)) = self
            .engine
            .clone()
            .zip(self.current_doc)
            .zip(self.document.as_ref())
            .map(|((engine, doc), document)| (engine, doc, document.clone()))
        else {
            return;
        };
        let Some(order) = page_order_after_drop(document.page_count, dragged, target) else {
            return;
        };
        let edits = self.pending_form_edits();
        let edit_engine = engine.clone();
        let operation_engine = engine.clone();
        self.start_page_mutation(
            async move {
                apply_form_edits(&edit_engine, doc, edits).await?;
                operation_engine.reorder_pages(doc, order).await
            },
            "Reordering pages…",
            window_handle,
            engine,
            doc,
            cx,
        );
    }

    fn delete_selected_pages(
        &mut self,
        window_handle: gpui_kit::AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        let Some((engine, doc)) = self.engine.clone().zip(self.current_doc) else {
            return;
        };
        let pages = self.selected_page_indices();
        if pages.is_empty() {
            self.status = "Select one or more pages first.".to_owned();
            cx.notify();
            return;
        }
        let edits = self.pending_form_edits();
        let edit_engine = engine.clone();
        let operation_engine = engine.clone();
        self.start_page_mutation(
            async move {
                apply_form_edits(&edit_engine, doc, edits).await?;
                operation_engine.delete_pages(doc, pages).await
            },
            "Deleting pages…",
            window_handle,
            engine,
            doc,
            cx,
        );
    }

    fn rotate_selected_pages(
        &mut self,
        degrees: i32,
        window_handle: gpui_kit::AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        let Some((engine, doc)) = self.engine.clone().zip(self.current_doc) else {
            return;
        };
        let pages = self.selected_page_indices();
        if pages.is_empty() {
            self.status = "Select one or more pages first.".to_owned();
            cx.notify();
            return;
        }
        let edits = self.pending_form_edits();
        let edit_engine = engine.clone();
        let operation_engine = engine.clone();
        self.start_page_mutation(
            async move {
                apply_form_edits(&edit_engine, doc, edits).await?;
                operation_engine.rotate_pages(doc, pages, degrees).await
            },
            "Rotating pages…",
            window_handle,
            engine,
            doc,
            cx,
        );
    }

    fn start_page_mutation<F>(
        &mut self,
        operation: F,
        in_progress: &'static str,
        window_handle: gpui_kit::AnyWindowHandle,
        refresh_engine: Engine,
        doc: DocId,
        cx: &mut Context<Self>,
    ) where
        F: Future<Output = Result<DocMeta, PdfError>> + 'static,
    {
        self.form_edits_locked = true;
        self.form_edit_versions.clear();
        self.clear_document_images();
        self.status = in_progress.to_owned();
        cx.notify();
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let result = operation.await;
            let refreshed_fields = if result.is_ok() {
                match refresh_engine.form_fields(doc).await {
                    Ok(fields) => Some(fields),
                    Err(error) => {
                        tracing::warn!(%error, "could not refresh PDF form fields");
                        Some(Vec::new())
                    }
                }
            } else {
                None
            };
            let notification = view.update(cx, |workspace, cx| match result {
                Ok(meta) if workspace.current_doc == Some(meta.id) => {
                    workspace.document = Some(meta.clone());
                    if let Some(fields) = refreshed_fields {
                        workspace.clear_form_state(fields, cx);
                    }
                    workspace.clear_document_images();
                    workspace.selected_pages.clear();
                    workspace.selection_anchor = None;
                    if meta.page_count > 0 {
                        let page = workspace
                            .page_scroll
                            .top_item()
                            .min(meta.page_count.saturating_sub(1) as usize);
                        workspace
                            .page_scroll
                            .scroll_to_item(page, ScrollStrategy::Nearest);
                    }
                    workspace.status = format!("Updated PDF — {} pages", meta.page_count);
                    cx.notify();
                    None
                }
                Ok(_) => None,
                Err(error) => {
                    workspace.replay_form_edits(cx);
                    tracing::error!(%error, "PDF page operation failed");
                    let message = format!("Page operation failed: {error}");
                    workspace.status = message.clone();
                    cx.notify();
                    Some(message)
                }
            });
            if let Ok(Some(message)) = notification {
                cx.update_window(window_handle, |_, window, cx| {
                    window.push_notification(Notification::error(message), cx);
                })
                .ok();
            }
        })
        .detach();
    }

    fn open_extract_dialog(&mut self, cx: &mut Context<Self>) {
        if self.document.is_some() {
            self.active_dialog = Some(WorkspaceDialog::Extract);
            cx.notify();
        }
    }

    fn extract_range(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((engine, doc, document)) = self
            .engine
            .clone()
            .zip(self.current_doc)
            .zip(self.document.as_ref())
            .map(|((engine, doc), document)| (engine, doc, document.clone()))
        else {
            return;
        };
        let range = self.extract_range_input.read(cx).unmask_value().to_string();
        let pages = match sanson_core::parse_page_range(&range, document.page_count) {
            Ok(pages) => pages,
            Err(error) => {
                window.push_notification(Notification::error(error.to_string()), cx);
                return;
            }
        };
        let directory = self
            .current_path
            .as_ref()
            .and_then(|path| path.parent())
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let save_path = cx.prompt_for_new_path(&directory, Some("extracted.pdf"));
        let edits = self.pending_form_edits();
        self.active_dialog = None;
        self.status = "Choose where to save the extracted pages…".to_owned();
        cx.notify();
        let window_handle = window.window_handle();
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let result = match save_path.await {
                Ok(Ok(Some(path))) => {
                    async {
                        apply_form_edits(&engine, doc, edits).await?;
                        engine.extract_pages(doc, pages, path.clone()).await?;
                        Ok(path)
                    }
                    .await
                }
                Ok(Ok(None)) | Err(_) => return,
                Ok(Err(error)) => Err(PdfError::Io(error.to_string())),
            };
            let notification = view.update(cx, |workspace, cx| match result {
                Ok(path) if workspace.current_doc == Some(doc) => {
                    workspace.status = format!("Extracted pages to {}", path.display());
                    cx.notify();
                    None
                }
                Ok(_) => None,
                Err(error) => {
                    tracing::error!(%error, "could not extract PDF pages");
                    let message = format!("Could not extract pages: {error}");
                    workspace.status = message.clone();
                    cx.notify();
                    Some(message)
                }
            });
            if let Ok(Some(message)) = notification {
                cx.update_window(window_handle, |_, window, cx| {
                    window.push_notification(Notification::error(message), cx);
                })
                .ok();
            }
        })
        .detach();
    }

    fn open_merge_dialog(&mut self, cx: &mut Context<Self>) {
        if self.document.is_some() {
            self.active_dialog = Some(WorkspaceDialog::Merge);
            cx.notify();
        }
    }

    fn merge_with_picker(
        &mut self,
        placement: MergePlacement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((engine, doc, document)) = self
            .engine
            .clone()
            .zip(self.current_doc)
            .zip(self.document.as_ref())
            .map(|((engine, doc), document)| (engine, doc, document.clone()))
        else {
            return;
        };
        let insert_at = match placement {
            MergePlacement::Start => 0,
            MergePlacement::End => document.page_count,
            MergePlacement::AfterCurrent => {
                self.page_scroll
                    .top_item()
                    .saturating_add(1)
                    .min(document.page_count as usize) as u32
            }
        };
        let edits = self.pending_form_edits();
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose a PDF to merge".into()),
        });
        self.active_dialog = None;
        self.status = "Choose a PDF to merge…".to_owned();
        cx.notify();
        let window_handle = window.window_handle();
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            view.update(cx, |workspace, cx| {
                let edit_engine = engine.clone();
                let operation_engine = engine.clone();
                let refresh_engine = engine.clone();
                workspace.start_page_mutation(
                    async move {
                        apply_form_edits(&edit_engine, doc, edits).await?;
                        operation_engine.merge_from(doc, path, insert_at).await
                    },
                    "Merging PDF…",
                    window_handle,
                    refresh_engine,
                    doc,
                    cx,
                );
            })
            .ok();
        })
        .detach();
    }

    fn save_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.current_path.clone() else {
            self.save_as(window, false, cx);
            return;
        };
        self.save_to_path(path, false, window.window_handle(), cx);
    }

    fn save_pending(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.current_path.clone() {
            self.save_to_path(path, true, window.window_handle(), cx);
        } else {
            self.save_as(window, true, cx);
        }
    }

    fn save_as(&mut self, window: &mut Window, continue_pending: bool, cx: &mut Context<Self>) {
        let directory = self
            .current_path
            .as_ref()
            .and_then(|path| path.parent())
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let suggested = self
            .current_path
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "document.pdf".to_owned());
        let save_path = cx.prompt_for_new_path(&directory, Some(&suggested));
        let view = cx.entity().downgrade();
        let window_handle = window.window_handle();
        cx.spawn(async move |_, cx| {
            if let Ok(Ok(Some(path))) = save_path.await {
                view.update(cx, |workspace, cx| {
                    workspace.save_to_path(path, continue_pending, window_handle, cx)
                })
                .ok();
            }
        })
        .detach();
    }

    fn save_to_path(
        &mut self,
        path: PathBuf,
        continue_pending: bool,
        window_handle: gpui_kit::AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        let Some((engine, doc)) = self.engine.clone().zip(self.current_doc) else {
            return;
        };
        let edits = self.pending_form_edits();
        let had_form_edits = !edits.is_empty();
        self.form_edits_locked = true;
        self.form_edit_versions.clear();
        self.status = "Saving PDF…".to_owned();
        cx.notify();
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            if let Err(error) = apply_form_edits(&engine, doc, edits).await {
                let update = view.update(cx, |workspace, cx| {
                    workspace.replay_form_edits(cx);
                    let message = format!("Could not save PDF: {error}");
                    workspace.status = message.clone();
                    cx.notify();
                    Some(message)
                });
                if let Ok(Some(message)) = update {
                    cx.update_window(window_handle, |_, window, cx| {
                        window.push_notification(Notification::error(message), cx);
                    })
                    .ok();
                }
                return;
            }
            let result = engine.save(doc, path.clone()).await;
            let refreshed_fields = if result.is_ok() {
                match engine.form_fields(doc).await {
                    Ok(fields) => Some(fields),
                    Err(error) => {
                        tracing::warn!(%error, "could not refresh saved form fields");
                        Some(Vec::new())
                    }
                }
            } else {
                None
            };
            let update = view.update(cx, |workspace, cx| match result {
                Ok(()) if workspace.current_doc == Some(doc) => {
                    workspace.current_path = Some(path.clone());
                    if had_form_edits {
                        workspace.clear_document_images();
                    }
                    if let Some(fields) = refreshed_fields {
                        workspace.clear_form_state(fields, cx);
                    }
                    if let Some(document) = workspace.document.as_mut() {
                        document.dirty = false;
                    }
                    workspace.add_recent_file(path.clone());
                    workspace.status = format!("Saved {}", path.display());
                    let continuation = if continue_pending {
                        workspace.pending_action.take()
                    } else {
                        None
                    };
                    cx.notify();
                    (Some(continuation), None)
                }
                Ok(()) => (None, None),
                Err(error) => {
                    workspace.replay_form_edits(cx);
                    tracing::error!(%error, "could not save PDF");
                    let message = format!("Could not save PDF: {error}");
                    workspace.status = message.clone();
                    cx.notify();
                    (None, Some(message))
                }
            });
            let Ok((continuation, notification)) = update else {
                return;
            };
            if let Some(message) = notification {
                cx.update_window(window_handle, |_, window, cx| {
                    window.push_notification(Notification::error(message), cx);
                })
                .ok();
            }
            if let Some(Some(action)) = continuation {
                match action {
                    PendingAction::Open(path) => {
                        view.update(cx, |workspace, cx| workspace.load_path_now(path, cx))
                            .ok();
                    }
                    PendingAction::Close => {
                        cx.update_window(window_handle, |_, window, _| window.remove_window())
                            .ok();
                    }
                }
            }
        })
        .detach();
    }

    fn continue_without_saving(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let action = self.pending_action.take();
        match action {
            Some(PendingAction::Open(path)) => self.load_path_now(path, cx),
            Some(PendingAction::Close) => window.remove_window(),
            None => {}
        }
    }

    fn cancel_pending_action(&mut self, cx: &mut Context<Self>) {
        self.pending_action = None;
        cx.notify();
    }
}

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .p_2()
            .rounded(px(8.0))
            .border_1()
            .border_color(theme::glass_border())
            .bg(theme::sidebar_tint())
            .text_sm()
            .text_color(theme::primary_text())
            .child(self.label.clone())
    }
}

fn page_order_after_drop(page_count: u32, dragged: &[u32], target: u32) -> Option<Vec<u32>> {
    if target >= page_count || dragged.is_empty() {
        return None;
    }
    let moved = dragged.iter().copied().collect::<BTreeSet<_>>();
    if moved.len() != dragged.len()
        || moved.iter().any(|page| *page >= page_count)
        || moved.contains(&target)
    {
        return None;
    }

    let mut order = (0..page_count)
        .filter(|page| !moved.contains(page))
        .collect::<Vec<_>>();
    let destination = order.iter().position(|page| *page == target)?;
    order.splice(destination..destination, moved);
    let original = (0..page_count).collect::<Vec<_>>();
    (order != original).then_some(order)
}

async fn apply_form_edits(
    engine: &Engine,
    doc: DocId,
    edits: Vec<(FieldId, FieldValue)>,
) -> Result<(), PdfError> {
    for (field, value) in edits {
        engine.set_field_value(doc, field, value).await?;
    }
    Ok(())
}

async fn open_pdf_for_view(
    engine: Engine,
    path: PathBuf,
    password: Option<String>,
    generation: u64,
    view: gpui_kit::WeakEntity<Workspace>,
    cx: &mut gpui_kit::AsyncApp,
) {
    let meta = match engine.open(path.clone(), password.clone()).await {
        Ok(meta) => meta,
        Err(PdfError::PasswordRequired) => {
            view.update(cx, |workspace, cx| {
                if workspace.open_generation == generation {
                    workspace.password_path = Some(path);
                    workspace.status = if password.is_some() {
                        "Incorrect password. Try again.".to_owned()
                    } else {
                        "This PDF is password protected.".to_owned()
                    };
                    cx.notify();
                }
            })
            .ok();
            return;
        }
        Err(error) => {
            let message = format!("Could not open {}: {error}", path.display());
            view.update(cx, |workspace, cx| {
                if workspace.open_generation == generation {
                    workspace.password_path = None;
                    workspace.status = message.clone();
                    cx.notify();
                }
            })
            .ok();
            return;
        }
    };

    if meta.page_count == 0 {
        let _ = engine.close(meta.id).await;
        view.update(cx, |workspace, cx| {
            if workspace.open_generation == generation {
                workspace.password_path = None;
                workspace.status = "This PDF has no pages.".to_owned();
                cx.notify();
            }
        })
        .ok();
        return;
    }

    let form_fields = match engine.form_fields(meta.id).await {
        Ok(fields) => fields,
        Err(error) => {
            tracing::warn!(%error, "could not inspect PDF form fields");
            Vec::new()
        }
    };
    let update_result = view.update(cx, |workspace, cx| {
        if workspace.open_generation != generation {
            return None;
        }
        let previous_doc = workspace.current_doc.replace(meta.id);
        workspace.clear_document_images();
        workspace.document = Some(meta.clone());
        workspace.clear_form_state(form_fields, cx);
        workspace.current_path = Some(path.clone());
        workspace.password_path = None;
        workspace.selected_pages.clear();
        workspace.selection_anchor = None;
        workspace.visible_pages = 0..1;
        workspace.visible_thumbnails = 0..0;
        workspace.zoom = 1.0;
        workspace.status = format!(
            "{} — {} page{}",
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Untitled PDF".to_owned()),
            meta.page_count,
            if meta.page_count == 1 { "" } else { "s" }
        );
        workspace.add_recent_file(path);
        cx.notify();
        Some(previous_doc)
    });

    match update_result {
        Ok(Some(previous_doc)) => {
            if let Some(previous_doc) = previous_doc {
                let _ = engine.close(previous_doc).await;
            }
        }
        Ok(None) | Err(_) => {
            let _ = engine.close(meta.id).await;
        }
    }
}

fn bounded_render_scale(width_pt: f32, height_pt: f32, zoom: f32, scale_factor: f32) -> f32 {
    let width = width_pt.max(1.0);
    let height = height_pt.max(1.0);
    let side_limit = MAX_HI_RES_SIDE / width.max(height);
    let area_limit = (MAX_HI_RES_PIXELS / (width * height)).sqrt();
    (zoom * scale_factor)
        .min(side_limit)
        .min(area_limit)
        .max(0.01)
}

fn make_render_image(bitmap: Bitmap) -> Result<Arc<RenderImage>, String> {
    let image = ImageBuffer::<Rgba<u8>, _>::from_raw(bitmap.width, bitmap.height, bitmap.pixels)
        .ok_or_else(|| "PDFium returned an invalid page bitmap.".to_owned())?;
    Ok(Arc::new(RenderImage::new(vec![Frame::new(image)])))
}

fn make_signature_checkerboard() -> Arc<RenderImage> {
    let image = ImageBuffer::from_fn(128, 128, |x, y| {
        if (x / 16 + y / 16) % 2 == 0 {
            Rgba([236, 239, 243, 255])
        } else {
            Rgba([177, 186, 197, 255])
        }
    });
    Arc::new(RenderImage::new(vec![Frame::new(image)]))
}

fn fitted_thumbnail_size(width: f32, height: f32) -> (f32, f32) {
    if width <= 0.0 || height <= 0.0 {
        return (104.0, 136.0);
    }
    let scale = (112.0 / width).min(138.0 / height);
    (width * scale, height * scale)
}

fn recent_file_path() -> Option<PathBuf> {
    ProjectDirs::from("com", "Sanson", "SansonPDF")
        .map(|dirs| dirs.data_local_dir().join("recent.json"))
}

fn app_settings_path() -> Option<PathBuf> {
    ProjectDirs::from("com", "Sanson", "SansonPDF")
        .map(|dirs| dirs.data_local_dir().join("settings.json"))
}

fn read_app_settings() -> AppSettings {
    let Some(path) = app_settings_path() else {
        return AppSettings::default();
    };
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write_app_settings(settings: &AppSettings) {
    let Some(path) = app_settings_path() else {
        return;
    };
    let Some(directory) = path.parent() else {
        return;
    };
    if fs::create_dir_all(directory).is_err() {
        return;
    }
    let Ok(bytes) = serde_json::to_vec_pretty(settings) else {
        return;
    };
    let _ = fs::write(path, bytes);
}

fn signature_directory() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|path| path.join("SansonPDF").join("signatures"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|path| {
            PathBuf::from(path)
                .join("Library")
                .join("Application Support")
                .join("SansonPDF")
                .join("signatures")
        })
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        ProjectDirs::from("com", "Sanson", "SansonPDF")
            .map(|dirs| dirs.data_local_dir().join("signatures"))
    }
}

fn read_signature_paths() -> Vec<PathBuf> {
    let Some(directory) = signature_directory() else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut signatures: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
                .is_some_and(|extension| matches!(extension.as_str(), "png" | "jpg" | "jpeg"))
        })
        .collect();
    signatures.sort();
    signatures
}

fn read_recent_files() -> Vec<PathBuf> {
    let Some(path) = recent_file_path() else {
        return Vec::new();
    };
    let Ok(bytes) = fs::read(path) else {
        return Vec::new();
    };
    serde_json::from_slice::<RecentFiles>(&bytes)
        .map(|recent| {
            recent
                .0
                .into_iter()
                .filter(|path| path.exists())
                .take(MAX_RECENT_FILES)
                .collect()
        })
        .unwrap_or_default()
}

fn write_recent_files(paths: &[PathBuf]) {
    let Some(file_path) = recent_file_path() else {
        return;
    };
    let Some(directory) = file_path.parent() else {
        return;
    };
    if fs::create_dir_all(directory).is_err() {
        return;
    }
    let Ok(bytes) = serde_json::to_vec(&RecentFiles(paths.to_vec())) else {
        return;
    };
    let _ = fs::write(file_path, bytes);
}

impl Workspace {
    fn frosted_pages(&self) -> Vec<crate::glass::BackdropPage> {
        let Some(document) = self.document.as_ref() else {
            return Vec::new();
        };
        self.page_images
            .iter()
            .filter_map(|(page, cached)| {
                let image = cached.frosted_image.as_ref()?;
                let (x, y) = *self.page_origins.get(page)?;
                let page_size = document.page_sizes.get(*page as usize)?;
                Some(crate::glass::BackdropPage {
                    origin: (x, y),
                    size: (
                        page_size.width_pt * self.zoom,
                        page_size.height_pt * self.zoom,
                    ),
                    image: image.clone(),
                })
            })
            .collect()
    }

    fn frosted_panel(&self, content: impl IntoElement, radius: f32) -> Div {
        crate::glass::frosted_panel(content, radius, self.frosted_pages())
    }

    #[inline(never)]
    fn render_primary_toolbar(&mut self, cx: &mut Context<Self>) -> Div {
        let page_indicator = self.document.as_ref().map(|document| {
            let page = self
                .page_scroll
                .top_item()
                .saturating_add(1)
                .min(document.page_count as usize);
            format!("{page} / {}", document.page_count)
        });

        let mut toolbar = h_flex().items_center().gap_1().p_1().child(
            ui::toolbar_button(
                "open-pdf",
                "Open PDF",
                gpui_kit::assets::IconName::FolderOpen,
            )
            .on_click(cx.listener(|workspace, _, window, cx| workspace.open_dialog(window, cx))),
        );
        if self.document.is_some() {
            toolbar =
                toolbar
                    .child(
                        ui::toolbar_button("save-pdf", "Save", gpui_kit::assets::IconName::Save)
                            .on_click(cx.listener(|workspace, _, window, cx| {
                                workspace.save_current(window, cx)
                            })),
                    )
                    .child(
                        ui::toolbar_button(
                            "save-pdf-as",
                            "Save As",
                            gpui_kit::assets::IconName::FilePlus,
                        )
                        .on_click(cx.listener(
                            |workspace, _, window, cx| workspace.save_as(window, false, cx),
                        )),
                    );
        }
        if let Some(indicator) = page_indicator {
            toolbar = toolbar.child(
                div()
                    .ml_2()
                    .px_3()
                    .py_2()
                    .rounded(px(theme::BUTTON_RADIUS))
                    .bg(theme::selection())
                    .text_sm()
                    .text_color(theme::secondary_text())
                    .child(indicator),
            );
        }
        self.frosted_panel(toolbar, theme::PANEL_RADIUS)
    }

    #[inline(never)]
    fn render_operations_toolbar(&mut self, cx: &mut Context<Self>) -> Div {
        let mut operations_toolbar = h_flex().items_center().gap_1().p_1();
        if self.document.is_some() {
            operations_toolbar = operations_toolbar
                .child(
                    div()
                        .mr_1()
                        .text_xs()
                        .text_color(theme::secondary_text())
                        .child(format!("{} selected", self.selected_pages.len())),
                )
                .child(
                    ui::icon_button(
                        "delete-pages",
                        "Delete pages",
                        gpui_kit::assets::IconName::Trash,
                    )
                    .on_click(cx.listener(|workspace, _, window, cx| {
                        workspace.delete_selected_pages(window.window_handle(), cx)
                    })),
                )
                .child(
                    ui::icon_button(
                        "rotate-left",
                        "Rotate left",
                        gpui_kit::assets::IconName::RotateCcw,
                    )
                    .on_click(cx.listener(|workspace, _, window, cx| {
                        workspace.rotate_selected_pages(-90, window.window_handle(), cx)
                    })),
                )
                .child(
                    ui::icon_button(
                        "rotate-right",
                        "Rotate right",
                        gpui_kit::assets::IconName::RotateCw,
                    )
                    .on_click(cx.listener(|workspace, _, window, cx| {
                        workspace.rotate_selected_pages(90, window.window_handle(), cx)
                    })),
                )
                .child(
                    ui::toolbar_button(
                        "extract-pages",
                        "Extract",
                        gpui_kit::assets::IconName::Scissors,
                    )
                    .on_click(cx.listener(|workspace, _, _, cx| workspace.open_extract_dialog(cx))),
                )
                .child(
                    ui::toolbar_button("merge-pdf", "Merge", gpui_kit::assets::IconName::Combine)
                        .on_click(
                            cx.listener(|workspace, _, _, cx| workspace.open_merge_dialog(cx)),
                        ),
                )
                .child(
                    ui::toolbar_button(
                        "sign-document",
                        "Sign",
                        gpui_kit::assets::IconName::Signature,
                    )
                    .on_click(cx.listener(|workspace, _, _, cx| {
                        workspace.active_dialog = Some(WorkspaceDialog::Signatures);
                        cx.notify();
                    })),
                )
                .child(
                    ui::toolbar_button("pdf-tools", "Tools", gpui_kit::assets::IconName::Wrench)
                        .on_click(
                            cx.listener(|workspace, _, _, cx| workspace.open_tools_dialog(cx)),
                        ),
                );
            if !self.form_fields.is_empty() {
                operations_toolbar = operations_toolbar.child(
                    ui::toolbar_button(
                        "flatten-forms",
                        "Flatten",
                        gpui_kit::assets::IconName::Layers,
                    )
                    .on_click(cx.listener(|workspace, _, window, cx| {
                        let Some((engine, doc)) =
                            workspace.engine.clone().zip(workspace.current_doc)
                        else {
                            return;
                        };
                        let edits = workspace.pending_form_edits();
                        let edit_engine = engine.clone();
                        let operation_engine = engine.clone();
                        workspace.start_page_mutation(
                            async move {
                                apply_form_edits(&edit_engine, doc, edits).await?;
                                operation_engine.flatten_forms(doc).await
                            },
                            "Flattening form fields…",
                            window.window_handle(),
                            engine,
                            doc,
                            cx,
                        );
                    })),
                );
            }
        }
        self.frosted_panel(operations_toolbar, theme::PANEL_RADIUS)
    }

    #[inline(never)]
    fn render_zoom_toolbar(&mut self, cx: &mut Context<Self>) -> Div {
        let zoom = h_flex()
            .items_center()
            .gap_1()
            .p_1()
            .child(
                ui::icon_button("zoom-out", "Zoom out", gpui_kit::assets::IconName::ZoomOut)
                    .on_click(cx.listener(|workspace, _, _, cx| workspace.zoom_by(1.0 / 1.1, cx))),
            )
            .child(
                Button::new("zoom-reset")
                    .ghost()
                    .label(format!("{:.0}%", self.zoom * 100.0))
                    .w(px(56.0))
                    .h(px(theme::CONTROL_HEIGHT))
                    .rounded(px(theme::BUTTON_RADIUS))
                    .on_click(cx.listener(|workspace, _, _, cx| workspace.set_zoom(1.0, cx))),
            )
            .child(
                ui::icon_button("zoom-in", "Zoom in", gpui_kit::assets::IconName::ZoomIn)
                    .on_click(cx.listener(|workspace, _, _, cx| workspace.zoom_by(1.1, cx))),
            )
            .child(
                ui::toolbar_button(
                    "fit-width",
                    "Width",
                    gpui_kit::assets::IconName::StretchHorizontal,
                )
                .on_click(cx.listener(|workspace, _, window, cx| {
                    if let Some(zoom) = workspace.fit_zoom(window, false) {
                        workspace.set_zoom(zoom, cx);
                    }
                })),
            )
            .child(
                ui::toolbar_button("fit-page", "Page", gpui_kit::assets::IconName::Maximize2)
                    .on_click(cx.listener(|workspace, _, window, cx| {
                        if let Some(zoom) = workspace.fit_zoom(window, true) {
                            workspace.set_zoom(zoom, cx);
                        }
                    })),
            );
        self.frosted_panel(zoom, theme::PILL_RADIUS)
    }

    #[inline(never)]
    fn render_status_panel(&self) -> Div {
        self.frosted_panel(
            div()
                .px_3()
                .py_2()
                .text_xs()
                .text_color(theme::secondary_text())
                .child(self.status.clone()),
            theme::PANEL_RADIUS,
        )
    }

    #[inline(never)]
    fn render_document_body(
        &mut self,
        window: &mut Window,
        toolbar: Div,
        operations_toolbar: Div,
        zoom_toolbar: Div,
        status_panel: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let sidebar = self.sidebar(cx);
        let viewer = self.viewer(window, cx);
        let mut viewer_shell = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(viewer)
            .child(
                div()
                    .absolute()
                    .top(px(12.0))
                    .left_0()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(toolbar),
            )
            .child(
                div()
                    .absolute()
                    .left(px(14.0))
                    .bottom(px(40.0))
                    .child(status_panel),
            )
            .child(
                div()
                    .absolute()
                    .right(px(14.0))
                    .bottom(px(40.0))
                    .child(zoom_toolbar),
            );
        if self.document.is_some() {
            viewer_shell = viewer_shell.child(
                div()
                    .absolute()
                    .left_0()
                    .w_full()
                    .bottom(px(40.0))
                    .flex()
                    .justify_center()
                    .child(operations_toolbar),
            );
        }
        h_flex()
            .w_full()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .items_stretch()
            .child(sidebar)
            .child(viewer_shell)
    }

    #[inline(never)]
    fn render_root_shell(&mut self, body: Div, cx: &mut Context<Self>) -> Div {
        let dirty = self
            .document
            .as_ref()
            .is_some_and(|document| document.dirty);
        let title = if dirty {
            "Sanson PDF •"
        } else {
            "Sanson PDF"
        };
        let event_listener = self.render_zoom_capture(cx);
        v_flex()
            .size_full()
            .bg(theme::chrome_tint())
            .child(event_listener)
            .child(
                TitleBar::new().bg(theme::chrome_tint()).child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .child(Label::new(title).text_color(theme::primary_text()))
                        .child(
                            div().ml_auto().child(
                                ui::toolbar_button(
                                    "open-settings",
                                    "Settings",
                                    gpui_kit::assets::IconName::Settings2,
                                )
                                .on_click(cx.listener(
                                    |workspace, _, _, cx| {
                                        workspace.active_dialog = Some(WorkspaceDialog::Settings);
                                        cx.notify();
                                    },
                                )),
                            ),
                        ),
                ),
            )
            .child(body)
    }

    #[inline(never)]
    fn render_zoom_capture(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let zoom_view = cx.entity().downgrade();
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let zoom_view = zoom_view.clone();
                window.on_mouse_event::<gpui_kit::ScrollEvent>(move |event, phase, _, app| {
                    if phase == DispatchPhase::Capture
                        && (event.modifiers.control || event.modifiers.platform)
                    {
                        let delta = match event.delta {
                            ScrollDelta::Pixels(delta) => delta.y.as_f32(),
                            ScrollDelta::Lines(delta) => delta.y * 40.0,
                        };
                        zoom_view
                            .update(app, |workspace, cx| {
                                workspace.zoom_by((-delta / 600.0).exp(), cx);
                            })
                            .ok();
                        app.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .w(px(0.0))
        .h(px(0.0))
        .into_any_element()
    }

    #[inline(never)]
    fn attach_root_interactions(&mut self, mut root: Div, cx: &mut Context<Self>) -> Div {
        let drop_view = cx.entity().downgrade();
        root = root.on_drop::<gpui_kit::ExternalPaths>(move |paths, _, app| {
            if let Some(path) = paths.paths().first().cloned() {
                drop_view
                    .update(app, |workspace, cx| workspace.load_path(path, cx))
                    .ok();
            }
        });
        for overlay in dialogs::render(self, cx) {
            root = root.child(overlay);
        }

        let form_key_view = cx.entity().downgrade();
        root = root.capture_key_down(move |event, window, app| {
            let key = event.keystroke.key.clone();
            let backwards = event.keystroke.modifiers.shift;
            if form_key_view
                .update(app, |workspace, cx| {
                    workspace.handle_form_key(&key, backwards, window, cx)
                })
                .unwrap_or(false)
            {
                window.prevent_default();
                app.stop_propagation();
            }
        });
        let key_view = cx.entity().downgrade();
        root.on_key_down(move |event, window, app| {
            let modifiers = event.keystroke.modifiers;
            let key = event.keystroke.key.clone();
            if key_view
                .update(app, |workspace, cx| {
                    workspace.handle_signature_key(&key, window, cx)
                })
                .unwrap_or(false)
            {
                window.prevent_default();
                app.stop_propagation();
                return;
            }
            if modifiers.control || modifiers.platform {
                let shift = modifiers.shift;
                key_view
                    .update(app, |workspace, cx| {
                        workspace.open_shortcut(&key, shift, window, cx)
                    })
                    .ok();
            }
        })
        .on_pinch(
            cx.listener(|workspace, event: &gpui_kit::PinchEvent, _, cx| {
                workspace.zoom_by(event.delta.exp(), cx);
            }),
        )
    }
}

impl Render for Workspace {
    #[inline(never)]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.retired_images.drain(..) {
            let _ = window.drop_image(image);
        }

        let close_view = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_, app| {
            close_view
                .update(app, |workspace, cx| {
                    if workspace
                        .document
                        .as_ref()
                        .is_some_and(|document| document.dirty)
                    {
                        workspace.pending_action = Some(PendingAction::Close);
                        cx.notify();
                        false
                    } else {
                        true
                    }
                })
                .unwrap_or(true)
        });

        let toolbar = self.render_primary_toolbar(cx);
        let operations_toolbar = self.render_operations_toolbar(cx);
        let zoom_toolbar = self.render_zoom_toolbar(cx);
        let status_panel = self.render_status_panel();
        let body = self.render_document_body(
            window,
            toolbar,
            operations_toolbar,
            zoom_toolbar,
            status_panel,
            cx,
        );
        let root = self.render_root_shell(body, cx);
        self.attach_root_interactions(root, cx)
            .id("sanson-workspace")
            .track_focus(&self.focus_handle)
    }
}
#[cfg(test)]
mod tests {
    use super::{AppSettings, AppearancePreference, page_order_after_drop, theme};

    #[test]
    fn drops_a_group_before_the_target_in_original_order() {
        assert_eq!(
            page_order_after_drop(5, &[1, 3], 4),
            Some(vec![0, 2, 1, 3, 4])
        );
    }

    #[test]
    fn ignores_noop_and_invalid_drag_targets() {
        assert_eq!(page_order_after_drop(4, &[1], 2), None);
        assert_eq!(page_order_after_drop(4, &[2], 2), None);
        assert_eq!(page_order_after_drop(4, &[1, 1], 3), None);
        assert_eq!(page_order_after_drop(4, &[4], 1), None);
        assert_eq!(page_order_after_drop(4, &[0], 9), None);
    }

    #[test]
    fn legacy_settings_default_to_the_green_color_theme() {
        let settings: AppSettings =
            serde_json::from_str(r#"{"appearance":"dark","reduce_transparency":true}"#).unwrap();

        assert_eq!(settings.color_theme, theme::ColorTheme::Green);
        assert_eq!(settings.appearance, AppearancePreference::Dark);
        assert!(settings.reduce_transparency);
    }
}
