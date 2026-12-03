//! Embeds the icon and version info into the Windows executable. No-op elsewhere.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icon.ico")
        .set("ProductName", "Soundwave")
        .set("FileDescription", "Soundwave audio player")
        .set("InternalName", "soundwave");
    if let Err(e) = res.compile() {
        // A missing resource compiler shouldn't break the build; the exe just lacks an icon.
        println!("cargo:warning=could not embed Windows icon: {e}");
    }
}
