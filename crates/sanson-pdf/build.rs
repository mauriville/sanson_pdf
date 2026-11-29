use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let icon = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/app-icon/sanson.ico");
    println!("cargo:rerun-if-changed={}", icon.display());

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon(
            icon.to_str()
                .ok_or("Windows icon path is not valid Unicode")?,
        );
        resource.compile()?;
    }

    Ok(())
}
