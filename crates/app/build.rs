//! Gives the Windows program its icon and its name in the file's
//! properties. The window, the taskbar and the installer's shortcuts take
//! the icon from the program.

fn main() {
    println!("cargo:rerun-if-changed=../../build/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("../../build/icon.ico");
    resource.set("ProductName", "Better Beeper Rust");
    resource.set("FileDescription", "Better Beeper Rust");
    resource.set("LegalCopyright", "Copyright 2026 Scott Yates");
    if let Err(error) = resource.compile() {
        // A program without an icon still runs; the build says why.
        println!("cargo:warning=no icon in the program: {error}");
    }
}
