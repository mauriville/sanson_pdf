# Sanson PDF development and detailed usage

A native PDF desk with a shared Rust/PDFium core, a SwiftUI app on macOS, and a WinUI 3 app
on Windows. Release artifacts package these native apps.

## Native Windows viewer (WinUI 3, x64)

### Install for personal use

After setting up the build prerequisites below and installing Inno Setup 6, run:

```powershell
cargo run --locked -p xtask -- windows-install
```

This builds and runs Setup silently for the current Windows user. Launch **Sanson PDF**
from Start or select it in Explorer's **Open with**. To build Setup without running it, use
`cargo run --locked -p xtask -- windows-installer`. Run that `.exe` interactively to choose
the desktop shortcut or add `sanson-cli` to your user PATH. You can also copy Setup to
another Windows PC; it doesn't need the .NET SDK, Rust, or Inno Setup.

Run a newer Setup to update. To uninstall, select **Sanson PDF** in **Settings → Apps**.
Settings and signatures are kept. Use `cargo run --locked -p xtask -- windows-app` to
build just the unpacked portable folder.

### Build and test

Install the Rust MSVC toolchain, Visual Studio's **Desktop development with C++**
workload (including the Windows SDK), and the latest patched .NET 10 SDK.
Generate the C# UniFFI bindings and start the unpackaged viewer:

```powershell
.\scripts\get-pdfium.ps1
cargo install uniffi-bindgen-cs --locked --git https://github.com/NordSecurity/uniffi-bindgen-cs --tag v0.12.1+v0.32.2
cargo run --locked -p xtask -- windows-core
dotnet run --project windows/SansonPDF -- .\test-files\sample.pdf
dotnet test windows/SansonCore.Tests
```

Omit the PDF argument to launch with an Open dialog. The app supports continuous scrolling,
thumbnails, password-protected PDFs, drag and drop, Recent files, and per-file page and zoom
restoration. Use Ctrl+mouse wheel or a pinch gesture to zoom, and Ctrl+G to jump to a page.
Open `windows/SansonPDF.slnx` in Visual Studio after generating the core, or build it with
`dotnet build windows/SansonPDF.slnx`.

- The menus, file name, and Mac-style action buttons share one title bar: File / Edit / Page /
  View / Form on the left, the file name centered, and Signatures, **Page Actions** (rotate,
  insert, delete), Remove Password for encrypted PDFs, and a Page Appearance toggle on the right.
  Navigation and zoom live in a floating pill at the bottom of the page:
  prev/next, page number, zoom out, zoom percentage with Actual Size / Fit Width / Fit Page,
  and zoom in. The pill switches to Cancel / Place Signature while positioning a signature and
  to Cancel / Apply while previewing watermark, page numbers, or crop.
- Right-click a thumbnail for rotate, delete, extract, insert, or split after that page.
- The panel button at the far left hides or shows the thumbnail sidebar, like **View → Show
  Sidebar** (Ctrl+Shift+L). The choice is remembered. Page Appearance opens with Ctrl+Shift+A.
- The **Page** menu rotates, deletes, extracts and inserts pages. Ctrl- or Shift-click to select
  thumbnails, then drag them to reorder. **Edit** provides undo and redo. Use Ctrl+S to save or
  Ctrl+Shift+S to save as. Encrypted PDFs open read-only.
- Fill forms directly on the page. **Form** offers form highlighting, flattening, and drawing
  or importing reusable visual signatures. Drag a signature preview to position it, resize it
  with the corner handle, and press Enter to place it or Escape to cancel.
- **View → Page Appearance** previews watermark, page numbering, and crop changes. Apply is
  undoable; Export Copy leaves the document unchanged. **File** offers conversion, password,
  repair, and standalone tools; **Page** offers splitting.

## macOS setup

Install Xcode 26 or later, XcodeGen (`brew install xcodegen`), and Rust stable.
Then install PDFium and run the app:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
./scripts/get-pdfium.sh
make run
```

### Shared Swift bridge

`crates/sanson-ffi` exposes the shared Rust PDF engine to Swift through UniFFI.
Generate the local `apple/SansonCore` Swift package binaries and run its smoke test:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
./scripts/get-pdfium.sh
cargo run -p xtask -- apple
swift test --package-path apple/SansonCore
```

The package targets macOS 14 and later. The smoke test uses the repository's
PDFium library and sample PDF.

To build the native SwiftUI app, install XcodeGen (`brew install
xcodegen`) and run:

```sh
make run
make run PDF="/path/to/a PDF.pdf"
```

Launching without a file opens a PDF picker. Use `make test` to run the Rust
and macOS tests, or `make xcode` to open the generated project.

The Mac app supports thumbnails, zoom, page editing, and form filling with undo and redo.
Use the thumbnail sidebar to select, reorder, rotate, delete, or extract pages,
or use the Page menu to insert another PDF. Encrypted documents open read-only.
Click a form field to fill it in, or use the Form menu to flatten the form.
Use **Form → Signatures…** to draw or import a signature and save it to your
local library. Drag the preview or its bottom-right handle, then press Return
to place it or Escape to cancel. Placement is undoable.
Open **View → Page Appearance** (⌥⌘I) to preview and apply crop, page numbers,
or a watermark. Apply is undoable, and Export Copy leaves the open document unchanged.
Use ⌘1, ⌘2, and ⌘3 to switch between the Watermark, Numbers, and Crop tabs.
Find format conversion, passwords, and repair in **File** and splitting in **Page**.
Exports include any unsaved document edits. **Sanson PDF → Settings…** controls zoom defaults,
form highlights, thumbnail size, and the signature library folder.

## App icons

The editable SVG sources and generated platform icons live in `assets/app-icon/`. Regenerate
the Windows `.ico` and macOS `.icns` files with:

```sh
cargo run -p xtask -- icons
```

The Windows icon is embedded in the executable at build time. The macOS bundle includes the
`.icns` asset.

## Release bundles

macOS and Windows downloads and instructions are in [`releases/`](releases/).
On macOS, use `make release` to stage a DMG and checksum there for Git LFS.
On Windows, use `cargo run --locked -p xtask -- release` to stage the x64 installer,
portable ZIP, and their checksums.

For local use on macOS, build the universal Release app and styled DMG. Packaging requires
Python 3.11 or later. The first build installs the pinned DMG tooling into
`target/dmgbuild-venv` from PyPI.

```sh
./scripts/get-pdfium.sh
make dmg
```

The DMG is `target/bundle/Sanson-PDF-<version>-mac-universal.dmg`. It contains the
SwiftUI app for Apple Silicon and Intel, bundled PDFium, and an Applications shortcut.
The app is ad-hoc signed and is not notarized; see the [first-launch steps](releases/README.md#macos)
for downloaded copies. To update the installer artwork, edit `assets/dmg/background.svg`
and regenerate the two PNGs with `cargo run --locked -p xtask -- dmg-background`.

Install Inno Setup 6 for Windows packaging (`winget install --id JRSoftware.InnoSetup --scope user`).
Run `cargo run --locked -p xtask -- windows-release` to build `Sanson-PDF-<version>-win-x64-setup.exe`
and `Sanson-PDF-<version>-win-x64.zip` under `target/bundle/`. Both include the
self-contained Native AOT WinUI app, `bin\sanson-cli.exe`, and PDFium. The
bundled WinUI resources cover English (US) and Spanish (Spain and Mexico).

The workflow uploads the native Mac DMG, Windows per-user installer, and portable ZIP.
Pushing a `v<version>` tag that matches the workspace version publishes all three
artifacts and their SHA-256 checksums to
[GitHub Releases](https://github.com/mauriville/sanson_pdf/releases). The
[website](https://mauriville.github.io/sanson_pdf/) links to the latest stable release.
Neither platform artifact is currently code-signed for public distribution.

## Development checks

```sh
cargo fmt --check -p sanson-core -p sanson-ffi -p sanson-cli -p xtask
cargo clippy --locked --all-targets -p sanson-core -p sanson-ffi -p sanson-cli -p xtask -- -D warnings
cargo test --locked -p sanson-core -p sanson-ffi -p sanson-cli -p xtask
```

CI checks the Rust core and native Windows app on Windows, and the Rust core and native Mac app
on macOS. Run the native app on the platform you are changing when possible.

## Viewer (M1)

The viewer continuously scrolls through virtualized PDF pages. It renders nearby pages at
screen resolution, uses compact thumbnails while full pages load, and evicts page textures
outside the viewport. The left sidebar provides page thumbnails and recently opened files.

- Open with the file picker, a command-line path, or drag a PDF into the window.
- Zoom with the toolbar, Ctrl/⌘ + mouse wheel, trackpad pinch, or Ctrl/⌘ + `+` / `-`.
- Ctrl/⌘ + `0` resets zoom; Ctrl/⌘ + `1` fits width; Ctrl/⌘ + `2` fits the page.
- Password-protected documents prompt for a password. Passwords are not stored.
- `test-files/multipage-220.pdf` is a small synthetic long-document fixture used by the
  core smoke test.

## Page operations (M2)

- Select one page, Ctrl/⌘-click to toggle pages, or Shift-click to select a range.
- Rotate or delete the current selection. Drag a thumbnail (or selected group) onto another
  thumbnail to move pages.
- Extract a one-based page range such as `1-3, 5`; merge another PDF at the start, end, or
  after the current page.
- Save and Save As are available from the toolbar. Ctrl/⌘+S saves; Ctrl/⌘+Shift+S opens
  Save As. Unsaved page edits prompt before opening another PDF or closing the window.

Opened PDFs are backed by in-memory bytes so the app can atomically replace the source file
on Windows. This uses additional memory approximately equal to the PDF file size.

## Visual signatures (M4)

- Import a PNG or JPEG signature image, or choose a saved stamp from the operations toolbar.
- Choose **Remove white…** to turn a near-white background into soft transparency before saving
  the stamp. This is an image edit, not a digital-signature operation.
- Drag across a page to size the stamp without changing its aspect ratio. Press Enter to place
  it, or Esc to cancel; save the PDF to keep the image stamp.
- Imported stamps are stored in the Sanson PDF signatures data folder for reuse.

Signatures are visual image stamps only. They do not certify a PDF or provide cryptographic
identity, tamper detection, or certificate-based signing.

## PDF tools and CLI (M5)

Open **Tools…** in the operations toolbar to split the current document, convert pages to PNG,
combine images into an A4 PDF, protect or unlock a copy, add page numbers or a DRAFT watermark,
crop pages, repair a PDF, or export plain text / Markdown. Tool outputs are saved separately so
the open source file is not silently replaced. The UI currently uses practical defaults:
150 DPI, A4 image-to-PDF pages, a DRAFT watermark, and 24 pt crop margins.

The `sanson-cli` binary exposes the same batch operations plus additional options:

```powershell
cargo run -p sanson-cli -- split input.pdf .\pages
cargo run -p sanson-cli -- images-to-pdf .\scan-*.jpg --output scans.pdf --fit a4
cargo run -p sanson-cli -- page-numbers input.pdf numbered.pdf --position bottom-right
cargo run -p sanson-cli -- watermark input.pdf marked.pdf --text CONFIDENTIAL --opacity 0.2
cargo run -p sanson-cli -- text input.pdf extracted.md --format markdown
```

Protect and unlock prompt for passwords without echoing them. For scripted use, pass
`--password-stdin`; passwords are never accepted as command-line arguments. The CLI also
includes `merge`, `to-images`, `crop`, and `repair` subcommands; run
`cargo run -p sanson-cli -- --help` for the complete option list.

## Screenshots

The [macOS screenshots](screenshots/macos/) use the [studio guide](test-files/demo/harbor-street-studio.pdf) and [interactive form fixture](test-files/form-sample.pdf) in macOS dark mode.

The [Windows screenshot](screenshots/windows/viewer.png) shows the WinUI viewer with a multipage PDF.

## PDFium licensing

PDFium is fetched into the ignored `vendor/pdfium/` directory for development. The packaged
apps include the runtime library. See the [PDFium license](https://pdfium.googlesource.com/pdfium/+/refs/heads/main/LICENSE).
