fn main() {
    // The native app window (akari) is declared in Slint markup.
    slint_build::compile("src/ui/all.slint").expect("compile src/ui/all.slint");

    // The app icon, embedded in every executable (Explorer, Start menu, taskbar) as resource 1.
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ico = out.join("app.ico");
    std::fs::copy("assets/akari.ico", &ico).expect("copy app.ico");
    let rc = out.join("app.rc");
    // By its name alone: Microsoft's rc.exe can't read a path with Japanese letters in it.
    let v = std::env::var("CARGO_PKG_VERSION").unwrap();
    let n = v.replace('.', ",");
    let words: String = [("CompanyName", "invictus-1"), ("FileDescription", "Akari"), ("FileVersion", &v), ("LegalCopyright", "Copyright (c) 2026 invictus-1. GPL-3.0."), ("ProductName", "Akari"), ("ProductVersion", &v)]
        .map(|(k, v)| format!("VALUE \"{k}\", \"{v}\\0\"\n"))
        .concat();
    std::fs::write(&rc, format!("1 ICON \"app.ico\"\n1 VERSIONINFO\nFILEVERSION {n},0\nPRODUCTVERSION {n},0\nFILEOS 0x40004\nFILETYPE 1\nBEGIN\nBLOCK \"StringFileInfo\"\nBEGIN\nBLOCK \"040904b0\"\nBEGIN\n{words}END\nEND\nBLOCK \"VarFileInfo\"\nBEGIN\nVALUE \"Translation\", 0x409, 1200\nEND\nEND\n")).expect("write app.rc");
    let here = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rerun-if-changed=src/akari.manifest");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{here}\\src\\akari.manifest");
    // DLLs only from System32, never from beside the file, which as a setup lies among downloads and
    // runs as administrator.
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    std::env::set_current_dir(&out).expect("go to OUT_DIR");
    embed_resource::compile(&rc, embed_resource::NONE).manifest_optional().expect("embed icon");
    println!("cargo:rerun-if-changed=assets/akari.ico");
}
