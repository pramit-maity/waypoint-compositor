use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
static NEXT: AtomicU64 = AtomicU64::new(1);
#[derive(Debug)]
pub(crate) struct Image {
    pub id: u64,
    pub frame: Frame,
    pub wide: bool,
}
impl PartialEq for Image {
    fn eq(&self, b: &Self) -> bool {
        self.id == b.id
    }
}
#[derive(Default, Clone)]
pub struct Assets {
    pub(crate) images: BTreeMap<String, Arc<Image>>,
    texels: usize,
}
impl Assets {
    pub fn insert(&mut self, key: &str, frame: Frame) -> Result<()> {
        let old = self.images.get(key).map_or(0, |a| a.frame.pixels.len());
        let size = self.texels - old + frame.pixels.len();
        if key.is_empty()
            || key.len() > 256
            || size > 24_000_000
            || (old == 0 && self.images.len() >= 2048)
        {
            return fail("asset budget exceeded");
        }
        let wide = frame
            .pixels
            .iter()
            .any(|p| p.truncate().max_element() > p.w + 0.00001 || p.truncate().min_element() < 0.);
        self.images.insert(
            key.into(),
            Arc::new(Image {
                id: NEXT.fetch_add(1, Ordering::Relaxed),
                frame,
                wide,
            }),
        );
        self.texels = size;
        Ok(())
    }
    pub fn png(&mut self, key: &str, bytes: &[u8]) -> Result<()> {
        self.insert(key, Frame::png(bytes)?)
    }
    pub fn rgba8(&mut self, key: &str, w: u32, h: u32, data: &[u8]) -> Result<()> {
        self.insert(key, Frame::rgba8(w, h, data)?)
    }
    pub fn remove(&mut self, key: &str) {
        if let Some(im) = self.images.remove(key) {
            self.texels -= im.frame.pixels.len()
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Boundary {
    #[default]
    Auto,
    Contain,
    None,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Scroll {
    pub content: [f32; 2],
    pub initial: [f32; 2],
    pub overscroll: [Boundary; 2],
    pub snap_x: Vec<f32>,
    pub snap_y: Vec<f32>,
    pub proximity: Option<f32>,
    pub bars: bool,
    pub anchor: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Position {
    #[default]
    Flow,
    Sticky,
    Fixed,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Animation {
    pub duration_ms: f32,
    #[serde(default)]
    pub delay_ms: f32,
    #[serde(default)]
    pub translate: [f32; 2],
    #[serde(default)]
    pub rotate: f32,
    #[serde(default = "opacity")]
    pub scale: f32,
    #[serde(default = "opacity")]
    pub opacity: f32,
    #[serde(default)]
    pub repeat: bool,
    #[serde(default)]
    pub alternate: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layer {
    pub id: String,
    pub rect: [f32; 4],
    pub color: Option<String>,
    pub image: Option<String>,
    pub crop: Option<[f32; 4]>,
    pub transform: [f32; 6],
    pub origin: Option<[f32; 2]>,
    pub radius: f32,
    pub clip: bool,
    pub z: i32,
    pub opacity: f32,
    pub pointer_events: bool,
    pub position: Position,
    /// Insets in top, right, bottom, left order, in CSS px.
    pub inset: [Option<f32>; 4],
    pub scroll: Option<Scroll>,
    pub children: Vec<Layer>,
    pub animation: Option<Animation>,
}
impl Default for Layer {
    fn default() -> Self {
        Self {
            id: String::new(),
            rect: [0.; 4],
            color: None,
            image: None,
            crop: None,
            transform: [1., 0., 0., 1., 0., 0.],
            origin: None,
            radius: 0.,
            clip: false,
            z: 0,
            opacity: 1.,
            pointer_events: true,
            position: Position::Flow,
            inset: [None; 4],
            scroll: None,
            children: vec![],
            animation: None,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Scene {
    pub width: u32,
    pub height: u32,
    pub background: String,
    pub root: Scroll,
    pub layers: Vec<Layer>,
    pub linear: bool,
    pub reduced_motion: bool,
    pub zoom: f32,
}
impl Default for Scene {
    fn default() -> Self {
        Self {
            width: 900,
            height: 640,
            background: "#ffffff".into(),
            root: Scroll::default(),
            layers: vec![],
            linear: false,
            reduced_motion: false,
            zoom: 1.,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Port {
    pub scroll: Scroll,
    pub size: Vec2,
    pub parent: Option<String>,
    pub anchor: Option<(String, Vec2)>,
}
/// Immutable, validated submission. Assets are retained by reference across commits.
#[derive(Clone)]
pub struct Document {
    pub(crate) scene: Scene,
    pub(crate) images: BTreeMap<String, Arc<Image>>,
    pub(crate) ports: BTreeMap<String, Port>,
    pub(crate) animations: BTreeMap<String, Animation>,
}
impl Document {
    fn port(
        &mut self,
        key: &str,
        scroll: &Scroll,
        size: Vec2,
        parent: Option<String>,
        children: &[Layer],
    ) -> Result<()> {
        if !bounded(scroll.content.into())
            || scroll.content.iter().any(|x| *x < 0.)
            || !bounded(scroll.initial.into())
            || scroll.snap_x.len() + scroll.snap_y.len() > 16384
            || scroll
                .snap_x
                .iter()
                .chain(&scroll.snap_y)
                .any(|x| !(0.0..=16e6).contains(x))
            || scroll.proximity.is_some_and(|x| !(0.0..=16e6).contains(&x))
        {
            return fail("invalid scroll geometry");
        }
        let anchor = if let Some(id) = &scroll.anchor {
            let l = children
                .iter()
                .find(|l| &l.id == id && l.position == Position::Flow)
                .ok_or("anchor must be a direct flow child")?;
            Some((id.clone(), Vec2::new(l.rect[0], l.rect[1])))
        } else {
            None
        };
        self.ports.insert(
            key.into(),
            Port {
                scroll: scroll.clone(),
                size,
                parent,
                anchor,
            },
        );
        Ok(())
    }
}
impl Scene {
    pub fn read(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > 8 * 1024 * 1024 {
            return fail("scene exceeds 8 MiB");
        }
        serde_json::from_slice(bytes).map_err(|e| e.to_string())
    }
    pub fn prepare(mut self, assets: &Assets) -> Result<Document> {
        dimensions(self.width, self.height)?;
        if !(0.25..=8.).contains(&self.zoom) {
            return fail("zoom outside 0.25..8");
        }
        color::parse(&self.background, false)?;
        let mut doc = Document {
            scene: Scene::default(),
            images: BTreeMap::new(),
            ports: BTreeMap::new(),
            animations: BTreeMap::new(),
        };
        doc.port(
            "root",
            &self.root,
            Vec2::new(self.width as f32, self.height as f32),
            None,
            &self.layers,
        )?;
        let mut ids = std::collections::BTreeSet::from(["root".to_string()]);
        self.layers.sort_by_key(|l| l.z);
        let mut stack: Vec<_> = self
            .layers
            .iter_mut()
            .map(|l| (l, "root".to_string(), 1, true))
            .collect();
        let mut groups = 0;
        while let Some((l, parent, depth, direct)) = stack.pop() {
            if depth > 32
                || ids.len() > 16384
                || l.id.is_empty()
                || l.id.len() > 128
                || !ids.insert(l.id.clone())
            {
                return fail("duplicate/invalid layer id, depth or layer budget");
            }
            if l.rect.iter().any(|x| x.abs() > 16e6 || !x.is_finite())
                || l.rect[2] <= 0.
                || l.rect[3] <= 0.
                || !(0.0..=16e6).contains(&l.radius)
                || !(0.0..=1.).contains(&l.opacity)
                || l.inset
                    .iter()
                    .flatten()
                    .any(|v| v.abs() > 16e6 || !v.is_finite())
                || l.origin.is_some_and(|o| !bounded(o.into()))
                || l.transform.iter().any(|x| !x.is_finite() || x.abs() > 16e6)
            {
                return fail("invalid layer geometry");
            }
            if l.position == Position::Fixed && depth != 1 {
                return fail("fixed layers belong at the viewport root");
            }
            if l.position == Position::Sticky && !direct {
                return fail("sticky layers need a direct scroll parent");
            }
            if let Some(c) = &l.color {
                color::parse(c, false)?;
            }
            if let Some(k) = &l.image {
                let img = assets
                    .images
                    .get(k)
                    .ok_or_else(|| format!("missing image {k}"))?;
                if let Some([x, y, w, h]) = l.crop
                    && !(x >= 0.
                        && y >= 0.
                        && w >= 1.
                        && h >= 1.
                        && x + w <= img.frame.width as f32
                        && y + h <= img.frame.height as f32)
                {
                    return fail("invalid image crop");
                }
                self.linear |= img.wide;
                doc.images.insert(k.clone(), img.clone());
            } else if l.crop.is_some() {
                return fail("crop needs image");
            }
            if let Some(a) = &l.animation {
                if !(1.0..=86400000.).contains(&a.duration_ms)
                    || !(0.0..=86400000.).contains(&a.delay_ms)
                    || !bounded(a.translate.into())
                    || !(0.0..=1.).contains(&a.opacity)
                    || !(0.001..=1000.).contains(&a.scale)
                    || !(0.0..=1e6).contains(&a.rotate.abs())
                {
                    return fail("invalid motion");
                }
                doc.animations.insert(l.id.clone(), a.clone());
            }
            if (l.opacity < 1. || l.animation.as_ref().is_some_and(|a| a.opacity < 1.))
                && (!l.children.is_empty() || l.color.is_some() && l.image.is_some())
            {
                groups += 1
            }
            let next = if let Some(scroll) = &l.scroll {
                doc.port(
                    &l.id,
                    scroll,
                    Vec2::new(l.rect[2], l.rect[3]),
                    Some(parent),
                    &l.children,
                )?;
                l.id.clone()
            } else {
                parent
            };
            let direct = l.scroll.is_some();
            l.children.sort_by_key(|c| c.z);
            for c in &mut l.children {
                stack.push((c, next.clone(), depth + 1, direct))
            }
        }
        if groups > 256 || doc.ports.len() > 2048 {
            return fail("too many isolation groups or scrollports");
        }
        doc.scene = self;
        Ok(doc)
    }
}
impl Assets {
    pub fn contains(&self, name: &str) -> bool {
        self.images.contains_key(name)
    }
    pub fn extend(&mut self, other: &Self) -> Result<()> {
        let mut next = self.clone();
        for (key, img) in &other.images {
            next.remove(key);
            next.texels += img.frame.pixels.len();
            if next.texels > 24_000_000 || next.images.len() >= 2048 {
                return fail("asset budget exceeded");
            }
            next.images.insert(key.clone(), img.clone());
        }
        *self = next;
        Ok(())
    }
}
