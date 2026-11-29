# Sanson PDF

A native PDF desk for Windows and macOS, built with Rust, GPUI Kit, and PDFium.

## Windows setup

1. Install Rust with the stable MSVC toolchain:

   ```powershell
   winget install --id Rustlang.Rustup -e
   rustup default stable-x86_64-pc-windows-msvc
   rustup component add clippy rustfmt
   ```

2. Install Visual Studio's **Desktop development with C++** workload, including the MSVC
   x64 tools and Windows 11 SDK.
3. Download the PDFium build expected by `pdfium-render`:

   ```powershell
   .\scripts\get-pdfium.ps1
   ```

4. Build and run:

   ```powershell
   cargo run -p sanson-pdf -- .\test-files\sample.pdf
   ```

## macOS setup

Install the full Xcode app (the Metal toolchain is required), Rust stable, and the Apple
Command Line Tools. Then download the matching universal PDFium library and run the app:

```sh
rustup default stable
./scripts/get-pdfium.sh
cargo run -p sanson-pdf -- test-files/sample.pdf
```

For cross-compilation, install the `aarch64-apple-darwin` and `x86_64-apple-darwin` Rust
targets. Package signing and notarization are part of the packaging milestone.

## Development checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

CI runs the checks on Windows and macOS. Please also run the application on both platforms
for each milestone; the agent's development host is Windows.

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

## Glass screenshots

Windows 11 M0 capture:

![Sanson PDF showing the first page and frosted zoom pill](screenshots/windows-m0.png)

The macOS capture will be added after the app is run and verified on macOS.

## PDFium licensing

PDFium is downloaded separately into the ignored `vendor/pdfium/` directory. Sanson PDF does
not redistribute the binary from the source repository. The download scripts pin build 8125,
the PDFium API version targeted by the initial `pdfium-render` dependency.
