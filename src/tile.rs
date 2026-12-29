//! Retain a screen tile until its exact, visible ordered draw list changes.
//! No hashes, so a collision cannot suppress an update.
use super::*;
use plan::{Draw, Source};
const SIDE: u32 = 128;
#[derive(Debug, Serialize, Default, Clone)]
pub struct Damage {
    pub total: u32,
    pub redrawn: u32,
    pub reused: u32,
    pub culled: u32,
    pub rects: Vec<[u32; 4]>,
}
#[derive(Default)]
pub struct Tiles {
    old: Option<Plan>,
    lists: Vec<Vec<usize>>,
    pixels: Vec<Vec4>,
    last: Damage,
}
impl Tiles {
    pub fn damage(&self) -> &Damage {
        &self.last
    }
    pub fn reset(&mut self) {
        *self = Self::default()
    }
    pub fn update(&mut self, p: &Plan) -> Result<&Damage> {
        let [w, h] = p.size;
        let cols = w.div_ceil(SIDE);
        let rows = h.div_ceil(SIDE);
        let count = cols * rows;
        let mut lists = vec![vec![]; count as usize];
        let mut refs = 0usize;
        let mut damage = Damage {
            total: count,
            ..Default::default()
        };
        let bounds = |i: u32| {
            let x = i % cols * SIDE;
            let y = i / cols * SIDE;
            [x, y, SIDE.min(w - x), SIDE.min(h - y)]
        };
        for (index, d) in p.draws.iter().enumerate() {
            for y in (d.lo.y.max(0.) as u32 / SIDE)..(d.hi.y.ceil() as u32).div_ceil(SIDE).min(rows)
            {
                for x in
                    (d.lo.x.max(0.) as u32 / SIDE)..(d.hi.x.ceil() as u32).div_ceil(SIDE).min(cols)
                {
                    let i = y * cols + x;
                    let [l, t, a, b] = bounds(i);
                    let tile = &mut lists[i as usize];
                    if !tile.is_empty()
                        && d.covers(
                            Vec2::new(l as f32 + 0.5, t as f32 + 0.5),
                            Vec2::new((l + a) as f32 - 0.5, (t + b) as f32 - 0.5),
                        )
                    {
                        damage.culled += tile.len() as u32;
                        tile.clear()
                    }
                    tile.push(index);
                    refs += 1;
                    if refs > 2_000_000 {
                        return fail("tile reference budget exceeded");
                    }
                }
            }
        }
        let previous = self
            .old
            .as_ref()
            .filter(|v| v.size == p.size && v.linear == p.linear && v.clear == p.clear);
        let mut work = 0u64;
        for (i, list) in lists.iter().enumerate() {
            let same = previous.is_some_and(|old| {
                self.lists[i].len() == list.len()
                    && self.lists[i]
                        .iter()
                        .zip(list)
                        .all(|(&a, &b)| old.draws[a] == p.draws[b])
            });
            if !same {
                let r = bounds(i as u32);
                let mut todo = vec![];
                for &j in list {
                    todo.push(&p.draws[j])
                }
                while let Some(d) = todo.pop() {
                    if !overlap(d, r) {
                        continue;
                    }
                    work += (d.hi.x - d.lo.x).ceil().min(r[2] as f32) as u64
                        * (d.hi.y - d.lo.y).ceil().min(r[3] as f32) as u64;
                    if let Source::Group(children) = &d.source {
                        todo.extend(children)
                    }
                    if work > 600_000_000 {
                        return fail("CPU overdraw budget exceeded");
                    }
                }
                damage.rects.push(r);
            }
        }
        self.pixels.resize((w * h) as usize, Vec4::ZERO);
        for &r in &damage.rects {
            let [x, y, a, b] = r;
            let i = (y / SIDE * cols + x / SIDE) as usize;
            let mut tile = vec![p.clear; (a * b) as usize];
            for &index in &lists[i] {
                draw(&p.draws[index], r, &mut tile, p.linear)
            }
            for (j, row) in tile.chunks_exact(a as usize).enumerate() {
                let start = (y as usize + j) * w as usize + x as usize;
                self.pixels[start..start + row.len()].copy_from_slice(row)
            }
        }
        damage.redrawn = damage.rects.len() as u32;
        damage.reused = count - damage.redrawn;
        self.old = Some(p.clone());
        self.lists = lists;
        self.last = damage;
        Ok(&self.last)
    }
    /// Premultiplied working pixels, encoded sRGB for SDR plans and linear for HDR.
    pub fn working_pixels(&self) -> &[Vec4] {
        &self.pixels
    }
    pub fn snapshot(&self) -> Result<Frame> {
        let p = self.old.as_ref().ok_or("no frame has been composited")?;
        Ok(Frame {
            width: p.size[0],
            height: p.size[1],
            pixels: self.pixels.clone(),
        }
        .finish(p.linear))
    }
    pub fn render(&mut self, p: &Plan) -> Result<Frame> {
        self.update(p)?;
        self.snapshot()
    }
}
fn overlap(d: &Draw, [x, y, w, h]: [u32; 4]) -> bool {
    d.hi.x > x as f32 && d.hi.y > y as f32 && d.lo.x < ((x + w) as f32) && d.lo.y < ((y + h) as f32)
}
fn sample(image: &Frame, uv: Vec2, linear: bool) -> Vec4 {
    let (w, h) = (image.width, image.height);
    let size = Vec2::new(w as f32, h as f32);
    let t = (uv * size - Vec2::splat(0.5)).clamp(Vec2::ZERO, size - Vec2::ONE);
    let x = t.x as u32;
    let y = t.y as u32;
    let f = t - t.floor();
    let pixel = |x: u32, y: u32| {
        let p = image.pixels[(y * w + x) as usize];
        if linear { p } else { color::convert(p, true) }
    };
    let row = |y: u32| {
        let a = pixel(x, y);
        if f.x < 1e-5 {
            a
        } else {
            a.lerp(pixel((x + 1).min(w - 1), y), f.x)
        }
    };
    let top = row(y);
    if f.y < 1e-5 {
        top
    } else {
        top.lerp(row((y + 1).min(h - 1)), f.y)
    }
}
fn draw(d: &Draw, r: [u32; 4], buffer: &mut [Vec4], linear: bool) {
    if !overlap(d, r) {
        return;
    }
    if let Source::Group(children) = &d.source {
        let mut layer = vec![Vec4::ZERO; buffer.len()];
        for child in children {
            draw(child, r, &mut layer, linear)
        }
        for (dst, src) in buffer.iter_mut().zip(layer) {
            let v = src * d.color;
            *dst = v + *dst * (1. - v.w)
        }
        return;
    }
    let [x, y, w, h] = r;
    // Convex scan conversion with top-left coverage at pixel centers.
    for row in y.max(d.lo.y as u32)..(y + h).min(d.hi.y.ceil() as u32) {
        let py = row as f32 + 0.5;
        let (mut min, mut max) = (f32::INFINITY, f32::NEG_INFINITY);
        let mut a = d.poly[d.poly.len() - 1];
        for &b in &d.poly {
            if (a.y <= py) != (b.y <= py) {
                let hit = a.x + (b.x - a.x) * ((py - a.y) / (b.y - a.y));
                min = min.min(hit);
                max = max.max(hit);
            }
            a = b;
        }
        let left = x.max((min - 0.5).ceil() as u32);
        let right = (x + w).min((max - 0.5).ceil() as u32);
        if left >= right {
            continue;
        }
        let i = ((row - y) * w + left - x) as usize;
        let slice = &mut buffer[i..i + (right - left) as usize];
        if let Source::Image(im) = &d.source {
            for (j, dst) in slice.iter_mut().enumerate() {
                let uv =
                    d.uv.transform_point2(Vec2::new(left as f32 + j as f32 + 0.5, py));
                let [l, t, r, b] = d.limits;
                let v = sample(
                    &im.frame,
                    uv.clamp(Vec2::new(l, t), Vec2::new(r, b)),
                    linear,
                ) * d.color;
                *dst = v + *dst * (1. - v.w)
            }
        } else if d.color.w == 1. {
            slice.fill(d.color)
        } else {
            for dst in slice {
                *dst = d.color + *dst * (1. - d.color.w)
            }
        }
    }
}

impl Tiles {
    pub fn render_ss(&mut self, p: &Plan, ss: u32) -> Result<Frame> {
        if ss == 1 {
            return self.render(p);
        }
        let scaled = p.sampled(ss)?;
        self.update(&scaled)?;
        Ok(Frame {
            width: scaled.size[0],
            height: scaled.size[1],
            pixels: self.pixels.clone(),
        }
        .resolve(ss)
        .finish(p.linear))
    }
}
