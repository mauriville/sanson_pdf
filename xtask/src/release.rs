use crate::bundle::mac_dmg_name;
use semver::Version;
use std::{env, error::Error, fs, io, path::Path, process::Command};

const KEEP: usize = 5;
const RELEASE_DIR: &str = "releases/macos";
const PREFIX: &str = "Sanson-PDF-";
const SUFFIX: &str = "-mac-universal.dmg";

pub fn preflight(root: &Path) -> Result<(), Box<dyn Error>> {
    let dmg = root.join(RELEASE_DIR).join(mac_dmg_name());
    if dmg.symlink_metadata().is_ok() && env::var("FORCE").as_deref() != Ok("1") {
        return Err(format!(
            "{} already exists. Bump the workspace version or run make release FORCE=1.",
            dmg.display()
        )
        .into());
    }

    let lfs = Command::new("git")
        .current_dir(root)
        .args(["config", "--get", "filter.lfs.process"])
        .output()?;
    if !lfs.status.success()
        || !Command::new("git")
            .args(["lfs", "version"])
            .output()?
            .status
            .success()
    {
        return Err("Install Git LFS and run git lfs install --local first.".into());
    }
    let attribute = Command::new("git")
        .current_dir(root)
        .args(["check-attr", "filter", "--"])
        .arg(Path::new(RELEASE_DIR).join(mac_dmg_name()))
        .output()?;
    if !attribute.status.success() || !attribute.stdout.ends_with(b": filter: lfs\n") {
        return Err("The release DMG must be tracked by Git LFS in .gitattributes.".into());
    }
    Ok(())
}

pub fn stage(root: &Path) -> Result<(), Box<dyn Error>> {
    let dir = root.join(RELEASE_DIR);
    let dmg = mac_dmg_name();
    let checksum = format!("{dmg}.sha256");
    fs::create_dir_all(&dir)?;

    let staging = tempfile::tempdir_in(&dir)?;
    fs::copy(
        root.join("target/bundle").join(&dmg),
        staging.path().join(&dmg),
    )?;
    let hash = Command::new("shasum")
        .current_dir(staging.path())
        .args(["-a", "256", &dmg])
        .output()?;
    if !hash.status.success() {
        return Err(format!("shasum failed: {}", String::from_utf8_lossy(&hash.stderr)).into());
    }
    fs::write(staging.path().join(&checksum), hash.stdout)?;
    fs::rename(staging.path().join(&dmg), dir.join(&dmg))?;
    fs::rename(staging.path().join(&checksum), dir.join(&checksum))?;
    prune(&dir)?;

    println!("Release files are in {RELEASE_DIR}/");
    println!("git add .gitattributes releases/");
    println!("git commit -m \"Release v{}\"", env!("CARGO_PKG_VERSION"));
    println!("git push");
    Ok(())
}

fn prune(dir: &Path) -> io::Result<()> {
    let mut releases = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(version) = name
            .to_str()
            .and_then(|name| name.strip_prefix(PREFIX))
            .and_then(|name| name.strip_suffix(SUFFIX))
            .and_then(|version| Version::parse(version).ok())
        else {
            continue;
        };
        if entry.file_type()?.is_file() {
            releases.push((version, name));
        }
    }
    releases.sort_unstable_by(|left, right| right.cmp(left));
    for (_, mut name) in releases.into_iter().skip(KEEP) {
        fs::remove_file(dir.join(&name))?;
        name.push(".sha256");
        match fs::remove_file(dir.join(name)) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_five_newest_macos_releases_and_their_checksums() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        for version in [
            "0.9.0",
            "0.10.0",
            "0.10.1",
            "0.11.0-rc.1",
            "0.11.0",
            "1.0.0",
        ] {
            let dmg = dir.path().join(format!("{PREFIX}{version}{SUFFIX}"));
            fs::write(&dmg, [])?;
            fs::write(dmg.with_extension("dmg.sha256"), [])?;
        }
        fs::write(dir.path().join("another.dmg"), [])?;
        prune(dir.path())?;

        let oldest = dir.path().join(format!("{PREFIX}0.9.0{SUFFIX}"));
        assert!(!oldest.exists());
        assert!(!oldest.with_extension("dmg.sha256").exists());
        assert!(dir.path().join("another.dmg").is_file());
        assert_eq!(fs::read_dir(dir.path())?.count(), 11);
        Ok(())
    }
}
