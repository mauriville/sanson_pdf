# Sanson PDF for macOS

The [macOS downloads](macos/) are universal disk images for Apple Silicon and Intel Macs running macOS 14 or later.

1. Download the newest `.dmg`, open it, and drag **Sanson PDF** to **Applications**.
2. Open **Sanson PDF** from Applications. The app is ad-hoc signed and is not notarized. If macOS blocks it, go to **System Settings → Privacy & Security → Open Anyway** and confirm.

To verify a download, put the `.dmg` and its `.dmg.sha256` file in the same directory, then run `shasum -a 256 -c <filename>.dmg.sha256` from that directory.

The DMGs are stored with Git LFS. Download the actual file from GitHub, or install Git LFS and run `git lfs pull` from your clone.

## Preparing a release

Install Git LFS (`brew install git-lfs`), then run `git lfs install --local` in this repository. After bumping the workspace version in `Cargo.toml` and updating `Cargo.lock`, run `make release` on a Mac with the normal build prerequisites. It builds the DMG, writes its checksum, and keeps the five newest versions in `releases/macos/`. Older versions still count toward GitHub LFS storage.

Review and commit the resulting changes to publish them. `make release` refuses to replace an existing version unless run with `FORCE=1`.
