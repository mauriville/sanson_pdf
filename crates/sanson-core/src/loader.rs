use std::{
    env,
    path::{Path, PathBuf},
};

use pdfium_render::prelude::{Pdfium, PdfiumLibraryBindings};

/// Bind PDFium from an app bundle, a development vendor folder, or the system.
pub fn bind_pdfium(library: Option<&Path>) -> Result<Box<dyn PdfiumLibraryBindings>, String> {
    if let Some(library) = library {
        return Pdfium::bind_to_library(library)
            .map_err(|error| format!("{}: {error}", library.display()));
    }
    let library_name = Pdfium::pdfium_platform_library_name();
    let mut attempted = Vec::new();

    for directory in candidate_directories() {
        let candidate = directory.join(&library_name);
        if !candidate.is_file() {
            continue;
        }

        match Pdfium::bind_to_library(&candidate) {
            Ok(bindings) => return Ok(bindings),
            Err(error) => attempted.push(format!("{}: {error}", candidate.display())),
        }
    }

    match Pdfium::bind_to_system_library() {
        Ok(bindings) => Ok(bindings),
        Err(error) => {
            let locations = if attempted.is_empty() {
                "no bundled PDFium library was found".to_owned()
            } else {
                attempted.join("; ")
            };
            Err(format!(
                "{locations}; system lookup failed: {error}. Install PDFium with \
                 scripts/get-pdfium.ps1 (Windows) or scripts/get-pdfium.sh (macOS)."
            ))
        }
    }
}

fn candidate_directories() -> Vec<PathBuf> {
    let mut directories = Vec::new();
    let Ok(executable) = env::current_exe() else {
        return directories;
    };
    let Some(executable_dir) = executable.parent() else {
        return directories;
    };

    directories.push(executable_dir.to_path_buf());

    #[cfg(target_os = "macos")]
    directories.push(executable_dir.join("../Frameworks"));

    let vendor_relative = vendor_relative_path();
    let mut ancestor = Some(executable_dir);
    while let Some(directory) = ancestor {
        directories.push(directory.join(&vendor_relative));
        ancestor = directory.parent();
    }

    directories
}

fn vendor_relative_path() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        Path::new("vendor")
            .join("pdfium")
            .join("win-x64")
            .join("bin")
    }

    #[cfg(target_os = "macos")]
    {
        Path::new("vendor").join("pdfium").join("mac-universal")
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        Path::new("vendor")
            .join("pdfium")
            .join("linux-x64")
            .join("lib")
    }
}
