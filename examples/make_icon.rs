//! Draws the Groove Pomodoro icon and writes every size the desktop app and the web build use.
//!
//! The design: a timer arc that is also a record (with its label in the middle), and a leaf
//! in the gap at the top for the tomato. Two colors, flat, on a squircle.
//!
//! Run with `cargo run --example make_icon`.

use std::f32::consts::TAU;
use std::io::Cursor;

use image::{ImageFormat, Rgba, RgbaImage};

type Color = [f32; 3];

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

// Same palette as `src/theme.rs`.
const DEEP_ORANGE: Color = rgb(0xEE, 0x62, 0x00);
const CREAM: Color = rgb(0xF7, 0xD7, 0x94);

const CENTER: [f32; 2] = [0.5, 0.53];
const ARC_RADIUS: f32 = 0.255;
const ARC_WIDTH: f32 = 0.085;
/// The arc starts at 3 o'clock and goes clockwise almost all the way round, leaving the
/// opening of a "G" at the top right. Angles are clockwise from 12 o'clock.
const ARC_START: f32 = TAU / 4.0;
const ARC_SWEEP: f32 = TAU - 1.1;

/// Signed distance to a circle.
fn circle(p: [f32; 2], c: [f32; 2], r: f32) -> f32 {
    (p[0] - c[0]).hypot(p[1] - c[1]) - r
}

/// Approximate signed distance to a squircle (superellipse) of half size `h`.
fn squircle(p: [f32; 2], c: [f32; 2], h: f32) -> f32 {
    const N: f32 = 5.0;
    let x = ((p[0] - c[0]) / h).abs();
    let y = ((p[1] - c[1]) / h).abs();
    (x.powf(N) + y.powf(N)).powf(1.0 / N).mul_add(h, -h)
}

/// Signed distance to a thick arc with round caps, going clockwise around `c` from `start`
/// for `sweep` radians (angles measured clockwise from 12 o'clock).
fn arc(p: [f32; 2], c: [f32; 2], r: f32, width: f32, start: f32, sweep: f32) -> f32 {
    let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
    let angle = (dx.atan2(-dy) - start).rem_euclid(TAU);
    if angle <= sweep {
        return (dx.hypot(dy) - r).abs() - width / 2.0;
    }
    let cap = |a: f32| circle(p, [c[0] + r * a.sin(), c[1] - r * a.cos()], width / 2.0);
    cap(start).min(cap(start + sweep))
}

/// Signed distance to a line segment from `a` to `b` with round ends, `width` thick.
fn segment(p: [f32; 2], a: [f32; 2], b: [f32; 2], width: f32) -> f32 {
    let to_p = [p[0] - a[0], p[1] - a[1]];
    let dir = [b[0] - a[0], b[1] - a[1]];
    // How far along the segment the closest point is, from 0 (at `a`) to 1 (at `b`).
    let t = ((to_p[0] * dir[0] + to_p[1] * dir[1]) / (dir[0] * dir[0] + dir[1] * dir[1]))
        .clamp(0.0, 1.0);
    (to_p[0] - dir[0] * t).hypot(to_p[1] - dir[1] * t) - width / 2.0
}

/// Signed distance to a pointed leaf (two intersecting circles) from `base` towards `angle`
/// (clockwise from 12 o'clock), `len` long and `width` wide.
fn leaf(p: [f32; 2], base: [f32; 2], angle: f32, len: f32, width: f32) -> f32 {
    let dir = [angle.sin(), -angle.cos()];
    let normal = [-dir[1], dir[0]];
    let mid = [base[0] + dir[0] * len / 2.0, base[1] + dir[1] * len / 2.0];
    // Circles through both tips whose overlap is `width` wide.
    let offset = (len * len - width * width) / (4.0 * width);
    let radius = offset + width / 2.0;
    let side = |s: f32| {
        circle(
            p,
            [
                mid[0] + s * normal[0] * offset,
                mid[1] + s * normal[1] * offset,
            ],
            radius,
        )
    };
    side(1.0).max(side(-1.0))
}

/// Content of the icon in a unit square: (distance, color) layers, painted in order.
fn layers(p: [f32; 2]) -> [(f32, Color); 6] {
    let top = [CENTER[0], CENTER[1] - ARC_RADIUS];
    let right = [CENTER[0] + ARC_RADIUS, CENTER[1]];
    [
        // The timer, which is also the record and a "G".
        (
            arc(p, CENTER, ARC_RADIUS, ARC_WIDTH, ARC_START, ARC_SWEEP),
            CREAM,
        ),
        // The G's bar, from 3 o'clock towards the label.
        (
            segment(p, right, [CENTER[0] + 0.175, CENTER[1]], ARC_WIDTH),
            CREAM,
        ),
        // Two leaves on top: the tomato.
        (leaf(p, top, 0.75, 0.2, 0.085), CREAM),
        (leaf(p, top, -0.75, 0.16, 0.075), CREAM),
        // Record label and spindle hole.
        (circle(p, CENTER, 0.09), CREAM),
        (circle(p, CENTER, 0.024), DEEP_ORANGE),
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
            let bg = squircle(p, [0.5, 0.5], 0.45);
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

    // Microsoft Store package (MSIX): the logos the manifest names, at 100 % and 200 % scale,
    // plus the exact sizes the taskbar and Start use (`altform-unplated`: drawn without a tile
    // behind them, so the squircle shows as is).
    let store = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("packaging/windows/Assets");
    std::fs::create_dir_all(&store)?;
    for (name, size) in [
        ("Square150x150Logo", 150),
        ("Square44x44Logo", 44),
        ("StoreLogo", 50),
    ] {
        render(size, false).save(store.join(format!("{name}.scale-100.png")))?;
        render(size * 2, false).save(store.join(format!("{name}.scale-200.png")))?;
    }
    for size in [16, 24, 32, 48, 256] {
        let icon = render(size, false);
        icon.save(store.join(format!("Square44x44Logo.targetsize-{size}.png")))?;
        icon.save(store.join(format!(
            "Square44x44Logo.targetsize-{size}_altform-unplated.png"
        )))?;
    }
    println!("Store logos written to {}", store.display());

    Ok(())
}
