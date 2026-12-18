# Sanson PDF releases

## macOS

The [macOS downloads](macos/) are universal disk images for Apple Silicon and Intel Macs running macOS 14 or later.

1. Download the newest `.dmg`, open it, and drag **Sanson PDF** to **Applications**.
2. Open **Sanson PDF** from Applications. If macOS blocks the first launch, dismiss the alert.
3. Go to **System Settings → Privacy & Security**, click **Open Anyway** for Sanson PDF, and confirm. The option appears after the blocked launch because the app is ad-hoc signed and not notarized.

To verify a download, put the `.dmg` and its `.dmg.sha256` file in the same directory, then run `shasum -a 256 -c <filename>.dmg.sha256` from that directory.

## Windows

Run the [x64 Setup executable](https://media.githubusercontent.com/media/mauriville/sanson_pdf/main/releases/windows/Sanson-PDF-0.1.0-win-x64-setup.exe)
to install for your account without administrator rights. Setup adds Sanson PDF to Start and
**Open with**, and offers a desktop shortcut and an option to add `sanson-cli` to your user PATH.
To uninstall, select **Sanson PDF** in **Settings → Apps**. Settings and signatures are kept.
Windows may show a SmartScreen prompt because Setup is unsigned.

To make Sanson PDF the default for `.pdf` files, select the option on Setup’s final screen,
or open **File → Settings → Make Default…** in the installed app. In Windows Settings,
choose **Sanson PDF** for `.pdf`.

For portable use, extract the entire [ZIP](https://media.githubusercontent.com/media/mauriville/sanson_pdf/main/releases/windows/Sanson-PDF-0.1.0-win-x64.zip)
and run `sanson-pdf.exe`. The CLI is in `bin\sanson-cli.exe`.

To verify either download, run `Get-FileHash` on the downloaded file and compare the
SHA-256 with the matching `.sha256` file from the release.

The [Windows bundles](windows/) and DMGs committed here are stored with Git LFS. Download the actual file from GitHub,
or install Git LFS and run `git lfs pull` from your clone.

## Preparing a release

Install Git LFS and run `git lfs install --local` in this repository. Bump the
workspace version in `Cargo.toml`, update `Cargo.lock`, and install the platform
build prerequisites listed in the [main README](../README.md).

- **macOS:** Install Python 3.11 or later for DMG packaging, then run `make release`. To replace an existing version, run `make release FORCE=1`.
- **Windows:** Install Inno Setup 6 and run `cargo run --locked -p xtask -- release`. To replace an existing
  version, set `$env:FORCE = '1'` in PowerShell before rerunning the command and
  clear it afterward with `Remove-Item Env:FORCE`.

The command builds the bundle, writes its checksum, and keeps the five newest
versions for that platform. Older versions still count toward GitHub LFS storage.
Review and commit the resulting changes, then push to publish them.
