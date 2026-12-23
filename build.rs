//! Windows executable icon, version info and manifest.
#[cfg(windows)]
fn main() {
    let mut res = winres::WindowsResource::new();
    res.set_icon("assets/icon.ico")
        .set("ProductName", "Chromabi")
        .set("FileDescription", "Chromabi - Mabinogi dye helper")
        .set_manifest(include_str!("assets/chromabi.manifest"));
    res.compile().expect("Windows resources");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/chromabi.manifest");
}
#[cfg(not(windows))]
fn main() {}
