//! A retained compositor for already-painted browser layers. No network or file I/O.
#![forbid(unsafe_code)]
mod color;
mod gpu;
mod model;
mod plan;
mod program;
mod scroll;
mod tile;
pub use color::{Frame, pq_decode, pq_encode};
use glam::{Affine2, Vec2, Vec3, Vec4};
pub use gpu::Gpu;
pub use model::*;
pub use plan::{Hit, Plan};
pub use scroll::*;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};
pub use tile::{Damage, Tiles};
pub use wgpu;
pub type Result<T> = std::result::Result<T, String>;
fn fail<T>(s: &str) -> Result<T> {
    Err(s.to_string())
}
fn dimensions(w: u32, h: u32) -> Result<usize> {
    if w == 0 || h == 0 || w > 16384 || h > 16384 || w as u64 * h as u64 > 16_777_216 {
        return fail("outside surface budget");
    }
    Ok((w * h) as usize)
}
fn bounded(p: Vec2) -> bool {
    p.is_finite() && p.abs().max_element() <= 16_000_000.
}
fn translation(p: Vec2) -> Affine2 {
    Affine2::from_translation(p)
}
fn opacity() -> f32 {
    1.
}

/// Fast path for a fixed, unscaled viewport over a painted canvas. Both
/// surfaces are premultiplied sRGB. Avoid two extra float textures per tab.
pub fn present_sdr(view: [u32; 2], surface: &mut [u8], background: [u8; 4]) -> Result<()> {
    let n = u64::from(view[0]) * u64::from(view[1]);
    if n == 0 || n > 10_000_000 || surface.len() != n as usize * 4 {
        return Err("Invalid viewport surface".into());
    }
    for px in surface.as_chunks_mut::<4>().0 {
        if px[3] == 255 {
            continue;
        }
        let inv = 255 - u16::from(px[3]);
        for i in 0..4 {
            px[i] = px[i].saturating_add(((u16::from(background[i]) * inv + 127) / 255) as u8);
        }
    }
    Ok(())
}
