use std::error::Error;
use std::io;

#[cfg(target_os = "macos")]
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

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
fn bundle_mac() -> Result<(), Box<dyn Error>> {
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

    let venv = root.join("target/dmgbuild-venv");
    let python = venv.join("bin/python");
    if !python.is_file() {
        run(
            &root,
            Command::new("python3").args(["-m", "venv"]).arg(&venv),
        )?;
    }
    run(
        &root,
        Command::new(&python)
            .args([
                "-m",
                "pip",
                "--disable-pip-version-check",
                "install",
                "--only-binary=:all:",
                "-r",
            ])
            .arg("packaging/macos/requirements.txt"),
    )?;

    let dmg_name = crate::release::artifact_name();
    let dmg = bundle_dir.join(&dmg_name);
    let staging = tempfile::tempdir_in(&bundle_dir)?;
    let staged_dmg = staging.path().join(dmg_name);
    run(
        &root,
        Command::new(&python)
            .args([
                "-m",
                "dmgbuild",
                "-s",
                "packaging/macos/dmg-settings.py",
                "-D",
            ])
            .arg(format!("app={}", app.display()))
            .arg("Sanson PDF")
            .arg(&staged_dmg),
    )?;
    run(
        &root,
        Command::new("hdiutil").arg("verify").arg(&staged_dmg),
    )?;
    fs::rename(staged_dmg, &dmg)?;

    println!("Created {}", app.display());
    println!("Created {}", dmg.display());
    Ok(())
}
