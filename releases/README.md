# Sanson PDF releases

## macOS

The [macOS downloads](macos/) are universal disk images for Apple Silicon and Intel Macs running macOS 14 or later.

1. Download the newest `.dmg`, open it, and drag **Sanson PDF** to **Applications**.
2. Open **Sanson PDF** from Applications. If macOS blocks the first launch, dismiss the alert.
3. Go to **System Settings → Privacy & Security**, click **Open Anyway** for Sanson PDF, and confirm. The option appears after the blocked launch because the app is ad-hoc signed and not notarized.

To verify a download, put the `.dmg` and its `.dmg.sha256` file in the same directory, then run `shasum -a 256 -c <filename>.dmg.sha256` from that directory.

## Windows

The [Windows downloads](windows/) are portable ZIPs for x64 Windows. Extract the
entire ZIP, then launch `sanson-pdf.exe`. The app is unsigned, so Windows may
show a SmartScreen prompt. To add a Start menu shortcut and register the app
with **Open with** for your account, run this from the extracted folder:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\register.ps1
```

To verify the ZIP, compare the hash from `Get-FileHash .\Sanson-PDF-<version>-win-x64.zip`
with the hash in the matching `.zip.sha256` file (letter case does not matter).

The DMGs and ZIPs are stored with Git LFS. Download the actual file from GitHub,
or install Git LFS and run `git lfs pull` from your clone.

## Preparing a release

Install Git LFS and run `git lfs install --local` in this repository. Bump the
workspace version in `Cargo.toml`, update `Cargo.lock`, and install the platform
build prerequisites listed in the [main README](../README.md).

- **macOS:** Install Python 3.11 or later for DMG packaging, then run `make release`. To replace an existing version, run `make release FORCE=1`.
- **Windows:** Run `cargo run --locked -p xtask -- release`. To replace an existing
  version, set `$env:FORCE = '1'` in PowerShell before rerunning the command and
  clear it afterward with `Remove-Item Env:FORCE`.

The command builds the bundle, writes its checksum, and keeps the five newest
versions for that platform. Older versions still count toward GitHub LFS storage.
Review and commit the resulting changes, then push to publish them.
