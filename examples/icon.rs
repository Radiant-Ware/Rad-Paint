//! Regenerate `packaging/rad-paint.ico` from the app mark.
//!
//! ```sh
//! cargo run --example icon
//! ```
//!
//! The mark itself lives in `src/app.rs` (`app_icon_at`), so the window icon and
//! the executable's icon stay the same drawing.

use std::io::Cursor;

use rad_paint::app_icon_at;

const SIZES: [u32; 5] = [16, 32, 48, 64, 256];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut pngs = Vec::new();
    for size in SIZES {
        let icon = app_icon_at(size);
        let image = image::RgbaImage::from_raw(size, size, icon.rgba)
            .ok_or("icon buffer does not match its size")?;
        let mut png = Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png)?;
        pngs.push(png.into_inner());
    }

    // An ICO file is a directory followed by the images; PNG payloads are
    // understood by Windows Vista and later.
    let count = SIZES.len() as u16;
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // 1 = icon
    out.extend_from_slice(&count.to_le_bytes());
    let mut offset = 6 + 16 * SIZES.len();
    for (size, png) in SIZES.iter().zip(&pngs) {
        let dimension = if *size >= 256 { 0 } else { *size as u8 };
        out.push(dimension);
        out.push(dimension);
        out.push(0); // palette colours
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // colour planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += png.len();
    }
    for png in &pngs {
        out.extend_from_slice(png);
    }

    std::fs::write("packaging/rad-paint.ico", out)?;
    println!("wrote packaging/rad-paint.ico ({} bytes)", offset);
    Ok(())
}
