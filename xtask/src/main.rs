use std::{env, error::Error, fmt::Write as _, fs, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    match env::args().nth(1).as_deref() {
        Some("gen-form-fixture") => {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../test-files/form-sample.pdf");
            write_form_fixture(&path)?;
            println!("Generated {}", path.display());
        }
        _ => {
            eprintln!("Usage: cargo run -p xtask -- gen-form-fixture");
            eprintln!("Release staging is implemented with the packaging milestone.");
        }
    }
    Ok(())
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
