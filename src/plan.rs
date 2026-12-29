//! Resolve the scroll and transform trees together. Drawing and hit testing
//! share exactly the same convex clips and stable stacking order.
use super::*;
#[derive(Clone, PartialEq)]
pub(crate) enum Source {
    Solid,
    Image(Arc<model::Image>),
    Group(Vec<Draw>),
}
#[derive(Clone, PartialEq)]
pub(crate) struct Draw {
    pub poly: Vec<Vec2>,
    pub lo: Vec2,
    pub hi: Vec2,
    pub uv: Affine2,
    pub limits: [f32; 4],
    pub color: Vec4,
    pub source: Source,
}
#[derive(Clone, Debug)]
pub(crate) struct Thumb {
    pub axis: usize,
    pub ratio: f32,
}
#[derive(Clone)]
struct Region {
    poly: Vec<Vec2>,
    inv: Affine2,
    id: String,
    port: String,
    thumb: Option<Thumb>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Hit {
    pub id: String,
    pub port: String,
    pub local: [f32; 2],
    #[serde(skip)]
    pub(crate) thumb: Option<Thumb>,
}
#[derive(Clone)]
pub struct Plan {
    pub(crate) size: [u32; 2],
    pub(crate) linear: bool,
    pub(crate) clear: Vec4,
    pub(crate) draws: Vec<Draw>,
    regions: Vec<Region>,
    pub(crate) views: BTreeMap<String, Affine2>,
    pub(crate) zoom: f32,
    pub(crate) epoch: u64,
}
impl Plan {
    pub fn size(&self) -> [u32; 2] {
        self.size
    }
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
    pub fn linear(&self) -> bool {
        self.linear
    }
    pub fn visible_draws(&self) -> usize {
        self.draws.len()
    }
    pub(crate) fn thumb(&self, port: &str, axis: usize) -> Option<Thumb> {
        self.regions
            .iter()
            .filter(|r| r.port == port)
            .filter_map(|r| r.thumb.as_ref())
            .find(|t| t.axis == axis)
            .cloned()
    }
    pub fn hit(&self, xy: [f32; 2]) -> Option<Hit> {
        let p = Vec2::from(xy);
        let [w, h] = self.size;
        if !p.is_finite() || p.min_element() < 0. || p.x >= w as f32 || p.y >= h as f32 {
            return None;
        }
        for r in self.regions.iter().rev() {
            if inside(&r.poly, p) {
                return Some(Hit {
                    id: r.id.clone(),
                    port: r.port.clone(),
                    local: r.inv.transform_point2(p).into(),
                    thumb: r.thumb.clone(),
                });
            }
        }
        Some(Hit {
            id: "root".into(),
            port: "root".into(),
            local: (p / self.zoom).into(),
            thumb: None,
        })
    }
}
fn inside(poly: &[Vec2], p: Vec2) -> bool {
    let mut a = poly[poly.len() - 1];
    for &b in poly {
        let edge = b - a;
        let d = edge.perp_dot(p - a);
        if d < 0. || d == 0. && (edge.y > 0. || edge.y == 0. && edge.x < 0.) {
            return false;
        }
        a = b
    }
    true
}
fn rect(m: Affine2, size: Vec2, radius: f32) -> Vec<Vec2> {
    let mut p = Vec::with_capacity(4);
    let r = radius.min(size.min_element() * 0.5);
    if r <= 0. {
        p.extend([
            Vec2::ZERO,
            Vec2::new(size.x, 0.),
            size,
            Vec2::new(0., size.y),
        ])
    } else {
        use std::f32::consts::FRAC_PI_2;
        let steps = (r.sqrt() * 1.5).ceil().clamp(3., 24.) as usize;
        for (j, c) in [
            Vec2::new(r, r),
            Vec2::new(size.x - r, r),
            size - Vec2::splat(r),
            Vec2::new(r, size.y - r),
        ]
        .iter()
        .enumerate()
        {
            for i in 0..=steps {
                let angle = (j as f32 - 2. + i as f32 / steps as f32) * FRAC_PI_2;
                p.push(*c + Vec2::from_angle(angle) * r)
            }
        }
    }
    for v in &mut p {
        *v = m.transform_point2(*v)
    }
    if m.matrix2.determinant() < 0. {
        p.reverse()
    }
    p
}
fn clip(mut poly: Vec<Vec2>, mask: &[Vec2]) -> Vec<Vec2> {
    if mask.is_empty() {
        return vec![];
    }
    let mut a = mask[mask.len() - 1];
    for &b in mask {
        if poly.len() < 3 {
            return vec![];
        }
        let edge = b - a;
        let dist = |v: Vec2| edge.perp_dot(v - a);
        if poly.iter().any(|&v| dist(v) < 0.) {
            let mut result = Vec::with_capacity(poly.len() + 2);
            let mut u = poly[poly.len() - 1];
            let mut du = dist(u);
            for v in poly {
                let dv = dist(v);
                if (du < 0.) != (dv < 0.) {
                    result.push(u.lerp(v, du / (du - dv)))
                }
                if dv >= 0. {
                    result.push(v)
                }
                u = v;
                du = dv;
            }
            poly = result
        }
        a = b;
    }
    poly.dedup_by(|v, u| v.distance_squared(*u) < 1e-10);
    if poly.len() > 1 && poly[0].distance_squared(*poly.last().unwrap()) < 1e-10 {
        poly.pop();
    }
    if poly.len() < 3 {
        return vec![];
    }
    let area: f32 = poly[1..]
        .windows(2)
        .map(|pair| (pair[0] - poly[0]).perp_dot(pair[1] - poly[0]))
        .sum();
    if area < 1e-6 {
        return vec![];
    }
    poly
}
impl Draw {
    fn new(poly: Vec<Vec2>, uv: Affine2, color: Vec4, source: Source) -> Self {
        let (mut lo, mut hi) = (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY));
        for &v in &poly {
            lo = lo.min(v);
            hi = hi.max(v)
        }
        Self {
            poly,
            lo,
            hi,
            uv,
            limits: [0., 0., 1., 1.],
            color,
            source,
        }
    }
    pub fn covers(&self, lo: Vec2, hi: Vec2) -> bool {
        if self.color.w < 1.
            || !matches!(self.source, Source::Solid)
            || !self.lo.cmple(lo).all()
            || !self.hi.cmpge(hi).all()
        {
            return false;
        }
        [lo, Vec2::new(hi.x, lo.y), Vec2::new(lo.x, hi.y), hi]
            .iter()
            .all(|&p| inside(&self.poly, p))
    }
}
struct Builder<'a> {
    c: &'a Compositor,
    p: Plan,
    vertices: usize,
}
impl Builder<'_> {
    fn bars(&mut self, port: &str, m: Affine2, mask: &[Vec2], out: &mut Vec<Draw>) -> Result<()> {
        let spec = &self.c.doc.ports[port];
        if !spec.scroll.bars {
            return Ok(());
        }
        let size = self.c.visible(port);
        let max = self.c.limit(port);
        let offset = self.c.states[port].offset;
        for i in 0..2 {
            if max[i] <= 0. || size[i] < 25. || size[1 - i] < 10. {
                continue;
            }
            let track = size[i] - 8.;
            let len = (track * size[i] / (size[i] + max[i])).clamp(16., track - 1.);
            let ratio = max[i] / (track - len);
            let mut pos = Vec2::ZERO;
            pos[i] = 4. + offset[i] / ratio;
            pos[1 - i] = size[1 - i] - 8.;
            let mut dim = Vec2::splat(5.);
            dim[i] = len;
            let x = m * translation(pos);
            let poly = clip(rect(x, dim, 2.5), mask);
            if !poly.is_empty() {
                self.p.regions.push(Region {
                    poly: poly.clone(),
                    inv: x.inverse(),
                    id: format!("{port}::thumb{i}"),
                    port: port.into(),
                    thumb: Some(Thumb { axis: i, ratio }),
                });
                out.push(Draw::new(
                    poly,
                    Affine2::IDENTITY,
                    color::parse("#53617aa6", self.p.linear)?,
                    Source::Solid,
                ))
            }
        }
        Ok(())
    }
    fn layer(
        &mut self,
        l: &Layer,
        parent: Affine2,
        mask: &[Vec2],
        port: &str,
        direct: bool,
        out: &mut Vec<Draw>,
    ) -> Result<()> {
        let [x, y, w, h] = l.rect;
        let size = Vec2::new(w, h);
        let mut pos = Vec2::new(x, y);
        if direct && l.position != Position::Fixed {
            let off = self.c.states[port].offset;
            pos -= off;
            if l.position == Position::Sticky {
                let visible = self.c.visible(port);
                let content = visible + self.c.limit(port);
                for i in 0..2 {
                    if let Some(end) = l.inset[1 + i] {
                        pos[i] = pos[i].min(visible[i] - end - size[i])
                    }
                    if let Some(start) = l.inset[3 * (1 - i)] {
                        pos[i] = pos[i].max(start)
                    }
                    pos[i] = pos[i].min(content[i] - off[i] - size[i]).max(-off[i])
                }
            }
        }
        let origin = l.origin.map(Vec2::from).unwrap_or(size * 0.5);
        let mut extra = Affine2::IDENTITY;
        let mut alpha = l.opacity;
        if let Some(a) = &l.animation {
            // Keep enough precision to sample repeating animations on long-lived tabs.
            let elapsed = self.c.animation_elapsed(&l.id);
            let time = ((elapsed - f64::from(a.delay_ms)) / f64::from(a.duration_ms)).max(0.);
            let mut t = if self.c.reduced_motion() {
                1.
            } else if a.repeat {
                if a.alternate {
                    1. - (time % 2. - 1.).abs()
                } else {
                    time.fract()
                }
            } else {
                time.min(1.)
            } as f32;
            t = t * t * (3. - 2. * t);
            extra = Affine2::from_scale_angle_translation(
                Vec2::splat(1. + (a.scale - 1.) * t),
                a.rotate.to_radians() * t,
                Vec2::from(a.translate) * t,
            );
            alpha *= 1. + (a.opacity - 1.) * t;
        }
        let m = parent
            * translation(pos + origin)
            * Affine2::from_cols_array(&l.transform)
            * extra
            * translation(-origin);
        if !m.is_finite() || m.to_cols_array().iter().any(|v| v.abs() > 1e9) {
            return fail("transform overflow");
        }
        if m.matrix2.determinant().abs() < 1e-9 {
            return Ok(());
        }
        let inv = m.inverse();
        if !inv.is_finite() {
            return fail("invalid inverse");
        }
        let poly = clip(rect(m, size, l.radius), mask);
        let clips = l.clip || l.scroll.is_some();
        let owner = if l.scroll.is_some() { &l.id } else { port };
        if l.scroll.is_some() {
            self.p.views.insert(l.id.clone(), m);
        }
        if poly.is_empty() && clips {
            return Ok(());
        }
        let start = out.len();
        if !poly.is_empty() {
            self.vertices += poly.len();
            if self.vertices > 1_000_000 {
                return fail("clip vertex budget");
            }
            if l.pointer_events {
                self.p.regions.push(Region {
                    poly: poly.clone(),
                    inv,
                    id: l.id.clone(),
                    port: owner.into(),
                    thumb: None,
                })
            }
            if let Some(c) = &l.color {
                let tint = color::parse(c, self.p.linear)?;
                if tint.w > 0. {
                    out.push(Draw::new(
                        poly.clone(),
                        Affine2::IDENTITY,
                        tint,
                        Source::Solid,
                    ))
                }
            }
            if let Some(k) = &l.image {
                let image = self.c.doc.images[k].clone();
                let dims = Vec2::new(image.frame.width as f32, image.frame.height as f32);
                let [u, v, a, b] = l.crop.unwrap_or([0., 0., dims.x, dims.y]);
                let uv = translation(Vec2::new(u, v) / dims)
                    * Affine2::from_scale(Vec2::new(a, b) / dims / size)
                    * inv;
                let mut d = Draw::new(poly.clone(), uv, Vec4::ONE, Source::Image(image));
                let lower = Vec2::new(u + 0.5, v + 0.5) / dims;
                let upper = (Vec2::new(u + a - 0.5, v + b - 0.5) / dims).max(lower);
                d.limits = [lower.x, lower.y, upper.x, upper.y];
                out.push(d)
            }
        }
        let next = if clips { &poly[..] } else { mask };
        for child in &l.children {
            self.layer(child, m, next, owner, l.scroll.is_some(), out)?
        }
        if l.scroll.is_some() {
            self.bars(owner, m, next, out)?
        }
        if alpha <= 0. {
            out.truncate(start)
        } else if alpha < 1. && out.len() > start {
            if out.len() == start + 1 {
                out[start].color *= alpha
            } else {
                let group = out.split_off(start);
                let lo = group
                    .iter()
                    .map(|d| d.lo)
                    .reduce(Vec2::min)
                    .unwrap()
                    .floor();
                let hi = group.iter().map(|d| d.hi).reduce(Vec2::max).unwrap().ceil();
                let cover = rect(translation(lo), hi - lo, 0.);
                let uv = Affine2::from_scale(Vec2::ONE / (hi - lo)) * translation(-lo);
                out.push(Draw::new(
                    cover,
                    uv,
                    Vec4::splat(alpha),
                    Source::Group(group),
                ))
            }
        }
        Ok(())
    }
}
impl Compositor {
    pub fn plan(&self) -> Result<Plan> {
        let size = self.size;
        let viewport = Vec2::from(size.map(|v| v as f32));
        let m = Affine2::from_scale(Vec2::splat(self.zoom));
        let mask = rect(Affine2::IDENTITY, viewport, 0.);
        let scene = &self.doc.scene;
        let mut b = Builder {
            c: self,
            p: Plan {
                size,
                zoom: self.zoom,
                linear: scene.linear,
                clear: color::parse(&scene.background, scene.linear)?,
                draws: vec![],
                regions: vec![],
                views: BTreeMap::from([("root".into(), m)]),
                epoch: self.epoch,
            },
            vertices: 0,
        };
        let mut out = vec![];
        for l in &scene.layers {
            b.layer(l, m, &mask, "root", true, &mut out)?
        }
        b.bars("root", m, &mask, &mut out)?;
        b.p.draws = out;
        Ok(b.p)
    }
}

impl Plan {
    // Create a render-only plan at a denser sample grid. Preserve all CSS geometry.
    pub(crate) fn sampled(&self, ss: u32) -> Result<Self> {
        if !(1..=3).contains(&ss) {
            return fail("expected 1, 2 or 3 samples per axis");
        }
        let size = self.size.map(|n| n * ss);
        dimensions(size[0], size[1])?;
        fn scale(draws: &mut [Draw], factor: f32) {
            for d in draws {
                d.lo *= factor;
                d.hi *= factor;
                for p in &mut d.poly {
                    *p *= factor
                }
                d.uv *= Affine2::from_scale(Vec2::splat(1. / factor));
                if let Source::Group(list) = &mut d.source {
                    scale(list, factor)
                }
            }
        }
        let mut p = self.clone();
        p.size = size;
        scale(&mut p.draws, ss as f32);
        p.regions.clear();
        p.views.clear();
        Ok(p)
    }
}
