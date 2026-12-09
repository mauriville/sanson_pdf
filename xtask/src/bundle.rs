use std::{
    env,
    error::Error,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn mac() -> Result<(), Box<dyn Error>> {
    #[cfg(target_os = "macos")]
    {
        bundle_mac()
    }

    #[cfg(not(target_os = "macos"))]
    {
        Err(io::Error::other("bundle-mac must run on macOS").into())
    }
}

pub fn windows() -> Result<(), Box<dyn Error>> {
    if env::consts::OS != "windows" {
        return Err(io::Error::other("bundle-windows must run on Windows").into());
    }

    let root = workspace_root()?;
    let pdfium = root.join("vendor/pdfium/win-x64/bin/pdfium.dll");
    if !pdfium.is_file() {
        return Err(io::Error::other("PDFium is missing; run scripts/get-pdfium.ps1 first").into());
    }

    run(
        &root,
        Command::new("cargo").args([
            "build",
            "--release",
            "--target",
            "x86_64-pc-windows-msvc",
            "-p",
            "sanson-pdf",
            "-p",
            "sanson-cli",
        ]),
    )?;

    let bundle_dir = root.join("target/bundle");
    let stage_dir = bundle_dir.join("win-x64");
    recreate_dir(&stage_dir)?;
    let release_dir = root.join("target/x86_64-pc-windows-msvc/release");
    for name in ["sanson-pdf.exe", "sanson-cli.exe"] {
        copy_required(&release_dir.join(name), &stage_dir.join(name))?;
    }
    copy_required(&pdfium, &stage_dir.join("pdfium.dll"))?;

    let archive = bundle_dir.join(format!("Sanson-PDF-{VERSION}-win-x64.zip"));
    remove_if_exists(&archive)?;
    let path_pattern = format!("{}\\*", stage_dir.display());
    let script = format!(
        "$ErrorActionPreference = 'Stop'; Compress-Archive -Path {} -DestinationPath {} -Force",
        powershell_quote(&path_pattern),
        powershell_quote(&archive.to_string_lossy()),
    );
    run(
        &root,
        Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(script),
    )?;

    let iscc = find_inno_compiler();
    run(
        &root,
        Command::new(iscc)
            .arg(format!("/DMyAppVersion={VERSION}"))
            .arg(root.join("packaging/windows/sanson-pdf.iss")),
    )?;

    println!("Created {}", archive.display());
    println!(
        "Created {}",
        bundle_dir
            .join(format!("Sanson-PDF-{VERSION}-win-x64-setup.exe"))
            .display()
    );
    Ok(())
}

fn workspace_root() -> Result<PathBuf, Box<dyn Error>> {
    Ok(Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or_else(|| io::Error::other("xtask must be inside the workspace"))?
        .to_path_buf())
}

fn run(root: &Path, command: &mut Command) -> Result<(), Box<dyn Error>> {
    command.current_dir(root);
    let description = format!("{command:?}");
    let status = command.status()?;
    if !status.success() {
        return Err(io::Error::other(format!("{description} failed with status {status}")).into());
    }
    Ok(())
}

fn copy_required(source: &Path, destination: &Path) -> Result<(), Box<dyn Error>> {
    if !source.is_file() {
        return Err(io::Error::other(format!(
            "required bundle file is missing: {}",
            source.display()
        ))
        .into());
    }
    fs::copy(source, destination)?;
    Ok(())
}

fn recreate_dir(path: &Path) -> Result<(), Box<dyn Error>> {
    remove_if_exists(path)?;
    fs::create_dir_all(path)?;
    Ok(())
}

fn remove_if_exists(path: &Path) -> Result<(), Box<dyn Error>> {
    if path.is_dir() {
        fs::remove_dir_all(path)?;
    } else if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn find_inno_compiler() -> PathBuf {
    if let Some(path) = env::var_os("ISCC") {
        return PathBuf::from(path);
    }

    [
        PathBuf::from(r"C:\Program Files (x86)\Inno Setup 6\ISCC.exe"),
        PathBuf::from(r"C:\Program Files\Inno Setup 6\ISCC.exe"),
    ]
    .into_iter()
    .find(|path| path.is_file())
    .unwrap_or_else(|| PathBuf::from("ISCC.exe"))
}

fn powershell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

#[cfg(target_os = "macos")]
fn bundle_mac() -> Result<(), Box<dyn Error>> {
    use std::os::unix::fs::symlink;

    let root = workspace_root()?;
    let app = root.join("target/apple-app/Build/Products/Release/Sanson PDF.app");
    let bundle_dir = root.join("target/bundle");
    fs::create_dir_all(&bundle_dir)?;
    run(
        &root,
        Command::new("codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(&app),
    )?;

    let dmg_name = format!("Sanson-PDF-{VERSION}-mac-universal.dmg");
    let dmg = bundle_dir.join(&dmg_name);
    remove_if_exists(&dmg)?;
    let dmg_stage = bundle_dir.join("mac-dmg-stage");
    recreate_dir(&dmg_stage)?;
    run(
        &root,
        Command::new("ditto")
            .arg(&app)
            .arg(dmg_stage.join("Sanson PDF.app")),
    )?;
    symlink("/Applications", dmg_stage.join("Applications"))?;
    run(
        &root,
        Command::new("hdiutil")
            .args(["create", "-volname", "Sanson PDF", "-srcfolder"])
            .arg(&dmg_stage)
            .args(["-ov", "-format", "UDZO"])
            .arg(&dmg),
    )?;
    remove_if_exists(&dmg_stage)?;

    println!("Created {}", app.display());
    println!("Created {}", dmg.display());
    Ok(())
}
