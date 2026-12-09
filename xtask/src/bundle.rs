use std::error::Error;
use std::io;

#[cfg(target_os = "macos")]
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[cfg(target_os = "macos")]
pub fn mac_dmg_name() -> String {
    format!("Sanson-PDF-{}-mac-universal.dmg", env!("CARGO_PKG_VERSION"))
}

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

#[cfg(target_os = "macos")]
fn workspace_root() -> Result<PathBuf, Box<dyn Error>> {
    Ok(Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or_else(|| io::Error::other("xtask must be inside the workspace"))?
        .to_path_buf())
}

#[cfg(target_os = "macos")]
fn run(root: &Path, command: &mut Command) -> Result<(), Box<dyn Error>> {
    command.current_dir(root);
    let description = format!("{command:?}");
    let status = command.status()?;
    if !status.success() {
        return Err(io::Error::other(format!("{description} failed with status {status}")).into());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn recreate_dir(path: &Path) -> Result<(), Box<dyn Error>> {
    remove_if_exists(path)?;
    fs::create_dir_all(path)?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn remove_if_exists(path: &Path) -> Result<(), Box<dyn Error>> {
    if path.is_dir() {
        fs::remove_dir_all(path)?;
    } else if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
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

    let dmg_name = mac_dmg_name();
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
