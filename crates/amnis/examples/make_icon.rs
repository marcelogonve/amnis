//! Draws the application icon.
//!
//! The icon is three waves, for the river Amnis is named after, on a rounded
//! square. It is described here in code so that it can be regenerated at any
//! size without a design tool:
//!
//! ```text
//! cargo run --release -p amnis --example make_icon
//! ```
//!
//! This writes the images under `crates/amnis/assets/icon`.

use std::path::PathBuf;

use image::{Rgba, RgbaImage};

/// The icon is designed on a canvas of this many units, whatever its size.
const CANVAS: f32 = 1024.0;
/// Distance from the canvas edge to the rounded square, as macOS expects.
const MARGIN: f32 = 100.0;
const CORNER: f32 = 185.0;

const TOP: [f32; 3] = [0x4F as f32, 0x8D as f32, 0xF7 as f32];
const BOTTOM: [f32; 3] = [0x23 as f32, 0x5A as f32, 0xDB as f32];

/// Vertical centre of each wave.
const WAVES: [f32; 3] = [382.0, 512.0, 642.0];
const WAVE_HALF_LENGTH: f32 = 215.0;
const WAVE_HEIGHT: f32 = 36.0;
const WAVE_THICKNESS: f32 = 62.0;
/// Straight pieces each wave is approximated with.
const SEGMENTS: usize = 48;

fn main() {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/icon");
    std::fs::create_dir_all(&folder).expect("icon folder");
    for size in [1024, 256] {
        let path = folder.join(format!("icon-{size}.png"));
        draw(size).save(&path).expect("icon image");
        println!("wrote {}", path.display());
    }
}

fn draw(size: u32) -> RgbaImage {
    let scale = CANVAS / size as f32;
    let waves: Vec<Vec<(f32, f32)>> = WAVES.iter().map(|centre| wave(*centre)).collect();
    RgbaImage::from_fn(size, size, |x, y| {
        // Each pixel is the average of a grid of samples, which smooths edges.
        const GRID: u32 = 4;
        let mut sum = [0.0_f32; 4];
        for sample_y in 0..GRID {
            for sample_x in 0..GRID {
                let point = (
                    (x as f32 + (sample_x as f32 + 0.5) / GRID as f32) * scale,
                    (y as f32 + (sample_y as f32 + 0.5) / GRID as f32) * scale,
                );
                if let Some(colour) = sample(point, &waves) {
                    for (total, channel) in sum.iter_mut().zip(colour) {
                        *total += channel;
                    }
                    sum[3] += 1.0;
                }
            }
        }
        let covered = sum[3];
        if covered == 0.0 {
            return Rgba([0, 0, 0, 0]);
        }
        Rgba([
            (sum[0] / covered).round() as u8,
            (sum[1] / covered).round() as u8,
            (sum[2] / covered).round() as u8,
            (covered / (GRID * GRID) as f32 * 255.0).round() as u8,
        ])
    })
}

/// The colour of the icon at `point`, or `None` outside its shape.
fn sample(point: (f32, f32), waves: &[Vec<(f32, f32)>]) -> Option<[f32; 3]> {
    if !inside_rounded_square(point) {
        return None;
    }
    let on_wave = waves
        .iter()
        .any(|wave| distance_to_polyline(point, wave) <= WAVE_THICKNESS / 2.0);
    if on_wave {
        return Some([255.0, 255.0, 255.0]);
    }
    let t = ((point.1 - MARGIN) / (CANVAS - 2.0 * MARGIN)).clamp(0.0, 1.0);
    Some([
        TOP[0] + (BOTTOM[0] - TOP[0]) * t,
        TOP[1] + (BOTTOM[1] - TOP[1]) * t,
        TOP[2] + (BOTTOM[2] - TOP[2]) * t,
    ])
}

fn inside_rounded_square((x, y): (f32, f32)) -> bool {
    let half = CANVAS / 2.0 - MARGIN;
    let dx = (x - CANVAS / 2.0).abs() - (half - CORNER);
    let dy = (y - CANVAS / 2.0).abs() - (half - CORNER);
    if dx <= 0.0 || dy <= 0.0 {
        dx <= CORNER && dy <= CORNER
    } else {
        dx.hypot(dy) <= CORNER
    }
}

/// One period of a sine curve centred on the canvas at height `centre`.
fn wave(centre: f32) -> Vec<(f32, f32)> {
    (0..=SEGMENTS)
        .map(|step| {
            let t = step as f32 / SEGMENTS as f32;
            let x = CANVAS / 2.0 - WAVE_HALF_LENGTH + 2.0 * WAVE_HALF_LENGTH * t;
            let y = centre - WAVE_HEIGHT * (t * std::f32::consts::TAU).sin();
            (x, y)
        })
        .collect()
}

fn distance_to_polyline(point: (f32, f32), line: &[(f32, f32)]) -> f32 {
    line.windows(2)
        .map(|pair| distance_to_segment(point, pair[0], pair[1]))
        .fold(f32::INFINITY, f32::min)
}

fn distance_to_segment((px, py): (f32, f32), (ax, ay): (f32, f32), (bx, by): (f32, f32)) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let length_squared = dx * dx + dy * dy;
    let t = if length_squared == 0.0 {
        0.0
    } else {
        (((px - ax) * dx + (py - ay) * dy) / length_squared).clamp(0.0, 1.0)
    };
    (px - (ax + t * dx)).hypot(py - (ay + t * dy))
}
