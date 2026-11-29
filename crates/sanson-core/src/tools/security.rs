use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Write},
    path::Path,
    sync::Arc,
};

use lopdf::{
    Document, EncryptionState, EncryptionVersion, LoadOptions, Permissions,
    encryption::crypt_filters::{Aes256CryptFilter, CryptFilter},
};
use rand::Rng as _;

use crate::PdfError;

/// Permissions to apply when protecting a PDF.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProtectPermissions {
    pub allow_print: bool,
    pub allow_high_quality_print: bool,
    pub allow_modify: bool,
    pub allow_copy: bool,
    pub allow_annotations: bool,
    pub allow_form_filling: bool,
    pub allow_assembly: bool,
}

impl Default for ProtectPermissions {
    fn default() -> Self {
        Self {
            allow_print: true,
            allow_high_quality_print: true,
            allow_modify: true,
            allow_copy: true,
            allow_annotations: true,
            allow_form_filling: true,
            allow_assembly: true,
        }
    }
}

/// Protect options. Passwords are borrowed for the operation and are never stored.
pub struct ProtectOptions<'a> {
    pub user_password: &'a str,
    pub owner_password: Option<&'a str>,
    pub permissions: ProtectPermissions,
}

/// Encrypts a PDF with the PDF 2.0 AES-256 Revision 6 security handler.
pub fn protect_pdf(
    input: impl AsRef<Path>,
    output: impl AsRef<Path>,
    options: ProtectOptions<'_>,
) -> Result<(), PdfError> {
    if options.user_password.is_empty() {
        return Err(PdfError::Tool(
            "a non-empty user password is required".to_owned(),
        ));
    }
    let bytes = fs::read(input.as_ref()).map_err(|error| PdfError::Io(error.to_string()))?;
    let mut document =
        Document::load_mem(&bytes).map_err(|error| PdfError::Tool(error.to_string()))?;
    if document.is_encrypted() {
        return Err(PdfError::Tool(
            "the input PDF is already encrypted; unlock it first".to_owned(),
        ));
    }
    document.version = "2.0".to_owned();
    let mut file_encryption_key = [0u8; 32];
    rand::rng().fill(&mut file_encryption_key);
    let generated_owner_password: String;
    let owner_password = if let Some(owner_password) = options.owner_password {
        if owner_password.is_empty() {
            return Err(PdfError::Tool(
                "owner password must not be empty".to_owned(),
            ));
        }
        owner_password
    } else {
        let mut random = [0u8; 32];
        rand::rng().fill(&mut random);
        generated_owner_password = random.iter().map(|byte| format!("{byte:02x}")).collect();
        &generated_owner_password
    };
    let permissions = permission_bits(options.permissions);
    let mut crypt_filters: BTreeMap<Vec<u8>, Arc<dyn CryptFilter>> = BTreeMap::new();
    crypt_filters.insert(b"StdCF".to_vec(), Arc::new(Aes256CryptFilter));
    let state = EncryptionState::try_from(EncryptionVersion::V5 {
        encrypt_metadata: true,
        crypt_filters,
        file_encryption_key: &file_encryption_key,
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password,
        user_password: options.user_password,
        permissions,
    })
    .map_err(|error| PdfError::Tool(error.to_string()))?;
    document
        .encrypt(&state)
        .map_err(|error| PdfError::Tool(error.to_string()))?;
    save_document(&mut document, output.as_ref())
}

/// Removes PDF encryption after validating the provided password.
pub fn unlock_pdf(
    input: impl AsRef<Path>,
    output: impl AsRef<Path>,
    password: &str,
) -> Result<(), PdfError> {
    let bytes = fs::read(input.as_ref()).map_err(|error| PdfError::Io(error.to_string()))?;
    let mut document =
        Document::load_mem_with_options(&bytes, LoadOptions::with_password(password))
            .map_err(|error| PdfError::Tool(error.to_string()))?;
    if !document.was_encrypted() {
        return Err(PdfError::Tool("the input PDF is not encrypted".to_owned()));
    }
    document.encryption_state = None;
    save_document(&mut document, output.as_ref())
}

fn permission_bits(options: ProtectPermissions) -> Permissions {
    let mut permissions = Permissions::empty();
    if options.allow_print {
        permissions |= Permissions::PRINTABLE;
    }
    if options.allow_high_quality_print {
        permissions |= Permissions::PRINTABLE_IN_HIGH_QUALITY;
    }
    if options.allow_modify {
        permissions |= Permissions::MODIFIABLE;
    }
    if options.allow_copy {
        permissions |= Permissions::COPYABLE;
    }
    if options.allow_annotations {
        permissions |= Permissions::ANNOTABLE;
    }
    if options.allow_form_filling {
        permissions |= Permissions::FILLABLE;
    }
    if options.allow_assembly {
        permissions |= Permissions::ASSEMBLABLE;
    }
    permissions | Permissions::COPYABLE_FOR_ACCESSIBILITY
}

fn save_document(document: &mut Document, path: &Path) -> Result<(), PdfError> {
    let mut bytes = Cursor::new(Vec::new());
    document
        .save_to(&mut bytes)
        .map_err(|error| PdfError::Tool(error.to_string()))?;
    write_atomically(path, bytes.get_ref())
}

fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), PdfError> {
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
