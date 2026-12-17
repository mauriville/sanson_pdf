mod bundle;
#[cfg(any(target_os = "macos", windows))]
mod release;

use std::{env, error::Error, fmt::Write as _, fs, path::Path, process::Command};

fn main() -> Result<(), Box<dyn Error>> {
    match env::args().nth(1).as_deref() {
        #[cfg(windows)]
        Some(command) if command == "release" => build_windows(command)?,
        Some("icons") => {
            generate_icons()?;
            println!("Generated Windows and macOS icons in assets/app-icon/");
        }
        #[cfg(target_os = "macos")]
        Some("dmg-background") => generate_dmg_background()?,
        Some(
            command @ ("windows-core" | "windows-app" | "windows-installer" | "windows-install"
            | "windows-release"),
        ) => {
            #[cfg(windows)]
            build_windows(command)?;
            #[cfg(not(windows))]
            return Err(format!("{command} must run on Windows").into());
        }
        Some(command @ ("apple" | "mac-app" | "mac-release" | "bundle-mac" | "release")) => {
            if !cfg!(target_os = "macos") {
                return Err(format!("{command} must run on macOS").into());
            }
            let release_build = matches!(command, "mac-release" | "bundle-mac" | "release");
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
            fs::create_dir_all(root.join("target"))?;
            let build_lock = fs::File::create(root.join("target/apple-build.lock"))?;
            build_lock.lock()?;
            #[cfg(target_os = "macos")]
            if command == "release" {
                release::preflight(&root)?;
            }
            let status = Command::new("bash")
                .arg(root.join("scripts/build-apple-core.sh"))
                .status()?;
            if !status.success() {
                return Err(format!("Apple core build failed: {status}").into());
            }
            if command != "apple" {
                let project = root.join("apple/SansonPDF");
                let status = Command::new("xcodegen").current_dir(&project).status()?;
                if !status.success() {
                    return Err(format!("Xcode project generation failed: {status}").into());
                }
                let status = Command::new("xcodebuild")
                    .current_dir(project)
                    .args(["-project", "SansonPDF.xcodeproj", "-scheme", "SansonPDF"])
                    .args([
                        "-configuration",
                        if release_build { "Release" } else { "Debug" },
                    ])
                    .arg("-derivedDataPath")
                    .arg(root.join("target/apple-app"))
                    .args([
                        "-destination",
                        "generic/platform=macOS",
                        "ONLY_ACTIVE_ARCH=NO",
                        concat!(
                            "MARKETING_VERSION=",
                            env!("CARGO_PKG_VERSION_MAJOR"),
                            ".",
                            env!("CARGO_PKG_VERSION_MINOR"),
                            ".",
                            env!("CARGO_PKG_VERSION_PATCH")
                        ),
                        "build",
                    ])
                    .status()?;
                if !status.success() {
                    return Err(format!("Mac app build failed: {status}").into());
                }
                if release_build {
                    bundle::mac()?;
                    #[cfg(target_os = "macos")]
                    if command == "release" {
                        release::stage(&root)?;
                    }
                } else {
                    println!("Built target/apple-app/Build/Products/Debug/Sanson PDF.app");
                }
            }
        }
        Some("gen-form-fixture") => {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../test-files/form-sample.pdf");
            write_form_fixture(&path)?;
            println!("Generated {}", path.display());
        }
        _ => {
            eprintln!("Usage: cargo run -p xtask -- icons");
            eprintln!("Usage: cargo run -p xtask -- mac-release");
            eprintln!("Usage: cargo run -p xtask -- dmg-background");
            eprintln!("Usage: cargo run -p xtask -- release");
            eprintln!("Usage: cargo run -p xtask -- windows-core");
            eprintln!("Usage: cargo run -p xtask -- windows-app");
            eprintln!("Usage: cargo run -p xtask -- windows-installer");
            eprintln!("Usage: cargo run -p xtask -- windows-install");
            eprintln!("Usage: cargo run -p xtask -- windows-release");
            eprintln!("Usage: cargo run -p xtask -- apple");
            eprintln!("Usage: cargo run -p xtask -- mac-app");
            eprintln!("Usage: cargo run -p xtask -- gen-form-fixture");
        }
    }
    Ok(())
}

#[cfg(windows)]
fn build_windows(command: &str) -> Result<(), Box<dyn Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    fs::create_dir_all(root.join("target"))?;
    let build_lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("target/windows-build.lock"))?;
    build_lock.lock()?;
    if command == "release" {
        release::preflight(&root)?;
    }

    let script = if command == "windows-core" {
        "build-windows-core.ps1"
    } else {
        "build-windows-app.ps1"
    };
    let mut build = Command::new("powershell.exe");
    build
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(root.join("scripts").join(script));
    if command != "windows-core" {
        build.args(["-Version", env!("CARGO_PKG_VERSION")]);
    }
    if command == "windows-install" {
        build.arg("-Install");
    }
    if matches!(command, "windows-release" | "release") {
        build.arg("-ArchiveName").arg(release::artifact_name());
    }
    if matches!(
        command,
        "windows-installer" | "windows-install" | "windows-release" | "release"
    ) {
        build.arg("-InstallerName").arg(release::installer_name());
    }
    let status = build.status()?;
    if !status.success() {
        return Err(format!("{command} failed: {status}").into());
    }
    if command == "release" {
        release::stage(&root)?;
    }
    Ok(())
}

fn generate_icons() -> Result<(), Box<dyn Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or_else(|| std::io::Error::other("xtask must be inside the workspace"))?;
    let icon_dir = root.join("assets/app-icon");
    let regular = parse_svg(&fs::read(icon_dir.join("sanson.svg"))?)?;
    let small = parse_svg(&fs::read(icon_dir.join("sanson-small.svg"))?)?;

    let ico_sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256];
    let mut ico_images = Vec::with_capacity(ico_sizes.len());
    for size in ico_sizes {
        let tree = if size <= 32 { &small } else { &regular };
        ico_images.push((size, render_png(tree, size)?));
    }
    fs::write(icon_dir.join("sanson.ico"), create_ico(&ico_images)?)?;

    let icns_sizes = [16, 32, 64, 128, 256, 512, 1024];
    let mut icns_images = Vec::with_capacity(icns_sizes.len());
    for size in icns_sizes {
        let tree = if size <= 32 { &small } else { &regular };
        icns_images.push((size, render_png(tree, size)?));
    }
    fs::write(icon_dir.join("sanson.icns"), create_icns(&icns_images)?)?;

    Ok(())
}

#[cfg(target_os = "macos")]
fn generate_dmg_background() -> Result<(), Box<dyn Error>> {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/dmg");
    let mut options = resvg::usvg::Options::default();
    let fonts = options.fontdb_mut();
    for font in ["Arial.ttf", "Arial Bold.ttf"] {
        fonts.load_font_file(Path::new("/System/Library/Fonts/Supplemental").join(font))?;
    }
    let background =
        resvg::usvg::Tree::from_data(&fs::read(assets.join("background.svg"))?, &options)?;
    let width = background.size().width() as u32;
    fs::write(
        assets.join("background.png"),
        render_png(&background, width)?,
    )?;
    fs::write(
        assets.join("background@2x.png"),
        render_png(&background, width * 2)?,
    )?;
    Ok(())
}

fn parse_svg(data: &[u8]) -> Result<resvg::usvg::Tree, Box<dyn Error>> {
    Ok(resvg::usvg::Tree::from_data(
        data,
        &resvg::usvg::Options::default(),
    )?)
}

fn render_png(tree: &resvg::usvg::Tree, size: u32) -> Result<Vec<u8>, Box<dyn Error>> {
    let scale = size as f32 / tree.size().width();
    let height = (tree.size().height() * scale).round() as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, height)
        .ok_or_else(|| std::io::Error::other("could not allocate image"))?;
    resvg::render(
        tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap.encode_png()?)
}

fn create_ico(images: &[(u32, Vec<u8>)]) -> Result<Vec<u8>, Box<dyn Error>> {
    let count = u16::try_from(images.len())?;
    let mut output = Vec::new();
    output.extend_from_slice(&[0, 0, 1, 0]);
    output.extend_from_slice(&count.to_le_bytes());

    let mut offset = u32::try_from(6 + images.len() * 16)?;
    for (size, png) in images {
        let dimension = if *size == 256 {
            0
        } else {
            u8::try_from(*size)?
        };
        output.extend_from_slice(&[dimension, dimension, 0, 0]);
        output.extend_from_slice(&1_u16.to_le_bytes());
        output.extend_from_slice(&32_u16.to_le_bytes());
        output.extend_from_slice(&u32::try_from(png.len())?.to_le_bytes());
        output.extend_from_slice(&offset.to_le_bytes());
        offset = offset
            .checked_add(u32::try_from(png.len())?)
            .ok_or_else(|| std::io::Error::other("ICO file is too large"))?;
    }

    for (_, png) in images {
        output.extend_from_slice(png);
    }
    Ok(output)
}

fn create_icns(images: &[(u32, Vec<u8>)]) -> Result<Vec<u8>, Box<dyn Error>> {
    let total_size = images.iter().try_fold(8_usize, |total, (_, png)| {
        total
            .checked_add(8 + png.len())
            .ok_or_else(|| std::io::Error::other("ICNS file is too large"))
    })?;
    let mut output = Vec::with_capacity(total_size);
    output.extend_from_slice(b"icns");
    output.extend_from_slice(&u32::try_from(total_size)?.to_be_bytes());

    for (size, png) in images {
        let chunk = match size {
            16 => *b"icp4",
            32 => *b"icp5",
            64 => *b"icp6",
            128 => *b"ic07",
            256 => *b"ic08",
            512 => *b"ic09",
            1024 => *b"ic10",
            _ => {
                return Err(
                    std::io::Error::other(format!("unsupported ICNS image size: {size}")).into(),
                );
            }
        };
        output.extend_from_slice(&chunk);
        output.extend_from_slice(&u32::try_from(8 + png.len())?.to_be_bytes());
        output.extend_from_slice(png);
    }
    Ok(output)
}

fn write_form_fixture(path: &Path) -> Result<(), Box<dyn Error>> {
    let content = [
        "BT /F1 18 Tf 72 750 Td (Sanson PDF form sample) Tj ET",
        "BT /F1 11 Tf 72 724 Td (Name) Tj ET",
        "BT /F1 11 Tf 72 674 Td (Agree to the terms) Tj ET",
        "BT /F1 11 Tf 72 630 Td (Favorite color) Tj ET",
        "BT /F1 11 Tf 72 566 Td (Status) Tj ET",
        "BT /F1 11 Tf 72 506 Td (Region) Tj ET",
        "BT /F1 11 Tf 72 412 Td (Notes) Tj ET",
        "BT /F1 11 Tf 72 318 Td (Read-only reference) Tj ET",
    ]
    .join("\n");
    let name_appearance = concat!(
        "q 1 1 1 rg 0 0 228 30 re f 0.25 0.30 0.38 RG 0.8 w 0.5 0.5 227 29 re S Q\n",
        "BT /Helv 12 Tf 4 9 Td (Initial) Tj ET"
    );
    let choice_appearance = concat!(
        "q 1 1 1 rg 0 0 168 26 re f 0.25 0.30 0.38 RG 0.8 w 0.5 0.5 167 25 re S Q\n",
        "BT /Helv 12 Tf 4 7 Td (Red) Tj ET\n",
        "q 0.3 0.3 0.3 RG 1 w 151 16 m 155 11 l 159 16 l S Q"
    );
    let multiline_appearance = concat!(
        "q 1 1 1 rg 0 0 228 50 re f 0.25 0.30 0.38 RG 0.8 w 0.5 0.5 227 49 re S Q\n",
        "BT /Helv 11 Tf 4 34 Td (Add a note...) Tj ET"
    );
    let locked_appearance = concat!(
        "q 0.94 0.95 0.97 rg 0 0 228 30 re f 0.6 0.62 0.66 RG 0.8 w 0.5 0.5 227 29 re S Q\n",
        "BT /Helv 12 Tf 4 9 Td (Read only) Tj ET"
    );
    let objects = vec![
        "<< /Type /Catalog /Pages 2 0 R /AcroForm 9 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 6 0 R >> >> /Contents 4 0 R /Annots [5 0 R 7 0 R 8 0 R 13 0 R 14 0 R 17 0 R 18 0 R 19 0 R] >>".to_owned(),
        stream_object("<<", &content),
        "<< /Type /Annot /Subtype /Widget /FT /Tx /T (Name) /V (Initial) /Rect [72 690 300 720] /P 3 0 R /F 4 /DA (/Helv 12 Tf 0 g) /AP << /N 20 0 R >> >>".to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        "<< /Type /Annot /Subtype /Widget /FT /Btn /T (Agree) /V /Off /AS /Off /Rect [72 650 90 668] /P 3 0 R /F 4 /AP << /N << /Off 10 0 R /Yes 11 0 R >> >> >>".to_owned(),
        "<< /Type /Annot /Subtype /Widget /FT /Ch /Ff 131072 /T (Favorite) /V (Red) /Opt [(Red) (Green) (Blue)] /Rect [72 590 240 616] /P 3 0 R /F 4 /DA (/Helv 12 Tf 0 g) /AP << /N 21 0 R >> >>".to_owned(),
        "<< /Fields [5 0 R 7 0 R 8 0 R 12 0 R 15 0 R 18 0 R 19 0 R] /NeedAppearances true /DR << /Font << /Helv 6 0 R >> >> >>".to_owned(),
        stream_object(
            "<< /Type /XObject /Subtype /Form /BBox [0 0 18 18] /Resources << >>",
            "q 1 1 1 rg 0 0 18 18 re f 0.25 0.30 0.38 RG 1 w 0.5 0.5 17 17 re S Q",
        ),
        stream_object(
            "<< /Type /XObject /Subtype /Form /BBox [0 0 18 18] /Resources << >>",
            "q 1 1 1 rg 0 0 18 18 re f 0.25 0.30 0.38 RG 1 w 0.5 0.5 17 17 re S 3 9 m 7 4 l 15 14 l S Q",
        ),
        "<< /FT /Btn /Ff 32768 /T (Status) /V /Off /Kids [13 0 R 14 0 R] >>".to_owned(),
        "<< /Type /Annot /Subtype /Widget /Parent 12 0 R /AS /Off /Rect [72 535 90 553] /P 3 0 R /F 4 /AP << /N << /Off 10 0 R /OptionA 11 0 R >> >> >>".to_owned(),
        "<< /Type /Annot /Subtype /Widget /Parent 12 0 R /AS /Off /Rect [112 535 130 553] /P 3 0 R /F 4 /AP << /N << /Off 10 0 R /OptionB 11 0 R >> >> >>".to_owned(),
        "<< /T (Preferences) /Kids [16 0 R] >>".to_owned(),
        "<< /FT /Ch /T (Region) /V (North) /Opt [(North) (South)] /Kids [17 0 R] >>".to_owned(),
        "<< /Type /Annot /Subtype /Widget /Parent 16 0 R /Rect [72 440 240 490] /P 3 0 R /F 4 /DA (/Helv 12 Tf 0 g) >>".to_owned(),
        "<< /Type /Annot /Subtype /Widget /FT /Tx /Ff 1 /T (Locked) /V (Read only) /Rect [72 280 300 310] /P 3 0 R /F 4 /DA (/Helv 12 Tf 0 g) /AP << /N 23 0 R >> >>".to_owned(),
        "<< /Type /Annot /Subtype /Widget /FT /Tx /Ff 4096 /T (Notes) /V (Add a note...) /Rect [72 345 300 395] /P 3 0 R /F 4 /DA (/Helv 11 Tf 0 g) /AP << /N 22 0 R >> >>".to_owned(),
        stream_object(
            "<< /Type /XObject /Subtype /Form /BBox [0 0 228 30] /Resources << /Font << /Helv 6 0 R >> >>",
            name_appearance,
        ),
        stream_object(
            "<< /Type /XObject /Subtype /Form /BBox [0 0 168 26] /Resources << /Font << /Helv 6 0 R >> >>",
            choice_appearance,
        ),
        stream_object(
            "<< /Type /XObject /Subtype /Form /BBox [0 0 228 50] /Resources << /Font << /Helv 6 0 R >> >>",
            multiline_appearance,
        ),
        stream_object(
            "<< /Type /XObject /Subtype /Form /BBox [0 0 228 30] /Resources << /Font << /Helv 6 0 R >> >>",
            locked_appearance,
        ),
    ];
    let mut bytes = b"%PDF-1.4\n% Sanson PDF generated form fixture\n".to_vec();
    let mut offsets = Vec::with_capacity(objects.len());
    for (index, object) in objects.iter().enumerate() {
        offsets.push(bytes.len());
        bytes.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", index + 1).as_bytes());
    }
    let xref_offset = bytes.len();
    let mut xref = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for offset in offsets {
        writeln!(&mut xref, "{offset:010} 00000 n ")?;
    }
    write!(
        &mut xref,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
        objects.len() + 1
    )?;
    bytes.extend_from_slice(xref.as_bytes());
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bytes)?;
    Ok(())
}

fn stream_object(dictionary: &str, stream: &str) -> String {
    format!(
        "{dictionary} /Length {} >>\nstream\n{stream}\nendstream",
        stream.len()
    )
}
