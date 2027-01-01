include!("src/icon_art.rs");

fn main() {
    // The native app window (akari) is declared in Slint markup.
    slint_build::compile("src/ui/all.slint").expect("compile src/ui/all.slint");

    // The app icon, embedded in every executable (Explorer, Start menu, taskbar) as resource 1.
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ico = out.join("app.ico");
    std::fs::write(&ico, ico_file(&[16, 20, 24, 32, 40, 48, 64, 256])).expect("write app.ico");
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
    println!("cargo:rerun-if-changed=src/icon_art.rs");
}

/// A .ico with one 32-bit BMP image per size (alpha channel, empty AND mask).
fn ico_file(sizes: &[u32]) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes.iter().map(|&s| bmp_entry(s)).collect();
    let mut f = vec![0, 0, 1, 0];
    f.extend((sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&s, img) in sizes.iter().zip(&images) {
        let dim = if s >= 256 { 0 } else { s as u8 };
        f.extend([dim, dim, 0, 0]);
        f.extend(1u16.to_le_bytes());
        f.extend(32u16.to_le_bytes());
        f.extend((img.len() as u32).to_le_bytes());
        f.extend(offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in images {
        f.extend(img);
    }
    f
}

fn bmp_entry(size: u32) -> Vec<u8> {
    let rgba = draw_icon(size);
    let mask_row = size.div_ceil(32) * 4;
    let mut b = vec![];
    b.extend(40u32.to_le_bytes());
    b.extend((size as i32).to_le_bytes());
    b.extend((size as i32 * 2).to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(32u16.to_le_bytes());
    b.extend(0u32.to_le_bytes());
    b.extend((size * size * 4 + mask_row * size).to_le_bytes());
    b.extend([0u8; 16]);
    for y in (0..size).rev() {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            b.extend([rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
        }
    }
    b.extend(vec![0u8; (mask_row * size) as usize]);
    b
}
