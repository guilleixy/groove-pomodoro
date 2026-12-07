//! Draws the Groove Pomodoro icon (a vinyl record that is also a tomato) and writes every
//! size the desktop app and the web build use.
//!
//! Run with `cargo run --example make_icon`.

use std::io::Cursor;

use image::{ImageFormat, Rgba, RgbaImage};

type Color = [f32; 3];

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

// Same palette as `src/theme.rs`.
const DEEP_ORANGE: Color = rgb(0xEE, 0x62, 0x00);
const ORANGE: Color = rgb(0xFF, 0x9A, 0x00);
const CREAM: Color = rgb(0xF7, 0xD7, 0x94);
const INK: Color = rgb(0x3B, 0x1A, 0x05);
const GROOVE: Color = rgb(0x5C, 0x2D, 0x0E);

/// Signed distance to a circle.
fn circle(p: [f32; 2], c: [f32; 2], r: f32) -> f32 {
    (p[0] - c[0]).hypot(p[1] - c[1]) - r
}

/// Signed distance to a thin ring.
fn ring(p: [f32; 2], c: [f32; 2], r: f32, width: f32) -> f32 {
    circle(p, c, r).abs() - width / 2.0
}

/// Signed distance to a rounded box centered at `c` with half size `h` and corner radius `r`.
fn rounded_box(p: [f32; 2], c: [f32; 2], h: [f32; 2], r: f32) -> f32 {
    let qx = (p[0] - c[0]).abs() - h[0] + r;
    let qy = (p[1] - c[1]).abs() - h[1] + r;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

/// Approximate signed distance to a rotated ellipse (good enough for a leaf).
fn ellipse(p: [f32; 2], c: [f32; 2], axes: [f32; 2], angle: f32) -> f32 {
    let (sin, cos) = angle.sin_cos();
    let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
    let (x, y) = (dx * cos + dy * sin, -dx * sin + dy * cos);
    ((x / axes[0]).hypot(y / axes[1]) - 1.0) * axes[0].min(axes[1])
}

/// Content of the icon in a unit square: (distance, color) layers, painted in order.
fn layers(p: [f32; 2]) -> [(f32, Color); 9] {
    let record = [0.5, 0.55];
    [
        // Stem and two leaves: the tomato's calyx, sitting on top of the record.
        (rounded_box(p, [0.5, 0.17], [0.018, 0.06], 0.018), CREAM),
        (ellipse(p, [0.405, 0.215], [0.1, 0.034], 0.38), CREAM),
        (ellipse(p, [0.595, 0.215], [0.1, 0.034], -0.38), CREAM),
        // The record and its grooves.
        (circle(p, record, 0.33), INK),
        (ring(p, record, 0.29, 0.008), GROOVE),
        (ring(p, record, 0.25, 0.008), GROOVE),
        (ring(p, record, 0.21, 0.008), GROOVE),
        // Label and spindle hole.
        (circle(p, record, 0.125), ORANGE),
        (circle(p, record, 0.02), CREAM),
    ]
}

/// `full_bleed`: square background with the art inside the safe zone (maskable / iOS icons).
fn render(size: u32, full_bleed: bool) -> RgbaImage {
    let px = 1.0 / size as f32;
    // Anti-aliased coverage of a shape from its signed distance.
    let coverage = |d: f32, px: f32| (0.5 - d / px).clamp(0.0, 1.0);
    let lerp = |a: Color, b: Color, t: f32| {
        [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
        ]
    };

    RgbaImage::from_fn(size, size, |x, y| {
        let p = [(x as f32 + 0.5) * px, (y as f32 + 0.5) * px];

        let (alpha, scale) = if full_bleed {
            (1.0, 0.8)
        } else {
            let bg = rounded_box(p, [0.5, 0.5], [0.45, 0.45], 0.2);
            (coverage(bg, px), 1.0)
        };
        // Shrink the art around the center by `scale`.
        let q = [0.5 + (p[0] - 0.5) / scale, 0.5 + (p[1] - 0.5) / scale];
        let qpx = px / scale;

        let mut color = DEEP_ORANGE;
        for (d, c) in layers(q) {
            color = lerp(color, c, coverage(d, qpx));
        }
        let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        Rgba([
            to_u8(color[0]),
            to_u8(color[1]),
            to_u8(color[2]),
            to_u8(alpha),
        ])
    })
}

fn png_bytes(img: &RgbaImage) -> image::ImageResult<Vec<u8>> {
    let mut bytes = Vec::new();
    img.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)?;
    Ok(bytes)
}

/// A `.ico` holding one PNG per size (supported since Windows Vista and by every browser).
fn ico(sizes: &[u32]) -> image::ImageResult<Vec<u8>> {
    let pngs = sizes
        .iter()
        .map(|&s| png_bytes(&render(s, false)))
        .collect::<Result<Vec<_>, _>>()?;

    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // type: icon
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&size, png) in sizes.iter().zip(&pngs) {
        let dim = if size >= 256 { 0 } else { size as u8 }; // 0 means 256
        out.extend_from_slice(&[dim, dim, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes()); // color planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for png in pngs {
        out.extend_from_slice(&png);
    }
    Ok(out)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");

    render(1024, false).save(assets.join("icon-1024.png"))?;
    render(256, false).save(assets.join("icon-256.png"))?;
    render(512, true).save(assets.join("maskable_icon_x512.png"))?;
    render(192, true).save(assets.join("icon_ios_touch_192.png"))?;
    std::fs::write(assets.join("favicon.ico"), ico(&[16, 32, 48, 256])?)?;

    println!("Icons written to {}", assets.display());
    Ok(())
}
