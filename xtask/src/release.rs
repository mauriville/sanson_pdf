use semver::Version;
use sha2::{Digest, Sha256};
use std::{env, error::Error, fs, io, path::Path, process::Command};

const KEEP: usize = 5;
#[cfg(target_os = "macos")]
const RELEASE_DIR: &str = "releases/macos";
#[cfg(windows)]
const RELEASE_DIR: &str = "releases/windows";
const PREFIX: &str = "Sanson-PDF-";
#[cfg(target_os = "macos")]
const SUFFIX: &str = "-mac-universal.dmg";
#[cfg(windows)]
const SUFFIX: &str = "-win-x64.zip";

pub fn artifact_name() -> String {
    format!("{PREFIX}{}{SUFFIX}", env!("CARGO_PKG_VERSION"))
}

pub fn preflight(root: &Path) -> Result<(), Box<dyn Error>> {
    let artifact = Path::new(RELEASE_DIR).join(artifact_name());
    if root.join(&artifact).symlink_metadata().is_ok() && env::var("FORCE").as_deref() != Ok("1") {
        return Err(format!(
            "{} already exists. Bump the workspace version or set FORCE=1 when rerunning release.",
            artifact.display()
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
        .arg(&artifact)
        .output()?;
    if !attribute.status.success()
        || !String::from_utf8_lossy(&attribute.stdout)
            .trim_end()
            .ends_with(": filter: lfs")
    {
        return Err("The release bundle must be tracked by Git LFS in .gitattributes.".into());
    }
    Ok(())
}

pub fn stage(root: &Path) -> Result<(), Box<dyn Error>> {
    let dir = root.join(RELEASE_DIR);
    let artifact = artifact_name();
    let checksum = format!("{artifact}.sha256");
    fs::create_dir_all(&dir)?;

    let staging = tempfile::tempdir_in(&dir)?;
    let staged_artifact = staging.path().join(&artifact);
    fs::copy(root.join("target/bundle").join(&artifact), &staged_artifact)?;
    let mut hash = Sha256::new();
    io::copy(&mut fs::File::open(&staged_artifact)?, &mut hash)?;
    fs::write(
        staging.path().join(&checksum),
        format!("{:x}  {artifact}\n", hash.finalize()),
    )?;
    fs::rename(staged_artifact, dir.join(&artifact))?;
    fs::rename(staging.path().join(&checksum), dir.join(&checksum))?;
    prune(&dir)?;

    println!("Release files are in {RELEASE_DIR}/");
    println!("git add .gitattributes {RELEASE_DIR}/");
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
    fn keeps_five_newest_platform_releases_and_their_checksums() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        for version in [
            "0.9.0",
            "0.10.0",
            "0.10.1",
            "0.11.0-rc.1",
            "0.11.0",
            "1.0.0",
        ] {
            let artifact = format!("{PREFIX}{version}{SUFFIX}");
            fs::write(dir.path().join(&artifact), [])?;
            fs::write(dir.path().join(format!("{artifact}.sha256")), [])?;
        }
        fs::write(dir.path().join("another.dmg"), [])?;
        prune(dir.path())?;

        let oldest = format!("{PREFIX}0.9.0{SUFFIX}");
        assert!(!dir.path().join(&oldest).exists());
        assert!(!dir.path().join(format!("{oldest}.sha256")).exists());
        assert!(dir.path().join("another.dmg").is_file());
        assert_eq!(fs::read_dir(dir.path())?.count(), 11);
        Ok(())
    }
}
