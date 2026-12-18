# Sanson PDF

Read, edit, and sign PDFs locally on **macOS** and **Windows**. Sanson PDF is a free, open-source desktop app built around a shared Rust and PDFium engine.

**[Download](https://mauriville.github.io/sanson_pdf/#/download)** · **[Website](https://mauriville.github.io/sanson_pdf/)** · **[Release folder](releases/)** · **[Developer guide](DEVELOPMENT.md)**

![Sanson PDF in macOS dark mode, showing a studio guide with page thumbnails and a draft watermark](screenshots/macos/viewer.png)

[See form filling on macOS](screenshots/macos/form.png) · [See Sanson PDF on Windows](screenshots/windows/viewer.png)

## What you can do

- **Read and organize:** browse page thumbnails, zoom, reorder, rotate, extract, merge, and split pages.
- **Fill and sign:** edit interactive fields, flatten forms, and save reusable visual signatures.
- **Prepare and export:** preview crops, watermarks, and page numbers; convert images into PDFs; or export pages and text.
- **Protect and repair:** open password-protected PDFs, protect or unlock copies, and run repair tools. Encrypted documents open read-only.

Visual signatures are image stamps. They do not certify a PDF or provide cryptographic identity verification.

## Install

| Platform | Download | Install |
| --- | --- | --- |
| macOS 14+ (Apple Silicon and Intel) | [Universal DMG](https://media.githubusercontent.com/media/mauriville/sanson_pdf/main/releases/macos/Sanson-PDF-0.1.0-mac-universal.dmg) | Open the DMG, drag **Sanson PDF** to **Applications**, then launch it from there. If macOS blocks the first launch, dismiss the alert and choose **System Settings → Privacy & Security → Open Anyway**. |
| Windows x64 | [Installer](https://media.githubusercontent.com/media/mauriville/sanson_pdf/main/releases/windows/Sanson-PDF-0.1.0-win-x64-setup.exe) · [Portable ZIP](https://media.githubusercontent.com/media/mauriville/sanson_pdf/main/releases/windows/Sanson-PDF-0.1.0-win-x64.zip) | Run Setup to install for your account without admin rights. Windows may show a SmartScreen prompt because the installer is unsigned. |

See the [release folder](releases/) for installation and checksum verification. The binaries checked into that folder use Git LFS; the download links above do not require it.

On macOS, choose **Sanson PDF → Settings → Make Default…** to open PDFs in Sanson PDF by default. You can also select a PDF in Finder and choose **Get Info → Open with → Sanson PDF → Change All…**.

## Build from source

### macOS

Install Xcode 26 or later, XcodeGen (`brew install xcodegen`), and stable Rust.

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
./scripts/get-pdfium.sh
make run PDF=test-files/sample.pdf
```

Run `make test` for the Rust and macOS tests, or `make xcode` to open the generated project.

### Windows

Install stable Rust with the MSVC toolchain, Visual Studio's **Desktop development with C++**
workload (including the Windows SDK), and the latest patched .NET 10 SDK.

```powershell
.\scripts\get-pdfium.ps1
cargo install uniffi-bindgen-cs --locked --git https://github.com/NordSecurity/uniffi-bindgen-cs --tag v0.12.1+v0.32.2
cargo run --locked -p xtask -- windows-core
dotnet run --project windows/SansonPDF -- .\test-files\sample.pdf
```

## Command-line tools

```sh
cargo run -p sanson-cli -- text input.pdf extracted.md --format markdown
cargo run -p sanson-cli -- page-numbers input.pdf numbered.pdf --position bottom-right
cargo run -p sanson-cli -- --help
```

## Project layout

| Path | Purpose |
| --- | --- |
| `crates/` | Rust PDF engine, PDFium integration, CLI, and UniFFI bindings |
| `apple/` | SwiftUI app and Swift bindings |
| `windows/` | WinUI 3 app and C# bindings |
| `xtask/` | Build and release packaging tools |
| `web/` → `docs/` | React and TypeScript site, published from `main` by GitHub Pages |

Run `make site` with Node.js 22.12 or newer to build the website. Commit changes to `web/` with the regenerated `docs/` files. See the [developer guide](DEVELOPMENT.md) for detailed build, test, and release commands.

## License

Sanson PDF is [MIT licensed](LICENSE). App bundles include the [PDFium](https://pdfium.googlesource.com/pdfium/+/refs/heads/main/LICENSE) runtime.
