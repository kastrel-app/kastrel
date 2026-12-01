//! Generates the app icon (.ico) procedurally and embeds it into the Windows executable.
use std::io::Write;

include!("src/logo.rs");

fn icon_rgba(size: u32) -> Vec<u8> {
    logo_rgba(size, (92, 219, 92))
}

/// ICO with uncompressed 32-bit BMP entries.
fn write_ico(path: &std::path::Path, sizes: &[u32]) {
    let mut images: Vec<Vec<u8>> = vec![];
    for &s in sizes {
        let rgba = icon_rgba(s);
        let mut bmp = Vec::new();
        // BITMAPINFOHEADER (height doubled for XOR+AND masks)
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&(s as i32).to_le_bytes());
        bmp.extend_from_slice(&((s * 2) as i32).to_le_bytes());
        bmp.extend_from_slice(&1u16.to_le_bytes());
        bmp.extend_from_slice(&32u16.to_le_bytes());
        bmp.extend_from_slice(&[0u8; 24]);
        for y in (0..s).rev() {
            for x in 0..s {
                let i = ((y * s + x) * 4) as usize;
                bmp.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
            }
        }
        let mask_row = ((s + 31) / 32) * 4;
        bmp.extend(std::iter::repeat(0u8).take((mask_row * s) as usize));
        images.push(bmp);
    }
    let mut f = std::fs::File::create(path).unwrap();
    f.write_all(&[0, 0, 1, 0]).unwrap();
    f.write_all(&(sizes.len() as u16).to_le_bytes()).unwrap();
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (i, &s) in sizes.iter().enumerate() {
        let b = if s >= 256 { 0 } else { s as u8 };
        f.write_all(&[b, b, 0, 0]).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap();
        f.write_all(&32u16.to_le_bytes()).unwrap();
        f.write_all(&(images[i].len() as u32).to_le_bytes()).unwrap();
        f.write_all(&offset.to_le_bytes()).unwrap();
        offset += images[i].len() as u32;
    }
    for img in images {
        f.write_all(&img).unwrap();
    }
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/logo.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("app.ico");
        write_ico(&out, &[16, 24, 32, 48, 64, 128, 256]);
        let mut res = winresource::WindowsResource::new();
        res.set_icon(out.to_str().unwrap());
        res.set("ProductName", "Kastrel");
        res.set("FileDescription", "Kastrel, a mod manager for Thunderstore games");
        res.set("LegalCopyright", "Kastrel contributors, GPL-3.0");
        if let Err(e) = res.compile() {
            println!("cargo:warning=failed to embed icon: {e}");
        }
    }
}
