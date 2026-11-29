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

## Glass screenshots

Windows 11 M0 capture:

![Sanson PDF showing the first page and frosted zoom pill](screenshots/windows-m0.png)

The macOS capture will be added after the app is run and verified on macOS.

## PDFium licensing

PDFium is downloaded separately into the ignored `vendor/pdfium/` directory. Sanson PDF does
not redistribute the binary from the source repository. The download scripts pin build 8125,
the PDFium API version targeted by the initial `pdfium-render` dependency.
