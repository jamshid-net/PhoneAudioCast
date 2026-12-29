//! Writes `assets/app.ico`. Run it after changing `src/icon.rs`.

#[allow(dead_code)]
#[path = "../src/icon.rs"]
mod icon;

const BRAND: icon::Colors = [[0x25, 0x4B, 0xE8], [0x0E, 0xA5, 0xC9]];

fn ico(colors: &icon::Colors) -> Vec<u8> {
    let sizes = [16u32, 20, 24, 32, 40, 48, 64, 256];
    let mut out = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut offset = 6 + 16 * sizes.len() as u32;
    let images: Vec<_> = sizes.iter().map(|&s| icon::image(s, colors)).collect();
    for (size, image) in sizes.iter().zip(&images) {
        let edge = if *size == 256 { 0 } else { *size as u8 };
        out.extend([edge, edge, 0, 0, 1, 0, 32, 0]);
        out.extend((image.len() as u32).to_le_bytes());
        out.extend(offset.to_le_bytes());
        offset += image.len() as u32;
    }
    out.extend(images.concat());
    out
}

fn main() -> std::io::Result<()> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("app.ico"), ico(&BRAND))?;
    // With an argument also export the tray colours, to look at them.
    if let Some(preview) = std::env::args().nth(1) {
        for (name, colors) in
            [("grey", icon::GREY), ("blue", icon::BLUE), ("green", icon::GREEN), ("orange", icon::ORANGE)]
        {
            std::fs::write(std::path::Path::new(&preview).join(format!("{name}.ico")), ico(&colors))?;
        }
    }
    Ok(())
}
