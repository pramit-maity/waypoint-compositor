use super::*;
use std::sync::Mutex;
#[derive(Clone, Default)]
pub struct Mailbox(Arc<Mutex<Pending>>);
#[derive(Default)]
struct Pending {
    latest: u64,
    doc: Option<Document>,
}
impl Mailbox {
    /// Coalesce pending submissions. A producer never mutates the active tree.
    pub fn submit(&self, epoch: u64, document: Document) -> Result<()> {
        let mut p = self.0.lock().map_err(|_| "mailbox closed")?;
        if epoch <= p.latest {
            return fail("stale document epoch");
        }
        p.latest = epoch;
        p.doc = Some(document);
        Ok(())
    }
}
#[derive(Clone)]
struct Motion {
    from: Vec2,
    to: Vec2,
    elapsed: f32,
    ms: f32,
}
#[derive(Clone, Default)]
pub(crate) struct State {
    pub offset: Vec2,
    motion: Option<Motion>,
    settle: f32,
}
#[derive(Clone)]
struct Drag {
    hit: Hit,
    last: Vec2,
    velocity: Vec2,
    views: BTreeMap<String, Affine2>,
}
#[derive(Clone)]
struct Fling {
    port: String,
    velocity: Vec2,
    views: BTreeMap<String, Affine2>,
}
pub struct Compositor {
    pub(crate) doc: Document,
    pub(crate) states: BTreeMap<String, State>,
    pub(crate) size: [u32; 2],
    pub(crate) zoom: f32,
    pub(crate) epoch: u64,
    time_ms: f64,
    animation_starts: BTreeMap<String, f64>,
    active_until: f64,
    mail: Mailbox,
    drag: Option<Drag>,
    fling: Option<Fling>,
    reduce: Option<bool>,
}
// A clipped ancestor may be culled even though pointer capture is still
// active. Retain the most recent local axes only for the captured chain.
fn restore_views(plan: &mut Plan, saved: &mut BTreeMap<String, Affine2>) {
    for (id, transform) in saved {
        *transform = *plan.views.entry(id.clone()).or_insert(*transform);
    }
}
fn nearest(v: f32, points: &[f32], threshold: Option<f32>, max: f32) -> f32 {
    let v = v.clamp(0., max);
    let closest = points
        .iter()
        .map(|x| x.min(max))
        .min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs()));
    closest
        .filter(|p| threshold.is_none_or(|t| (*p - v).abs() <= t))
        .unwrap_or(v)
}
impl Compositor {
    pub fn new(doc: Document) -> Self {
        let size = [doc.scene.width, doc.scene.height];
        let zoom = doc.scene.zoom;
        let mut s = Self {
            doc,
            states: BTreeMap::new(),
            size,
            zoom,
            epoch: 0,
            time_ms: 0.,
            animation_starts: BTreeMap::new(),
            active_until: 0.,
            mail: Mailbox::default(),
            drag: None,
            fling: None,
            reduce: None,
        };
        s.reconcile(None);
        s
    }
    pub fn mailbox(&self) -> Mailbox {
        self.mail.clone()
    }
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
    pub fn zoom(&self) -> f32 {
        self.zoom
    }
    pub fn viewport(&self) -> [u32; 2] {
        self.size
    }
    pub fn reduced_motion(&self) -> bool {
        self.reduce.unwrap_or(self.doc.scene.reduced_motion)
    }
    pub fn reduce_motion(&mut self, reduce: bool) {
        self.reduce = Some(reduce);
        if reduce {
            self.fling = None;
            for state in self.states.values_mut() {
                if let Some(m) = state.motion.take() {
                    state.offset = m.to
                }
            }
        }
    }
    pub(crate) fn animation_elapsed(&self, id: &str) -> f64 {
        self.time_ms - self.animation_starts[id]
    }
    fn reconcile(&mut self, old: Option<&Self>) {
        for (id, a) in &self.doc.animations {
            let start = old
                .filter(|prev| prev.doc.animations.get(id) == Some(a))
                .map_or(self.time_ms, |prev| prev.animation_starts[id]);
            self.animation_starts.insert(id.clone(), start);
            let end = if a.repeat {
                f64::INFINITY
            } else {
                start + f64::from(a.delay_ms) + f64::from(a.duration_ms)
            };
            self.active_until = self.active_until.max(end);
        }
        for (id, p) in &self.doc.ports {
            let mut state = old
                .and_then(|prev| prev.states.get(id))
                .cloned()
                .unwrap_or_else(|| State {
                    offset: p.scroll.initial.into(),
                    ..State::default()
                });
            let mut delta = Vec2::ZERO;
            if let Some((a, prev)) = old
                .and_then(|c| c.doc.ports.get(id))
                .and_then(|s| s.anchor.as_ref())
                && let Some((b, next)) = &p.anchor
                && a == b
            {
                delta = *next - *prev;
            }
            let limit = self.limit(id);
            state.offset = (state.offset + delta).clamp(Vec2::ZERO, limit);
            if let Some(m) = &mut state.motion {
                let to = self.snap(id, m.to + delta);
                // Preserve the easing curve for a simple translation. If layout
                // changed the target, restart from here with the remaining time.
                if to != m.to + delta || (m.from + delta).clamp(Vec2::ZERO, limit) != m.from + delta
                {
                    m.from = state.offset;
                    m.ms -= m.elapsed;
                    m.elapsed = 0.;
                } else {
                    m.from += delta;
                }
                m.to = to;
                if self.reduced_motion() || state.offset == to {
                    state.offset = to;
                    state.motion = None;
                }
            }
            self.states.insert(id.clone(), state);
        }
        if let Some(prev) = old {
            self.drag = prev
                .drag
                .as_ref()
                .filter(|d| self.states.contains_key(&d.hit.port))
                .cloned();
            if !self.reduced_motion() {
                self.fling = prev
                    .fling
                    .as_ref()
                    .filter(|f| self.states.contains_key(&f.port))
                    .cloned();
            }
        }
    }
    /// Activate the newest complete submission at a frame boundary.
    pub fn activate(&mut self) -> Result<bool> {
        let next = {
            let mut p = self.mail.0.lock().map_err(|_| "mailbox closed")?;
            let epoch = p.latest;
            p.doc.take().map(|d| (epoch, d))
        };
        if let Some((epoch, doc)) = next {
            // Prepare a candidate without touching the live tree. Matrix
            // composition and clip budgets can still fail after scene parsing.
            let mut next = Self {
                doc,
                states: BTreeMap::new(),
                size: self.size,
                zoom: self.zoom,
                epoch,
                time_ms: self.time_ms,
                animation_starts: BTreeMap::new(),
                active_until: 0.,
                mail: self.mail.clone(),
                drag: None,
                fling: None,
                reduce: self.reduce,
            };
            next.reconcile(Some(self));
            let plan = next.plan()?;
            if let Some(d) = &mut next.drag
                && let Some(t) = &d.hit.thumb
            {
                if let Some(updated) = plan.thumb(&d.hit.port, t.axis) {
                    d.hit.thumb = Some(updated);
                } else {
                    next.drag = None;
                }
            }
            *self = next;
            Ok(true)
        } else {
            Ok(false)
        }
    }
    pub(crate) fn visible(&self, id: &str) -> Vec2 {
        if id == "root" {
            Vec2::from(self.size.map(|v| v as f32)) / self.zoom
        } else {
            self.doc.ports[id].size
        }
    }
    pub(crate) fn limit(&self, id: &str) -> Vec2 {
        (Vec2::from(self.doc.ports[id].scroll.content) - self.visible(id)).max(Vec2::ZERO)
    }
    pub fn bounds(&self, id: &str) -> Option<[f32; 2]> {
        self.doc
            .ports
            .contains_key(id)
            .then(|| self.limit(id).into())
    }
    pub fn offset(&self, id: &str) -> Option<[f32; 2]> {
        self.states.get(id).map(|s| s.offset.into())
    }
    pub fn offsets(&self) -> BTreeMap<String, [f32; 2]> {
        self.states
            .iter()
            .map(|(id, s)| (id.clone(), s.offset.into()))
            .collect()
    }
    pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        dimensions(width, height)?;
        if self.size == [width, height] {
            return Ok(());
        }
        self.size = [width, height];
        let offset = self.states["root"].offset;
        self.set_root(offset);
        Ok(())
    }
    fn set_root(&mut self, pos: Vec2) {
        let offset = pos.clamp(Vec2::ZERO, self.limit("root"));
        self.states.insert(
            "root".into(),
            State {
                offset,
                ..Default::default()
            },
        );
        self.drag = None;
        self.fling = None
    }
    /// Absolute visual scale. Preserve the CSS pixel beneath a physical focal point.
    pub fn zoom_at(&mut self, at: [f32; 2], value: f32) -> Result<()> {
        let point = Vec2::from(at);
        if !bounded(point) || !value.is_finite() || value <= 0. {
            return fail("invalid zoom");
        }
        let new_zoom = value.clamp(0.25, 8.);
        if self.zoom == new_zoom {
            return Ok(());
        }
        let old = self.states["root"].offset + point / self.zoom;
        self.zoom = new_zoom;
        self.set_root(old - point / self.zoom);
        Ok(())
    }
    fn snap(&self, id: &str, pos: Vec2) -> Vec2 {
        let spec = &self.doc.ports[id].scroll;
        let max = self.limit(id);
        Vec2::new(
            nearest(pos.x, &spec.snap_x, spec.proximity, max.x),
            nearest(pos.y, &spec.snap_y, spec.proximity, max.y),
        )
    }
    fn animate(&mut self, id: &str, dest: Vec2, ms: f32) {
        let reduced = self.reduced_motion();
        let s = self.states.get_mut(id).unwrap();
        s.settle = 0.;
        if reduced || ms <= 0. || s.offset.distance(dest) < 0.01 {
            s.motion = None;
            s.offset = dest
        } else {
            s.motion = Some(Motion {
                from: s.offset,
                to: dest,
                elapsed: 0.,
                ms,
            })
        }
    }
    pub fn scroll_to(&mut self, id: &str, point: [f32; 2], smooth: bool) -> Result<()> {
        if !self.states.contains_key(id) || !bounded(point.into()) {
            return fail("invalid scroll target");
        }
        self.fling = None;
        self.drag = None;
        let dest = self.snap(id, point.into());
        self.animate(id, dest, if smooth { 260. } else { 0. });
        Ok(())
    }
    pub fn scroll_into_view(&mut self, id: &str, rect: [f32; 4], smooth: bool) -> Result<()> {
        if !self.states.contains_key(id)
            || !bounded([rect[0], rect[1]].into())
            || !bounded([rect[2], rect[3]].into())
            || rect[2] < 0.
            || rect[3] < 0.
        {
            return fail("invalid bounds");
        }
        let size = self.visible(id);
        let mut dest = self.states[id].offset;
        for i in 0..2 {
            let (a, b) = (rect[i], rect[i] + rect[i + 2]);
            let (lo, hi) = (dest[i], dest[i] + size[i]);
            if a <= lo && b >= hi {
                continue;
            }
            if a < lo {
                dest[i] = if b - a > size[i] { b - size[i] } else { a }
            } else if b > hi {
                dest[i] = if b - a > size[i] { a } else { b - size[i] }
            }
        }
        self.scroll_to(id, dest.into(), smooth)
    }
    fn route(&mut self, plan: &Plan, port: &str, delta: Vec2) -> Vec2 {
        let mut id = Some(port.to_owned());
        let mut rest = delta;
        while let Some(key) = id {
            let Some(m) = plan.views.get(&key) else { break };
            let inv = m.inverse();
            let local = inv.transform_vector2(rest);
            if !local.is_finite() {
                break;
            }
            let max = self.limit(&key);
            let spec = &self.doc.ports[&key];
            let state = self.states.get_mut(&key).unwrap();
            let before = state.offset;
            state.offset = (before + local).clamp(Vec2::ZERO, max);
            let used = state.offset - before;
            if local != Vec2::ZERO {
                state.motion = None;
                state.settle = 110.
            }
            let mut extra = local - used;
            for i in 0..2 {
                if spec.scroll.overscroll[i] != Boundary::Auto {
                    extra[i] = 0.
                }
            }
            rest = m.transform_vector2(extra);
            if rest.abs().max_element() < 0.0001 {
                return Vec2::ZERO;
            }
            id = spec.parent.clone();
        }
        rest
    }
    /// Wheel and touch deltas use viewport pixels. Returns unused motion at the root.
    pub fn wheel(&mut self, at: [f32; 2], delta: [f32; 2]) -> Result<[f32; 2]> {
        if !bounded(delta.into()) {
            return fail("invalid wheel delta");
        }
        let plan = self.plan()?;
        let hit = plan.hit(at).ok_or("point is outside the viewport")?;
        self.fling = None;
        self.drag = None;
        Ok(self.route(&plan, &hit.port, delta.into()).into())
    }
    pub fn begin_drag(&mut self, at: [f32; 2]) -> Result<Hit> {
        let plan = self.plan()?;
        let hit = plan.hit(at).ok_or("point is outside the viewport")?;
        let mut views = BTreeMap::new();
        self.fling = None;
        let mut port = Some(hit.port.clone());
        while let Some(key) = port {
            views.insert(key.clone(), plan.views[&key]);
            self.states.get_mut(&key).unwrap().motion = None;
            port = self.doc.ports[&key].parent.clone()
        }
        self.drag = Some(Drag {
            hit: hit.clone(),
            last: at.into(),
            velocity: Vec2::ZERO,
            views,
        });
        Ok(hit)
    }
    pub fn drag_to(&mut self, at: [f32; 2], ms: f32) -> Result<()> {
        if !bounded(at.into()) || !(0.0..=60000.).contains(&ms) {
            return fail("invalid drag");
        }
        if self.drag.is_none() {
            return Ok(());
        }
        let mut plan = self.plan()?;
        let mut drag = self.drag.take().unwrap();
        restore_views(&mut plan, &mut drag.views);
        let delta = drag.last - Vec2::from(at);
        drag.last = at.into();
        if let Some(t) = &drag.hit.thumb {
            let key = &drag.hit.port;
            if let Some(m) = plan.views.get(key) {
                let d = m.inverse().transform_vector2(-delta)[t.axis] * t.ratio;
                let max = self.limit(key);
                let s = self.states.get_mut(key).unwrap();
                s.offset[t.axis] = (s.offset[t.axis] + d).clamp(0., max[t.axis]);
                s.settle = 110.;
            }
        } else {
            self.route(&plan, &drag.hit.port, delta);
            let v = delta * (1000. / ms.max(4.));
            drag.velocity = if ms > 150. {
                Vec2::ZERO
            } else {
                drag.velocity.lerp(v.clamp_length_max(6000.), 0.65)
            };
        }
        self.drag = Some(drag);
        Ok(())
    }
    pub fn end_drag(&mut self, inertia: bool) {
        if let Some(d) = self.drag.take()
            && inertia
            && !self.reduced_motion()
            && d.velocity.length() > 24.
        {
            self.fling = Some(Fling {
                port: d.hit.port,
                velocity: d.velocity,
                views: d.views,
            })
        }
    }
    pub fn active(&self) -> bool {
        self.fling.is_some()
            || self
                .states
                .values()
                .any(|s| s.motion.is_some() || s.settle > 0. && self.drag.is_none())
            || (!self.reduced_motion() && self.time_ms < self.active_until)
    }
    /// Advance a monotonic event clock in milliseconds. Input is independent of refresh rate.
    pub fn tick(&mut self, ms: f32) -> Result<()> {
        if !(0.0..=86400000.).contains(&ms) {
            return fail("invalid elapsed time");
        }
        if ms == 0. {
            return Ok(());
        }
        self.time_ms += ms as f64;
        // Split a delayed frame at the actual velocity cutoff. Time left
        // after inertia must count towards the snap delay and its easing.
        let mut idle_ms = if self.drag.is_some() { 0. } else { ms };
        if self.fling.is_some() {
            let mut plan = self.plan()?;
            let mut f = self.fling.take().unwrap();
            restore_views(&mut plan, &mut f.views);
            let until_stop = (f.velocity.length() / 8.).ln().max(0.) / 0.0055;
            let moving_ms = ms.min(until_stop);
            let exponent = -0.0055 * moving_ms;
            let delta = f.velocity * (-exponent.exp_m1() / 5.5);
            let rest = self.route(&plan, &f.port, delta);
            if (rest - delta).length_squared() > 1e-8 {
                idle_ms = ms - moving_ms;
                if ms < until_stop {
                    f.velocity *= exponent.exp();
                    self.fling = Some(f);
                }
            }
        }
        let mut settle = vec![];
        for (id, s) in &mut self.states {
            if s.motion.is_some() {
                s.advance(ms);
            } else if s.settle > 0. && idle_ms > 0. {
                s.settle -= idle_ms;
                if s.settle <= 0. {
                    settle.push((id.clone(), s.offset, -s.settle))
                }
            }
        }
        for (id, pos, over) in settle {
            let to = self.snap(&id, pos);
            self.animate(&id, to, 180.);
            self.states.get_mut(&id).unwrap().advance(over);
        }
        Ok(())
    }
}
impl State {
    fn advance(&mut self, ms: f32) {
        if let Some(m) = &mut self.motion {
            m.elapsed += ms;
            if m.elapsed >= m.ms {
                self.offset = m.to;
                self.motion = None;
            } else {
                let t = m.elapsed / m.ms;
                self.offset = m.from.lerp(m.to, t * t * (3. - 2. * t));
            }
        }
    }
}
