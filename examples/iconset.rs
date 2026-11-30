//! Write the macOS `.iconset` that `packaging/make-app.sh` turns into an .icns.
//!
//!     cargo run --example iconset
//!
//! The mark comes from `app_icon_at`, so the window icon, the Windows .ico and
//! the macOS .icns are one drawing.

use rad_paint::app_icon_at;

const SIZES: [(u32, &str); 10] = [
    (16, "icon_16x16.png"),
    (32, "icon_16x16@2x.png"),
    (32, "icon_32x32.png"),
    (64, "icon_32x32@2x.png"),
    (128, "icon_128x128.png"),
    (256, "icon_128x128@2x.png"),
    (256, "icon_256x256.png"),
    (512, "icon_256x256@2x.png"),
    (512, "icon_512x512.png"),
    (1024, "icon_512x512@2x.png"),
];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::path::Path::new("target/RadPaint.iconset");
    std::fs::create_dir_all(dir)?;
    for (size, name) in SIZES {
        let icon = app_icon_at(size);
        let image = image::RgbaImage::from_raw(size, size, icon.rgba)
            .ok_or("icon buffer does not match its size")?;
        image.save(dir.join(name))?;
    }
    println!("wrote {}", dir.display());
    Ok(())
}
