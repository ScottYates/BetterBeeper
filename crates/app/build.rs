//! Gives the Windows program its icon and its name in the file's
//! properties. The window, the taskbar and the installer's shortcuts take
//! the icon from the program.

/// Carries a copy of libmpv in the program when the build is given one:
/// `BB_MPV_GZ` names the library, packed with gzip. Without it the
/// program is built with none and looks for the system's.
fn carry_mpv() {
    println!("cargo:rustc-check-cfg=cfg(bb_mpv_embedded)");
    println!("cargo:rerun-if-env-changed=BB_MPV_GZ");
    let Some(packed) = std::env::var_os("BB_MPV_GZ").filter(|path| !path.is_empty()) else {
        return;
    };
    println!("cargo:rerun-if-changed={}", packed.to_string_lossy());
    let bytes = match std::fs::read(&packed) {
        Ok(bytes) if !bytes.is_empty() => bytes,
        Ok(_) => panic!("BB_MPV_GZ names an empty file"),
        Err(error) => panic!("BB_MPV_GZ cannot be read: {error}"),
    };
    // A name for this very copy, so that each one is unpacked to a
    // folder of its own: an FNV-1a hash of the packed bytes.
    let id = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is set"));
    std::fs::write(out.join("libmpv.gz"), &bytes).expect("the packed library is copied");
    println!("cargo:rustc-env=BB_MPV_ID={id:016x}");
    println!("cargo:rustc-cfg=bb_mpv_embedded");
}

fn main() {
    carry_mpv();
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
