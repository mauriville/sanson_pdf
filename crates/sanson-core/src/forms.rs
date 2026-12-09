use lopdf::{Document as LopdfDocument, Object as LopdfObject};
use pdfium_render::prelude::{
    PdfDocument, PdfFormFieldCommon, PdfFormFieldType, PdfPageAnnotationCommon, Pdfium,
};
use std::io::Cursor;

use crate::{
    PdfError,
    geometry::{PdfRect, UiRect, pdf_to_visible_rect},
};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct FieldId {
    pub page_index: u32,
    pub annotation_index: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FormFieldKind {
    Text,
    Checkbox,
    RadioButton,
    ComboBox,
    ListBox,
    PushButton,
    Signature,
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FormFieldOption {
    pub label: String,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FormField {
    pub id: FieldId,
    pub name: String,
    pub kind: FormFieldKind,
    pub bounds: UiRect,
    pub value: String,
    pub checked: bool,
    pub options: Vec<FormFieldOption>,
    pub read_only: bool,
    pub required: bool,
    pub multiline: bool,
    pub password: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FieldValue {
    Text(String),
    Checked(bool),
    Selected(u32),
}

pub(crate) fn list_form_fields(document: &PdfDocument<'_>) -> Result<Vec<FormField>, PdfError> {
    let mut result = Vec::new();
    for (page_number, page) in document.pages().iter().enumerate() {
        if page.annotations().is_empty() {
            continue;
        }
        let page_index = match u32::try_from(page_number) {
            Ok(index) => index,
            Err(_) => {
                tracing::warn!(
                    page_number,
                    "Skipping form fields on page with unsupported index"
                );
                continue;
            }
        };
        let boundaries = page.boundaries();
        let crop = match boundaries.crop().or_else(|_| boundaries.media()) {
            Ok(crop) => crop.bounds,
            Err(error) => {
                tracing::warn!(page_index, %error, "Skipping form fields on page with invalid bounds");
                continue;
            }
        };
        let crop = PdfRect {
            left: crop.left().value,
            bottom: crop.bottom().value,
            right: crop.right().value,
            top: crop.top().value,
        };
        let rotation = match page.rotation() {
            Ok(rotation) => rotation.as_degrees() as i32,
            Err(error) => {
                tracing::warn!(page_index, %error, "Skipping form fields on page with invalid rotation");
                continue;
            }
        };
        for annotation_index in page.annotations().as_range() {
            let annotation = match page.annotations().get(annotation_index) {
                Ok(annotation) => annotation,
                Err(error) => {
                    tracing::warn!(page_index, annotation_index, %error, "Skipping unreadable form annotation");
                    continue;
                }
            };
            let Some(field) = annotation.as_form_field() else {
                continue;
            };
            let bounds = match annotation.bounds() {
                Ok(bounds) => bounds,
                Err(error) => {
                    tracing::warn!(page_index, annotation_index, %error, "Skipping form field with invalid bounds");
                    continue;
                }
            };
            let bounds = pdf_to_visible_rect(
                PdfRect {
                    left: bounds.left().value,
                    bottom: bounds.bottom().value,
                    right: bounds.right().value,
                    top: bounds.top().value,
                },
                crop,
                rotation,
            );
            let annotation_index_u32 = match u32::try_from(annotation_index) {
                Ok(index) => index,
                Err(_) => {
                    tracing::warn!(
                        page_index,
                        annotation_index,
                        "Skipping form field with unsupported index"
                    );
                    continue;
                }
            };
            let field_type = field.field_type();
            let mut metadata = FormField {
                id: FieldId {
                    page_index,
                    annotation_index: annotation_index_u32,
                },
                name: field.name().unwrap_or_else(|| "Form field".to_owned()),
                kind: FormFieldKind::Unknown,
                bounds,
                value: String::new(),
                checked: false,
                options: Vec::new(),
                read_only: field.is_read_only(),
                required: field.is_required(),
                multiline: false,
                password: false,
            };
            match field_type {
                PdfFormFieldType::Text => {
                    let Some(text) = field.as_text_field() else {
                        tracing::warn!(
                            page_index,
                            annotation_index,
                            "Skipping invalid PDF text field"
                        );
                        continue;
                    };
                    metadata.kind = FormFieldKind::Text;
                    metadata.value = text.value().unwrap_or_default();
                    metadata.multiline = text.is_multiline();
                    metadata.password = text.is_password();
                }
                PdfFormFieldType::Checkbox => {
                    let Some(checkbox) = field.as_checkbox_field() else {
                        tracing::warn!(
                            page_index,
                            annotation_index,
                            "Skipping invalid PDF checkbox field"
                        );
                        continue;
                    };
                    metadata.kind = FormFieldKind::Checkbox;
                    metadata.checked = match checkbox.is_checked() {
                        Ok(checked) => checked,
                        Err(error) => {
                            tracing::warn!(page_index, annotation_index, %error, "Skipping unreadable PDF checkbox field");
                            continue;
                        }
                    };
                }
                PdfFormFieldType::RadioButton => {
                    let Some(radio) = field.as_radio_button_field() else {
                        tracing::warn!(
                            page_index,
                            annotation_index,
                            "Skipping invalid PDF radio field"
                        );
                        continue;
                    };
                    metadata.kind = FormFieldKind::RadioButton;
                    metadata.value = radio.group_value().unwrap_or_default();
                    // pdfium-render falls back to comparing the group value with the
                    // widget's appearance stream. An unset group is the literal "Off"
                    // for every widget, which would mark the whole group as checked.
                    metadata.checked =
                        metadata.value != "Off" && radio.is_checked().unwrap_or(false);
                }
                PdfFormFieldType::ComboBox => {
                    let Some(combo) = field.as_combo_box_field() else {
                        tracing::warn!(
                            page_index,
                            annotation_index,
                            "Skipping invalid PDF combo box"
                        );
                        continue;
                    };
                    metadata.kind = FormFieldKind::ComboBox;
                    metadata.value = combo.value().unwrap_or_default();
                    metadata.options = combo
                        .options()
                        .iter()
                        .map(|option| FormFieldOption {
                            label: option.label().cloned().unwrap_or_default(),
                            selected: option.is_set(),
                        })
                        .collect();
                }
                PdfFormFieldType::ListBox => {
                    let Some(list) = field.as_list_box_field() else {
                        tracing::warn!(
                            page_index,
                            annotation_index,
                            "Skipping invalid PDF list box"
                        );
                        continue;
                    };
                    metadata.kind = FormFieldKind::ListBox;
                    metadata.value = list.value().unwrap_or_default();
                    metadata.options = list
                        .options()
                        .iter()
                        .map(|option| FormFieldOption {
                            label: option.label().cloned().unwrap_or_default(),
                            selected: option.is_set(),
                        })
                        .collect();
                }
                PdfFormFieldType::PushButton => metadata.kind = FormFieldKind::PushButton,
                PdfFormFieldType::Signature => metadata.kind = FormFieldKind::Signature,
                PdfFormFieldType::Unknown => metadata.kind = FormFieldKind::Unknown,
            }
            result.push(metadata);
        }
    }
    Ok(result)
}

pub(crate) fn flatten_form_fields(document: &mut PdfDocument<'_>) -> Result<(), PdfError> {
    let mut pages: Vec<_> = list_form_fields(document)?
        .into_iter()
        .map(|field| field.id.page_index)
        .collect();
    pages.dedup();
    for index in pages {
        document
            .pages_mut()
            .get(index as i32)
            .map_err(|error| PdfError::Pdfium(error.to_string()))?
            .flatten()
            .map_err(|error| PdfError::Pdfium(error.to_string()))?;
    }
    Ok(())
}

pub(crate) fn set_field_value(
    document: &mut PdfDocument<'_>,
    id: FieldId,
    value: FieldValue,
) -> Result<(), PdfError> {
    let page_index = i32::try_from(id.page_index).map_err(|_| PdfError::UnknownFormField)?;
    let page = document
        .pages_mut()
        .get(page_index)
        .map_err(|_| PdfError::UnknownFormField)?;
    let annotation_index =
        usize::try_from(id.annotation_index).map_err(|_| PdfError::UnknownFormField)?;
    let mut annotation = page
        .annotations()
        .get(annotation_index)
        .map_err(|_| PdfError::UnknownFormField)?;
    let field = annotation
        .as_form_field_mut()
        .ok_or(PdfError::UnknownFormField)?;
    if field.is_read_only() {
        return Err(PdfError::ReadOnlyFormField);
    }
    match (field, value) {
        (field, FieldValue::Text(value)) => field
            .as_text_field_mut()
            .ok_or(PdfError::InvalidFormValue)?
            .set_value(&value)
            .map_err(|error| PdfError::Pdfium(error.to_string()))?,
        (field, FieldValue::Checked(checked)) => match field.field_type() {
            PdfFormFieldType::Checkbox => field
                .as_checkbox_field_mut()
                .ok_or(PdfError::InvalidFormValue)?
                .set_checked(checked)
                .map_err(|error| PdfError::Pdfium(error.to_string()))?,
            PdfFormFieldType::RadioButton if checked => field
                .as_radio_button_field_mut()
                .ok_or(PdfError::InvalidFormValue)?
                .set_checked()
                .map_err(|error| PdfError::Pdfium(error.to_string()))?,
            _ => return Err(PdfError::InvalidFormValue),
        },
        (_, FieldValue::Selected(_)) => return Err(PdfError::InvalidFormValue),
    }
    Ok(())
}

pub(crate) fn set_choice_value<'a>(
    pdfium: &'a Pdfium,
    document: &PdfDocument<'a>,
    id: FieldId,
    selected: u32,
) -> Result<PdfDocument<'a>, PdfError> {
    let page_index = i32::try_from(id.page_index).map_err(|_| PdfError::UnknownFormField)?;
    let page = document
        .pages()
        .get(page_index)
        .map_err(|_| PdfError::UnknownFormField)?;
    let annotation_index =
        usize::try_from(id.annotation_index).map_err(|_| PdfError::UnknownFormField)?;
    let annotation = page
        .annotations()
        .get(annotation_index)
        .map_err(|_| PdfError::UnknownFormField)?;
    let field = annotation
        .as_form_field()
        .ok_or(PdfError::UnknownFormField)?;
    if field.is_read_only()
        || !matches!(
            field.field_type(),
            PdfFormFieldType::ComboBox | PdfFormFieldType::ListBox
        )
    {
        return Err(if field.is_read_only() {
            PdfError::ReadOnlyFormField
        } else {
            PdfError::InvalidFormValue
        });
    }
    let bounds = annotation
        .bounds()
        .map_err(|error| PdfError::Pdfium(error.to_string()))?;
    let expected_rect = [
        bounds.left().value,
        bounds.bottom().value,
        bounds.right().value,
        bounds.top().value,
    ];
    let bytes = document
        .save_to_bytes()
        .map_err(|error| PdfError::Pdfium(error.to_string()))?;
    let mut parsed =
        LopdfDocument::load_mem(&bytes).map_err(|error| PdfError::Pdfium(error.to_string()))?;
    let page_number = id
        .page_index
        .checked_add(1)
        .ok_or(PdfError::UnknownFormField)?;
    let page_id = parsed
        .get_pages()
        .get(&page_number)
        .copied()
        .ok_or(PdfError::UnknownFormField)?;
    let widget_id = widget_for_bounds(&parsed, page_id, annotation_index, expected_rect)?;
    let choice_id = find_choice_field(&parsed, widget_id)?;
    let options = parsed
        .get_dictionary(choice_id)
        .and_then(|field| field.get(b"Opt"))
        .and_then(LopdfObject::as_array)
        .map_err(|_| PdfError::InvalidFormValue)?;
    let option_index = usize::try_from(selected).map_err(|_| PdfError::InvalidFormValue)?;
    let option = options
        .get(option_index)
        .ok_or(PdfError::InvalidFormValue)?;
    let export_value = match option {
        LopdfObject::Array(values) => values.first().cloned(),
        value => Some(value.clone()),
    }
    .ok_or(PdfError::InvalidFormValue)?;
    let choice = parsed
        .get_dictionary_mut(choice_id)
        .map_err(|error| PdfError::Pdfium(error.to_string()))?;
    choice.set("V", export_value);
    choice.set("I", vec![LopdfObject::Integer(i64::from(selected))]);
    let acro_form_id = parsed
        .catalog()
        .and_then(|catalog| catalog.get(b"AcroForm"))
        .and_then(LopdfObject::as_reference)
        .ok();
    if let Some(acro_form_id) = acro_form_id {
        parsed
            .get_dictionary_mut(acro_form_id)
            .map_err(|error| PdfError::Pdfium(error.to_string()))?
            .set("NeedAppearances", true);
    } else {
        let acro_form = parsed
            .catalog_mut()
            .and_then(|catalog| catalog.get_mut(b"AcroForm"))
            .and_then(LopdfObject::as_dict_mut)
            .map_err(|error| PdfError::Pdfium(error.to_string()))?;
        acro_form.set("NeedAppearances", true);
    }
    let mut rewritten = Vec::new();
    parsed
        .save_to(&mut Cursor::new(&mut rewritten))
        .map_err(|error| PdfError::Pdfium(error.to_string()))?;
    pdfium
        .load_pdf_from_byte_vec(rewritten, None)
        .map_err(|error| PdfError::Pdfium(error.to_string()))
}

fn find_choice_field(
    document: &LopdfDocument,
    widget_id: (u32, u16),
) -> Result<(u32, u16), PdfError> {
    let mut current_id = widget_id;
    for _ in 0..=document.objects.len() {
        let dictionary = document
            .get_dictionary(current_id)
            .map_err(|error| PdfError::Pdfium(error.to_string()))?;
        if dictionary.has(b"Opt") {
            return Ok(current_id);
        }
        let parent_id = dictionary
            .get(b"Parent")
            .and_then(LopdfObject::as_reference)
            .map_err(|_| PdfError::InvalidFormValue)?;
        current_id = parent_id;
    }
    Err(PdfError::InvalidFormValue)
}

fn widget_for_bounds(
    document: &LopdfDocument,
    page_id: (u32, u16),
    annotation_index: usize,
    expected_rect: [f32; 4],
) -> Result<(u32, u16), PdfError> {
    let annotations = document
        .get_dictionary(page_id)
        .and_then(|page| page.get(b"Annots"))
        .and_then(LopdfObject::as_array)
        .map_err(|error| PdfError::Pdfium(error.to_string()))?;
    if let Some(annotation_id) = annotations
        .get(annotation_index)
        .and_then(|annotation| annotation.as_reference().ok())
        && annotation_rect_matches(document, annotation_id, expected_rect)
    {
        return Ok(annotation_id);
    }
    annotations
        .iter()
        .filter_map(|annotation| annotation.as_reference().ok())
        .find(|annotation_id| annotation_rect_matches(document, *annotation_id, expected_rect))
        .ok_or(PdfError::UnknownFormField)
}

fn annotation_rect_matches(
    document: &LopdfDocument,
    annotation_id: (u32, u16),
    expected_rect: [f32; 4],
) -> bool {
    let Ok(dictionary) = document.get_dictionary(annotation_id) else {
        return false;
    };
    let Ok(rect) = dictionary.get(b"Rect").and_then(LopdfObject::as_array) else {
        return false;
    };
    rect.len() == expected_rect.len()
        && rect.iter().zip(expected_rect).all(|(actual, expected)| {
            actual
                .as_float()
                .is_ok_and(|actual| (actual - expected).abs() <= 0.01)
        })
}

pub(crate) fn field_kind(
    document: &PdfDocument<'_>,
    id: FieldId,
) -> Result<FormFieldKind, PdfError> {
    let page_index = i32::try_from(id.page_index).map_err(|_| PdfError::UnknownFormField)?;
    let page = document
        .pages()
        .get(page_index)
        .map_err(|_| PdfError::UnknownFormField)?;
    let annotation_index =
        usize::try_from(id.annotation_index).map_err(|_| PdfError::UnknownFormField)?;
    let annotation = page
        .annotations()
        .get(annotation_index)
        .map_err(|_| PdfError::UnknownFormField)?;
    let field = annotation
        .as_form_field()
        .ok_or(PdfError::UnknownFormField)?;
    Ok(match field.field_type() {
        PdfFormFieldType::Text => FormFieldKind::Text,
        PdfFormFieldType::Checkbox => FormFieldKind::Checkbox,
        PdfFormFieldType::RadioButton => FormFieldKind::RadioButton,
        PdfFormFieldType::ComboBox => FormFieldKind::ComboBox,
        PdfFormFieldType::ListBox => FormFieldKind::ListBox,
        PdfFormFieldType::PushButton => FormFieldKind::PushButton,
        PdfFormFieldType::Signature => FormFieldKind::Signature,
        PdfFormFieldType::Unknown => FormFieldKind::Unknown,
    })
}

pub(crate) fn set_radio_value<'a>(
    pdfium: &'a Pdfium,
    document: &PdfDocument<'a>,
    id: FieldId,
) -> Result<PdfDocument<'a>, PdfError> {
    let page_index = i32::try_from(id.page_index).map_err(|_| PdfError::UnknownFormField)?;
    let page = document
        .pages()
        .get(page_index)
        .map_err(|_| PdfError::UnknownFormField)?;
    let annotation_index =
        usize::try_from(id.annotation_index).map_err(|_| PdfError::UnknownFormField)?;
    let annotation = page
        .annotations()
        .get(annotation_index)
        .map_err(|_| PdfError::UnknownFormField)?;
    let field = annotation
        .as_form_field()
        .ok_or(PdfError::UnknownFormField)?;
    if field.is_read_only() {
        return Err(PdfError::ReadOnlyFormField);
    }
    if field.field_type() != PdfFormFieldType::RadioButton {
        return Err(PdfError::InvalidFormValue);
    }
    let bounds = annotation
        .bounds()
        .map_err(|error| PdfError::Pdfium(error.to_string()))?;
    let expected_rect = [
        bounds.left().value,
        bounds.bottom().value,
        bounds.right().value,
        bounds.top().value,
    ];
    let bytes = document
        .save_to_bytes()
        .map_err(|error| PdfError::Pdfium(error.to_string()))?;
    let mut parsed =
        LopdfDocument::load_mem(&bytes).map_err(|error| PdfError::Pdfium(error.to_string()))?;
    let page_number = id
        .page_index
        .checked_add(1)
        .ok_or(PdfError::UnknownFormField)?;
    let page_id = parsed
        .get_pages()
        .get(&page_number)
        .copied()
        .ok_or(PdfError::UnknownFormField)?;
    let widget_id = widget_for_bounds(&parsed, page_id, annotation_index, expected_rect)?;
    let (parent_id, on_value, kids) = {
        let widget = parsed
            .get_dictionary(widget_id)
            .map_err(|error| PdfError::Pdfium(error.to_string()))?;
        let parent_id = widget
            .get(b"Parent")
            .and_then(LopdfObject::as_reference)
            .unwrap_or(widget_id);
        let appearance_states = widget
            .get(b"AP")
            .and_then(LopdfObject::as_dict)
            .and_then(|appearance| appearance.get(b"N"))
            .and_then(LopdfObject::as_dict)
            .map_err(|_| PdfError::InvalidFormValue)?;
        let on_value = appearance_states
            .iter()
            .map(|(key, _)| key.clone())
            .find(|key| key.as_slice() != b"Off")
            .ok_or(PdfError::InvalidFormValue)?;
        let kids = parsed
            .get_dictionary(parent_id)
            .ok()
            .and_then(|parent| parent.get(b"Kids").ok())
            .and_then(|kids| kids.as_array().ok())
            .cloned()
            .unwrap_or_default();
        (parent_id, on_value, kids)
    };
    parsed
        .get_dictionary_mut(parent_id)
        .map_err(|error| PdfError::Pdfium(error.to_string()))?
        .set("V", LopdfObject::Name(on_value.clone()));
    if kids.is_empty() {
        parsed
            .get_dictionary_mut(widget_id)
            .map_err(|error| PdfError::Pdfium(error.to_string()))?
            .set("AS", LopdfObject::Name(on_value));
    } else {
        for kid in kids {
            let Ok(kid_id) = kid.as_reference() else {
                continue;
            };
            let is_selected = kid_id == widget_id;
            parsed
                .get_dictionary_mut(kid_id)
                .map_err(|error| PdfError::Pdfium(error.to_string()))?
                .set(
                    "AS",
                    LopdfObject::Name(if is_selected {
                        on_value.clone()
                    } else {
                        b"Off".to_vec()
                    }),
                );
        }
    }
    let acro_form_id = parsed
        .catalog()
        .and_then(|catalog| catalog.get(b"AcroForm"))
        .and_then(LopdfObject::as_reference)
        .ok();
    if let Some(acro_form_id) = acro_form_id {
        parsed
            .get_dictionary_mut(acro_form_id)
            .map_err(|error| PdfError::Pdfium(error.to_string()))?
            .set("NeedAppearances", true);
    } else {
        let acro_form = parsed
            .catalog_mut()
            .and_then(|catalog| catalog.get_mut(b"AcroForm"))
            .and_then(LopdfObject::as_dict_mut)
            .map_err(|error| PdfError::Pdfium(error.to_string()))?;
        acro_form.set("NeedAppearances", true);
    }
    let mut rewritten = Vec::new();
    parsed
        .save_to(&mut Cursor::new(&mut rewritten))
        .map_err(|error| PdfError::Pdfium(error.to_string()))?;
    pdfium
        .load_pdf_from_byte_vec(rewritten, None)
        .map_err(|error| PdfError::Pdfium(error.to_string()))
}
