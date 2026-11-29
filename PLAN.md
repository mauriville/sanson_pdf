# PLAN.md — Sanson PDF (Rust + GPUI, glass design)

> Instructions for the coding agent. Read this whole file before writing code.
> Build **one milestone at a time**. Stop after each milestone, make sure it builds
> and runs on Windows and macOS, and summarize what was done before moving on.
> Development machine: Windows 11. macOS is tested by the user cloning the repo on their Mac,
> plus a GitHub Actions `macos-latest` job.

## 0. Environment setup (before M0)

Windows dev machine (currently missing all of these):
1. Visual Studio 2026 Community → add workload **"Desktop development with C++"**
   (MSVC x64 tools + Windows 11 SDK). Via installer CLI:
   `vs_installer.exe modify --installPath <path> --add Microsoft.VisualStudio.Workload.NativeDesktop --includeRecommended`
   (or `winget install Microsoft.VisualStudio.2022.BuildTools` equivalent for 2026 if preferred).
2. Rust: `winget install Rustlang.Rustup`, then `rustup default stable-x86_64-pc-windows-msvc`,
   `rustup component add clippy rustfmt`. Open a new shell so `~/.cargo/bin` is on PATH.
3. `git init` in the project folder (git is already installed).

Mac (user): Xcode (full Xcode, not only CLT — GPUI needs the Metal toolchain), rustup stable,
`rustup target add x86_64-apple-darwin aarch64-apple-darwin` (for the universal build in M6).

## 1. Goal

A small, fast, native desktop PDF app for **Windows and macOS** — one Rust codebase,
one UI — that can:

1. **View** PDFs (scroll, zoom, page thumbnails)
2. **Organize pages**: delete, rotate, reorder, extract a range, merge another PDF
3. **Fill PDF forms** (text fields, checkboxes, radio buttons, dropdowns)
4. **Sign** — *visual* signature: draw/import a signature image and place it on a page
5. **Save / Save As**
6. **Tools** (menu item + dialog each, also in the CLI): Protect (AES-256 + permissions),
   Unlock, Split, Images → PDF, PDF → Images, Page numbers, Watermark, Crop, Repair,
   PDF → Text / Markdown
7. **CLI** (`sanson-cli`) for batch jobs on the same core.

Design: our own **glass design language** inspired by Liquid Glass, identical on both
platforms. **No Apple assets** (no SF Symbols, Apple icons or wallpapers).

Out of scope for v1: certificate signatures, text editing, OCR, annotations beyond the
signature stamp. Linux is "nice if it works".

Names: product **Sanson PDF**; app binary `sanson-pdf`; CLI `sanson-cli`; core crate `sanson-core`;
app data dir `SansonPDF`; bundle id `com.sanson.pdf` (placeholder).

## 2. Tech stack

| Concern | Crate | Notes |
|---|---|---|
| UI + widgets | `gpui-kit` (Longbridge) | Re-exports matching GPUI + gpui-component + assets; Metal on macOS, DirectX on Windows |
| PDF engine | `pdfium-render` | render, forms, page ops, save |
| Encryption | `lopdf` | AES-256 protect; unlock fallback. **Verify the chosen version writes V5/R6 (AES-256) before relying on it.** |
| CLI | `clap` (derive) + `wild` | `wild` expands globs on Windows |
| Images / blur | `image` (+ `fast_image_resize` if needed) | |
| Errors | `thiserror` (core), `anyhow` (app) | |
| Logging | `tracing`, `tracing-subscriber` | |
| Channels | `crossbeam-channel` + `futures` oneshot | |
| Persistence | `serde`, `serde_json`, `directories` | |
| Icons | Lucide SVGs | bundled assets |

Dependency rules:
- The current gpui-component project is consolidated into **GPUI Kit**. Follow its current
  README and use `gpui-kit` as the single UI dependency; it owns matching GPUI/component
  revisions and assets. Pin `gpui-kit` to an exact git `rev = "..."` (not a floating branch)
  and commit `Cargo.lock`. Do not add a second, separately sourced `gpui` dependency.
- Add other crates with `cargo add`; no versions from memory.
- **Verify every API against the pinned source** (Zed `crates/gpui/examples/`, gpui-component
  `examples/` + `crates/story/`, docs.rs for the locked `pdfium-render`, its `examples/`).

## 3. Repository structure

```
sanson-pdf/
├─ Cargo.toml                 # [workspace] members = ["crates/*", "xtask"]
├─ PLAN.md, README.md
├─ .github/workflows/ci.yml   # windows-latest + macos-latest: fmt, clippy -D warnings, test, build
├─ scripts/get-pdfium.ps1, get-pdfium.sh
├─ vendor/pdfium/             # gitignored
├─ assets/icons/, assets/app-icon/
├─ test-files/                # sample PDFs incl. a fillable form (generated or permissively licensed)
├─ xtask/                     # release staging: copy pdfium next to binaries, bundle (M6)
└─ crates/
   ├─ sanson-core/            # no GPUI; fully tested
   │  ├─ src/{lib,engine,render,pages,forms,signature,worker,geometry,error,loader}.rs
   │  ├─ src/tools/{protect,split,images,stamp,crop,repair,text}.rs
   │  └─ tests/
   ├─ sanson-cli/
   └─ sanson-pdf/             # GPUI app
      └─ src/{main,theme,glass,workspace,viewer,sidebar,tool_palette,form_overlay,signature_pad,dialogs}.rs
```

`.gitignore`: `target/`, `vendor/`, `*.dll`, `*.dylib`.

## 4. PDFium binaries

From https://github.com/bblanchon/pdfium-binaries, **pinned** to the `chromium/XXXX` build that
the locked `pdfium-render`'s `pdfium_latest` feature targets (scripts default to that tag, not "latest").
- Windows: `pdfium-win-x64.tgz` → `vendor/pdfium/win-x64/bin/pdfium.dll`
- macOS: arm64 + x64 archives, `lipo -create` → `vendor/pdfium/mac-universal/libpdfium.dylib`

Runtime loading (`sanson-core/src/loader.rs`), in order: executable's folder; (macOS)
`../Frameworks/` inside the `.app`; `vendor/pdfium/...` found by walking up from the executable
(covers `cargo run`); system library. **No `build.rs` copying** — dev runs are covered by the
vendor lookup; release staging is done by `xtask`.
If binding fails, the app shows an error window: "PDFium not found — run scripts/get-pdfium".

## 5. Core design (`sanson-core`)

### Threading
- One **worker thread** owns PDFium. Keep `Pdfium` as a local in the worker's main function,
  then create its `HashMap<DocId, PdfDocument<'_>>` in that same scope. This is not a
  self-referential struct: the local PDFium outlives the map naturally, so no `Box::leak`
  or process-lifetime memory leak is needed.
- `Engine { tx: Sender<Command> }` is `Clone + Send + Sync`; each call sends a `Command` with a
  oneshot reply and returns a future awaited from GPUI `cx.spawn` tasks.

```rust
impl Engine {
    pub fn start() -> Result<Self, PdfError>;
    pub async fn open(&self, path: PathBuf, password: Option<String>) -> Result<DocMeta, PdfError>;
    pub async fn render_page(&self, doc: DocId, page: u32, scale: f32) -> Result<Bitmap, PdfError>;
    pub async fn thumbnail(&self, doc: DocId, page: u32, max_px: u32) -> Result<Bitmap, PdfError>;
    pub async fn delete_pages(&self, doc: DocId, pages: Vec<u32>) -> Result<DocMeta, PdfError>;
    pub async fn rotate_pages(&self, doc: DocId, pages: Vec<u32>, degrees: i32) -> Result<DocMeta, PdfError>;
    pub async fn reorder_pages(&self, doc: DocId, new_order: Vec<u32>) -> Result<DocMeta, PdfError>;
    pub async fn extract_pages(&self, doc: DocId, pages: Vec<u32>, out: PathBuf) -> Result<(), PdfError>;
    pub async fn merge_from(&self, doc: DocId, other: PathBuf, insert_at: u32) -> Result<DocMeta, PdfError>;
    pub async fn form_fields(&self, doc: DocId) -> Result<Vec<FormField>, PdfError>;
    pub async fn set_field_value(&self, doc: DocId, field: FieldId, value: FieldValue) -> Result<(), PdfError>;
    pub async fn place_image(&self, doc: DocId, page: u32, png: Vec<u8>, rect: PdfRect) -> Result<(), PdfError>;
    pub async fn save(&self, doc: DocId, path: PathBuf) -> Result<(), PdfError>;
    pub async fn close(&self, doc: DocId);
}
pub fn parse_page_range(input: &str, page_count: u32) -> Result<Vec<u32>, PdfError>; // "1-3,7"
```
- `Bitmap` = `{ width, height, data: Vec<u8> }` in **BGRA** (what GPUI's `RenderImage` expects).
  Set `PdfRenderConfig::set_reverse_byte_order(false)`: pdfium-render reverses the byte order
  by default even though the PDFium bitmap format defaults to BGRA.
- `DocMeta` = page count, page sizes (points, after rotation), dirty flag, `encrypted`.

### Tools API
Same as the original plan (ProtectOptions, SplitMode, PageFit, PageNumberOptions,
WatermarkOptions, crop, repair → RepairReport, extract_text → Plain | Markdown).

Implementation notes (verify each against pinned versions):
- **Protect**: PDFium save → bytes → lopdf → AES-256 with user/owner passwords + permission
  flags → safe save. Never log/persist passwords. Owner password defaults to random (`getrandom`).
- **Unlock**: first try PDFium `FPDF_SaveAsCopy` with `FPDF_REMOVE_SECURITY` — via the
  safe API if exposed, else through `pdfium.bindings()` (still inside core). Fallback: lopdf
  decrypt. Only with the correct password.
- **Split / extract**: copy page ranges into new documents.
- **Reorder**: use a pdfium-render move-pages API if present (FPDF_MovePages); else rebuild
  by copying pages in order and swap the document.
- **Images → PDF**: one page per image, scaled per `PageFit`, apply EXIF orientation.
- **PDF → Images**: render at `dpi/72`, convert BGRA→RGBA, encode with `image`.
- **Page numbers / watermark**: text objects (Helvetica) / image objects; anchor using the
  CropBox and honor `/Rotate`. Text opacity via fill alpha. **Image watermark opacity: bake
  into the PNG alpha before placing** (PDFium has no simple per-image opacity).
- **Crop**: set CropBox, keep MediaBox; UI says it's non-destructive.
- **Forms**: after setting values make sure appearances are regenerated (PDFium form fill
  env) or set `/NeedAppearances true`; test in other viewers early in M3.
- **Repair**: PDFium open + re-save; fallback lopdf lenient load.
- **Text/Markdown**: per-page extraction; paragraphs by line gaps, headings by font size, `---`
  between pages; labeled best effort.

### Rules
- Safe save: temp file in the same folder, then rename over the target (on Windows use a
  replace-capable rename; handle the source file being the open document).
- Coordinates: PDF points, bottom-left origin; `geometry.rs` converts once (unit-tested);
  field rects returned in top-left-origin points.
- Render with form fields drawn.
- No `unwrap()`/`expect()` outside tests. Core has no GPUI dependency.

## 6. Glass design system

### Layers (back to front)
1. **Window backdrop** via `WindowBackgroundAppearance` (verify variants at pinned rev):
   macOS `Blurred`; Windows 11 `MicaAltBackdrop` (setting: or `Blurred`); solid fallback color
   for Windows 10. Root view background translucent.
2. **Chrome**: custom title bar + sidebar as translucent tinted surfaces. Native traffic lights
   on macOS, drawn caption buttons on Windows (follow gpui-component `TitleBar` / Zed).
3. **Document**: opaque pages on a neutral canvas. No glass on page content.
4. **Floating glass controls** (`GlassPanel`): tool palette, zoom pill, page indicator, pickers.

### `GlassPanel` (`glass.rs`) — the M0 spike
- For each rendered page, a **blurred downscaled copy** (1/4–1/8 scale, Gaussian ~8–12 px at
  that scale) is made on a background task and cached with the page texture.
- Per frame, for each panel: compute which blurred-page regions lie under the panel's screen
  rect (same transform as the real pages), **CPU-composite them into one small panel-sized
  BGRA buffer** (tiny at 1/4–1/8 scale), and paint it as a single image **with the panel's
  corner radii** (GPUI images support rounded corners; content masks are rectangular only).
  Re-composite only when panel rect or scroll/zoom changed; **`drop_image` the previous
  texture** so the atlas doesn't leak.
- Then: tint (light white ~55–65%, dark near-black ~45–55%), 1 px top-bright gradient
  highlight border, soft outer shadow.
- Fallback if the above is too slow/jittery: frost in an inset rectangle, tint + border form
  the rounded shape.
- Animations ~150–200 ms ease-out. "Reduce transparency" setting (+ OS setting where readable)
  swaps glass for solid. WCAG AA text contrast on glass.

### Tokens (`theme.rs`)
Radii (panel 16–20, button 10, pill full), spacing 4/8/12/16/24, glass tints, highlight stops,
shadow, single accent, text-on-glass colors, light/dark following OS. Feed gpui-component's theme.

### Typography & icons
System UI font (SF Pro / Segoe UI Variable). Lucide icons, consistent sizes.

## 7. App behavior

- Open: `prompt_for_paths`, drag-and-drop, CLI arg, Recent files.
- Menus: native on macOS; title-bar menu button on Windows.
- Shortcuts (cmd/ctrl): open, save, save as, close, zoom in/out/reset, fit width, delete pages,
  rotate, Tab/Shift+Tab fields, Esc cancels placement.
- Unsaved changes: marker in title; close asks Save / Don't Save / Cancel.
- Viewer: continuous scroll; render visible pages at `zoom * scale_factor`; cache keyed by
  `(page, zoom_bucket)`; **evict far-off-screen textures with `window.drop_image`** (memory bound);
  show scaled thumbnail until hi-res arrives; cancel/skip stale render requests while scrolling.
- Errors: gpui-component notification + log.

## 8. Milestones

### M0 — Skeleton + glass spike
1. `git init`, workspace, `.gitignore`, crates, xtask stub.
2. PDFium scripts pinned to the right chromium tag.
3. Core: error, geometry (+tests), loader, worker-scoped Pdfium, `Engine::start/open/render_page`, test on a sample PDF.
4. Pin GPUI Kit to a known working git revision (it owns matching GPUI and component versions),
   commit `Cargo.lock`.
5. App: backdrop, custom glass title bar (caption buttons on Windows), sidebar placeholder,
   open via dialog/arg, page 1 in a scrollable canvas, PDFium-missing error window.
6. Glass spike: blurred copies + `GlassPanel` zoom pill frosting correctly while scrolling; light/dark tokens.
7. README (setup Windows + macOS), CI workflow (Windows + macOS).
- **Done when:** runs on Windows 11 (agent) and macOS (user clones and runs), CI green,
  missing PDFium shows clear error, screenshots of the glass panel on both in README.

### M1 — Viewer
Continuous scroll, zoom (Ctrl/⌘+wheel, pinch, keys, fit width/page), thumbnail sidebar,
page indicator "X / N", drag-and-drop, password prompt, Recent files.
**Done when:** 200+ page PDF scrolls at 60 fps, memory bounded.

### M2 — Page operations
Multi-select thumbnails; delete, rotate ±90°, drag reorder; extract range; merge at start/end/after current; Save / Save As.
**Done when:** round-trips verified; core tests for parse-range, delete, rotate, reorder, merge, extract.

### M3 — Form filling
Core list/set fields; overlaid inputs at `rect * zoom`; tab order; re-render after edit; optional flatten.
**Done when:** values show in Adobe Reader / Edge / Preview.

### M4 — Visual signature
Import PNG/JPEG signature images, optionally remove a near-white background, save reusable
stamps in `%APPDATA%\SansonPDF\signatures\` /
`~/Library/Application Support/SansonPDF/signatures/`, and place with aspect-locked drag/resize
→ `place_image`.
**Done when:** signature visible in other viewers after save.

M4 implementation note: imported PNG/JPEG stamps can optionally have near-white pixels
converted to transparency, are saved for reuse in the app's signatures folder, and can be
drag-sized on a page with aspect ratio preserved. These are visual image stamps only, not
cryptographic or certificate-backed digital signatures. Certificate/PAdES signing remains
future work.

### M5 — Tools + CLI
Core (with tests) → UI (Tools menu + glass Tools panel, dialogs, live previews) → CLI. Order:
1. Split, PDF → Images, Images → PDF (dropped images → "Create PDF")
2. Protect + Unlock
3. Page numbers, Watermark, Crop
4. Repair, Text/Markdown
5. `sanson-cli` subcommands: merge, split, protect, unlock, images-to-pdf, to-images,
   page-numbers, watermark, text. Passwords only via `--password-stdin` or prompt (`rpassword`).
   Globs via `wild` on Windows.
**Done when:** every tool has a core test with a file in `test-files/`, works in UI and CLI,
output opens correctly in Adobe Reader / Edge / Preview.

### M6 — Polish & packaging
Undo for last page op, settings (theme, backdrop, reduce transparency), icons, About.
Ship CLI with the app. Windows x64: embedded icon, ZIP with `pdfium.dll`, and Inno Setup
installer registering `.pdf` as an available file type. macOS Apple Silicon: arm64 `.app`
with the icon, PDFium in `Contents/Frameworks`, PDF document type in Info.plist, ad-hoc
signature, and `.dmg`. Developer ID signing and notarization require an Apple Developer
account and remain a distribution follow-up.

## 9. Quality rules
- `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` pass on both OSes (CI enforces).
- Core never depends on GPUI; UI never touches PDFium.
- No `unwrap()`/`expect()` in app paths; errors shown to the user.
- Glass styling only in `theme.rs` + `glass.rs`.
- Commit after each milestone.

## 10. Future (not v1)
Compress, Redact, Compare, add text/shapes/images; OCR, PDF/A, Office → PDF; PAdES signatures
(lopdf + RustCrypto `cms`); annotations, search, print; real refraction if GPUI exposes shaders.
