// Builds QuietFlow's icon from src/icon_art.rs and puts it into the program file on Windows,
// so Explorer, the taskbar and shortcuts show it.

include!("src/icon_art.rs");

fn main() {
    println!("cargo:rerun-if-changed=src/icon_art.rs");
    println!("cargo:rerun-if-changed=build.rs");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let ico = out.join("quietflow.ico");
    let frames: Vec<image::codecs::ico::IcoFrame> = [16u32, 20, 24, 32, 40, 48, 64, 128, 256]
        .iter()
        .map(|&s| {
            image::codecs::ico::IcoFrame::as_png(&render_icon(s), s, s, image::ExtendedColorType::Rgba8)
                .expect("icon frame")
        })
        .collect();
    let file = std::fs::File::create(&ico).expect("icon file");
    image::codecs::ico::IcoEncoder::new(file).encode_images(&frames).expect("icon");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon(ico.to_str().expect("path"));
        res.set("ProductName", "QuietFlow");
        res.set("FileDescription", "QuietFlow - hold-to-talk voice dictation");
        res.set("CompanyName", "QuietFlow");
        res.set("LegalCopyright", "Copyright (c) 2026 QuietFlow");
        res.set("OriginalFilename", "quietflow.exe");
        res.set("InternalName", "quietflow");
        res.set("Comments", "Dictation app: listens while you hold a shortcut and types what you said.");
        if let Err(e) = res.compile() {
            // The window still gets its icon at run time; only the file icon would be missing.
            println!("cargo:warning=QuietFlow icon not embedded in the .exe: {e}");
        }
    }
}
