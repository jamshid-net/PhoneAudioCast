//! The logo, drawn in code so it is crisp at every size and can change colour
//! in the tray: a phone casting sound. `cargo run --example logo` exports it.

/// Top-left and bottom-right colour of the background.
pub type Colors = [[u8; 3]; 2];

pub const GREY: Colors = [[0x7A, 0x7F, 0x87], [0x5F, 0x64, 0x6C]];
pub const BLUE: Colors = [[0x2F, 0x6B, 0xF0], [0x1A, 0x55, 0xD6]];
pub const GREEN: Colors = [[0x22, 0xA5, 0x55], [0x12, 0x86, 0x42]];
pub const ORANGE: Colors = [[0xF0, 0x8C, 0x1A], [0xD9, 0x6B, 0x06]];

type Point = (f32, f32);

fn rounded_rect(p: Point, center: Point, half: Point, radius: f32) -> f32 {
    let q = ((p.0 - center.0).abs() - half.0 + radius, (p.1 - center.1).abs() - half.1 + radius);
    q.0.max(0.0).hypot(q.1.max(0.0)) + q.0.max(q.1).min(0.0) - radius
}

/// An arc around `center` that opens to the right, 50 degrees up and down.
fn arc(p: Point, center: Point, radius: f32) -> f32 {
    const HALF_ANGLE: f32 = 50.0 * std::f32::consts::PI / 180.0;
    let (dx, dy) = (p.0 - center.0, (p.1 - center.1).abs());
    if dy.atan2(dx) <= HALF_ANGLE {
        (dx.hypot(dy) - radius).abs()
    } else {
        (dx - radius * HALF_ANGLE.cos()).hypot(dy - radius * HALF_ANGLE.sin())
    }
}

/// A play triangle pointing right.
fn triangle(p: Point, center: Point, size: f32) -> f32 {
    let (dx, dy) = (p.0 - center.0, (p.1 - center.1).abs());
    (-dx - size * 0.5).max(dx * 0.5 + dy * 0.866 - size * 0.5)
}

/// Premultiplied-free RGBA of the pixel at `p`; `px` is the size of a pixel.
fn shade(p: Point, px: f32, colors: &Colors) -> [u8; 4] {
    let coverage = |distance: f32| (0.5 - distance / px).clamp(0.0, 1.0);
    let small = px > 1.0 / 28.0;
    let background = coverage(rounded_rect(p, (0.5, 0.5), (0.5, 0.5), 0.23));
    let phone = coverage(rounded_rect(p, (0.305, 0.5), (0.135, 0.27), 0.055));
    let cut = if small { 0.0 } else { coverage(triangle(p, (0.292, 0.5), 0.085)) };
    let half_stroke = if small { 0.046 } else { 0.036 };
    let waves = arc(p, (0.40, 0.5), 0.205).min(arc(p, (0.40, 0.5), 0.375)) - half_stroke;
    let white = (phone * (1.0 - cut)).max(coverage(waves));
    let t = ((p.0 + p.1) * 0.5).clamp(0.0, 1.0);
    let channel = |i: usize| {
        let base = colors[0][i] as f32 * (1.0 - t) + colors[1][i] as f32 * t;
        (base + (255.0 - base) * white).round() as u8
    };
    [channel(0), channel(1), channel(2), (background * 255.0).round() as u8]
}

/// A 32-bit icon image in resource format (`BITMAPINFOHEADER`, bottom-up BGRA
/// pixels, AND mask): what `CreateIconFromResourceEx` and `.ico` files expect.
pub fn image(size: u32, colors: &Colors) -> Vec<u8> {
    let mask_len = size.div_ceil(32) * 4 * size;
    let mut out = Vec::with_capacity((40 + size * size * 4 + mask_len) as usize);
    out.extend(40u32.to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend((size * 2).to_le_bytes()); // colour + mask
    out.extend(1u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend([0; 24]);
    let px = 1.0 / size as f32;
    for y in (0..size).rev() {
        for x in 0..size {
            let [r, g, b, a] = shade(((x as f32 + 0.5) * px, (y as f32 + 0.5) * px), px, colors);
            out.extend([b, g, r, a]);
        }
    }
    out.resize(out.len() + mask_len as usize, 0);
    out
}
