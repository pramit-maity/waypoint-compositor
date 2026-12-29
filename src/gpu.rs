use super::*;
use half::f16;
use pollster::block_on;
use wgpu::{self as w, util::DeviceExt};
const FORMAT: w::TextureFormat = w::TextureFormat::Rgba16Float;
const BACKENDS: w::Backends = w::Backends::VULKAN.union(w::Backends::DX12);
/// Reuse for successive frames. Textures returned by render_texture live on this device.
pub struct Gpu {
    device: w::Device,
    queue: w::Queue,
    info: w::AdapterInfo,
    layout: w::BindGroupLayout,
    pipelines: [w::RenderPipeline; 5],
    sampler: w::Sampler,
    adapter: w::Adapter,
    cache: BTreeMap<(u64, bool), w::BindGroup>,
    uploads: usize,
}
fn score(t: w::DeviceType) -> u8 {
    match t {
        w::DeviceType::DiscreteGpu => 4,
        w::DeviceType::IntegratedGpu => 3,
        w::DeviceType::VirtualGpu => 2,
        w::DeviceType::Other => 1,
        _ => 0,
    }
}
fn checked<T>(device: &w::Device, work: impl FnOnce() -> T) -> Result<T> {
    for filter in [
        w::ErrorFilter::OutOfMemory,
        w::ErrorFilter::Internal,
        w::ErrorFilter::Validation,
    ] {
        device.push_error_scope(filter)
    }
    let output = work();
    let mut error = None;
    for _ in 0..3 {
        if let Some(e) = block_on(device.pop_error_scope()) {
            error = Some(e.to_string())
        }
    }
    if let Some(e) = error {
        Err(e)
    } else {
        Ok(output)
    }
}
impl Gpu {
    pub fn device(&self) -> &w::Device {
        &self.device
    }
    pub fn queue(&self) -> &w::Queue {
        &self.queue
    }
    pub fn info(&self) -> &w::AdapterInfo {
        &self.info
    }
    pub fn description(&self) -> String {
        format!(
            "{:?} / {} / {:?} / {}",
            self.info.backend, self.info.name, self.info.device_type, self.info.driver_info
        )
    }
    pub fn new(hardware_only: bool) -> Result<Self> {
        let instance = w::Instance::new(&w::InstanceDescriptor {
            backends: BACKENDS,
            ..Default::default()
        });
        Self::select(&instance, hardware_only, None, false)
    }
    pub fn for_surface(
        instance: &w::Instance,
        surface: &w::Surface<'_>,
        strict: bool,
        hdr: bool,
    ) -> Result<Self> {
        Self::select(instance, strict, Some(surface), hdr)
    }
    fn select(
        instance: &w::Instance,
        hardware_only: bool,
        surface: Option<&w::Surface<'_>>,
        hdr: bool,
    ) -> Result<Self> {
        let mut adapters = instance.enumerate_adapters(BACKENDS);
        adapters.sort_by_key(|a| std::cmp::Reverse(score(a.get_info().device_type)));
        let mut errors = vec![];
        for a in adapters {
            let info = a.get_info();
            if hdr && info.backend != w::Backend::Dx12 {
                continue;
            }
            if surface.is_some_and(|s| !a.is_surface_supported(s)) {
                continue;
            }
            if hardware_only && score(info.device_type) < 3 {
                errors.push(format!(
                    "{} ({:?}) rejected by hardware-only mode",
                    info.name, info.device_type
                ));
                continue;
            }
            match Self::init(a, info) {
                Ok(g) => return Ok(g),
                Err(e) => errors.push(e),
            }
        }
        Err(format!(
            "no suitable Vulkan/DX12 adapter. {}",
            errors.join(", ")
        ))
    }
    fn init(adapter: w::Adapter, info: w::AdapterInfo) -> Result<Self> {
        let (device, queue) = block_on(adapter.request_device(&w::DeviceDescriptor {
            required_limits: w::Limits::default().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        let ir = program::build()?;
        let (layout, pipelines, sampler) = checked(&device, || {
            let shader = device.create_shader_module(w::ShaderModuleDescriptor {
                label: Some("browser-compositor"),
                source: w::ShaderSource::Naga(std::borrow::Cow::Owned(ir)),
            });
            let binding = |binding, ty| w::BindGroupLayoutEntry {
                binding,
                ty,
                visibility: w::ShaderStages::FRAGMENT,
                count: None,
            };
            let layout = device.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
                label: None,
                entries: &[
                    binding(
                        0,
                        w::BindingType::Texture {
                            sample_type: w::TextureSampleType::Float { filterable: true },
                            view_dimension: w::TextureViewDimension::D2,
                            multisampled: false,
                        },
                    ),
                    binding(1, w::BindingType::Sampler(w::SamplerBindingType::Filtering)),
                ],
            });
            let pl = device.create_pipeline_layout(&w::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[&layout],
                push_constant_ranges: &[],
            });
            let sampler = device.create_sampler(&w::SamplerDescriptor {
                mag_filter: w::FilterMode::Linear,
                min_filter: w::FilterMode::Linear,
                ..Default::default()
            });
            let pipelines = std::array::from_fn(|i| {
                device.create_render_pipeline(&w::RenderPipelineDescriptor {
                    label: None, layout:Some(&pl),
                    vertex:w::VertexState{
                        module:&shader,entry_point:Some("vs"),compilation_options:Default::default(),
                        buffers:&[w::VertexBufferLayout{
                            array_stride:size_of::<Vertex>() as u64,step_mode:w::VertexStepMode::Vertex,
                            attributes:&w::vertex_attr_array![0=>Float32x4,1=>Float32x2,2=>Float32x4,3=>Float32x4]
                        }]
                    },
                    primitive:Default::default(),depth_stencil:None,multisample:Default::default(),
                    fragment:Some(w::FragmentState{
                        module:&shader,entry_point:Some("fs"),compilation_options:Default::default(),
                        targets:&[Some(w::ColorTargetState{format:FORMATS[i],
                            blend:Some(w::BlendState::PREMULTIPLIED_ALPHA_BLENDING),write_mask:w::ColorWrites::ALL})]
                    }),multiview:None,cache:None
                })
            });
            (layout, pipelines, sampler)
        })?;

        Ok(Self {
            device,
            queue,
            info,
            layout,
            pipelines,
            sampler,
            adapter,
            cache: BTreeMap::new(),
            uploads: 0,
        })
    }
    fn texture(
        &self,
        width: u32,
        height: u32,
        format: w::TextureFormat,
        usage: w::TextureUsages,
    ) -> w::Texture {
        self.device.create_texture(&w::TextureDescriptor {
            label: None,
            size: w::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: w::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    }
    fn upload(&self, image: &Frame, linear: bool) -> w::BindGroup {
        let tex = self.texture(
            image.width,
            image.height,
            FORMAT,
            w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
        );
        let bytes: Vec<_> = image
            .pixels
            .iter()
            .map(|p| if linear { *p } else { color::convert(*p, true) })
            .map(|p| p.to_array().map(|v| f16::from_f32(v).to_bits()))
            .collect();
        self.queue.write_texture(
            tex.as_image_copy(),
            bytemuck::cast_slice(&bytes),
            w::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(8 * image.width),
                rows_per_image: None,
            },
            tex.size(),
        );
        self.bind(&tex)
    }
    fn bind(&self, tex: &w::Texture) -> w::BindGroup {
        self.device.create_bind_group(&w::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[
                w::BindGroupEntry {
                    binding: 0,
                    resource: w::BindingResource::TextureView(
                        &tex.create_view(&Default::default()),
                    ),
                },
                w::BindGroupEntry {
                    binding: 1,
                    resource: w::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }
    pub fn readback(&self, tex: &w::Texture, linear: bool) -> Result<Frame> {
        let (width, height) = (tex.width(), tex.height());
        dimensions(width, height)?;
        if tex.format() != FORMAT
            || !tex.usage().contains(w::TextureUsages::COPY_SRC)
            || tex.depth_or_array_layers() != 1
            || tex.sample_count() != 1
        {
            return fail("need single-sample RGBA16Float texture with COPY_SRC");
        }
        let row = (width * 8).next_multiple_of(w::COPY_BYTES_PER_ROW_ALIGNMENT);
        let size = row as u64 * height as u64;
        let buf = checked(&self.device, || {
            let b = self.device.create_buffer(&w::BufferDescriptor {
                label: None,
                size,
                usage: w::BufferUsages::COPY_DST | w::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let mut encoder = self.device.create_command_encoder(&Default::default());
            encoder.copy_texture_to_buffer(
                tex.as_image_copy(),
                w::TexelCopyBufferInfo {
                    buffer: &b,
                    layout: w::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row),
                        rows_per_image: None,
                    },
                },
                tex.size(),
            );
            self.queue.submit([encoder.finish()]);
            b
        })?;
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let slice = buf.slice(..);
        slice.map_async(w::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device
            .poll(w::PollType::Wait)
            .map_err(|e| e.to_string())?;
        rx.recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let mut pixels = Vec::with_capacity((width * height) as usize);
        for line in slice.get_mapped_range().chunks_exact(row as usize) {
            for p in line[..(width * 8) as usize].as_chunks::<8>().0 {
                pixels.push(Vec4::from_array(std::array::from_fn(|j| {
                    f16::from_le_bytes([p[j * 2], p[j * 2 + 1]]).to_f32()
                })))
            }
        }
        buf.unmap();
        if pixels.iter().any(|p| !p.is_finite()) {
            return fail("non-finite GPU output");
        }
        Ok(Frame {
            width,
            height,
            pixels,
        }
        .finish(linear))
    }
}

use plan::{Draw, Source};
use w::TextureFormat as F;
const FORMATS: [F; 5] = [
    FORMAT,
    F::Bgra8Unorm,
    F::Rgba8Unorm,
    F::Bgra8UnormSrgb,
    F::Rgba8UnormSrgb,
];
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    p: [f32; 4],
    uv: [f32; 2],
    rgba: [f32; 4],
    limits: [f32; 4],
}
struct Pass<'a> {
    target: &'a w::Texture,
    origin: Vec2,
    clear: Vec4,
    gain: f32,
}
struct Submission {
    linear: bool,
    encoder: w::CommandEncoder,
    used: std::collections::BTreeSet<(u64, bool)>,
    intermediate: u64,
}
impl Gpu {
    pub fn adapter(&self) -> &w::Adapter {
        &self.adapter
    }
    pub fn uploads(&self) -> usize {
        self.uploads
    }
    pub fn cached_images(&self) -> usize {
        self.cache.keys().filter(|k| k.0 != 0).count()
    }
    fn surface_texture(&self, width: u32, height: u32) -> w::Texture {
        self.texture(
            width,
            height,
            FORMAT,
            w::TextureUsages::TEXTURE_BINDING
                | w::TextureUsages::RENDER_ATTACHMENT
                | w::TextureUsages::COPY_SRC,
        )
    }
    fn source(&mut self, src: &Source, sub: &mut Submission) -> Result<w::BindGroup> {
        let id = match src {
            Source::Image(img) => img.id,
            Source::Solid => 0,
            Source::Group(_) => return fail("invalid group texture"),
        };
        let key = (id, sub.linear);
        sub.used.insert(key);
        if let Some(g) = self.cache.get(&key) {
            return Ok(g.clone());
        }
        let bind = if let Source::Image(img) = src {
            if img.frame.width.max(img.frame.height) > self.device.limits().max_texture_dimension_2d
            {
                return fail("image exceeds adapter limit");
            }
            self.uploads += 1;
            self.upload(&img.frame, sub.linear)
        } else {
            self.upload(
                &Frame {
                    width: 1,
                    height: 1,
                    pixels: vec![Vec4::ONE],
                },
                true,
            )
        };
        self.cache.insert(key, bind.clone());
        Ok(bind)
    }
    fn draw_pass(&mut self, sub: &mut Submission, desc: Pass, draws: &[Draw]) -> Result<()> {
        let target = desc.target;
        let pipeline = FORMATS
            .iter()
            .position(|&f| f == target.format())
            .ok_or("unsupported surface format")?;
        let half = Vec2::new(target.width() as f32, target.height() as f32) * 0.5;
        let mut v = Vec::new();
        let mut indices = vec![];
        let mut batches = Vec::<(w::BindGroup, std::ops::Range<u32>)>::new();
        let gain = Vec4::new(desc.gain, desc.gain, desc.gain, 1.);
        for d in draws {
            let bind = if let Source::Group(children) = &d.source {
                let dim = (d.hi - d.lo).as_uvec2();
                sub.intermediate += dim.x as u64 * dim.y as u64;
                if sub.intermediate > 32_000_000
                    || dim.max_element() > self.device.limits().max_texture_dimension_2d
                {
                    return fail("isolated layer budget exceeded");
                }
                let layer = self.surface_texture(dim.x, dim.y);
                self.draw_pass(
                    sub,
                    Pass {
                        target: &layer,
                        origin: d.lo,
                        clear: Vec4::ZERO,
                        gain: 1.,
                    },
                    children,
                )?;
                self.bind(&layer)
            } else {
                self.source(&d.source, sub)?
            };
            let base = v.len() as u32;
            let start = indices.len() as u32;
            for (i, &point) in d.poly.iter().enumerate() {
                let t = (point - desc.origin) / half - Vec2::ONE;
                let uv = if matches!(d.source, Source::Solid) {
                    [0.5, 0.5]
                } else {
                    d.uv.transform_point2(point).to_array()
                };
                v.push(Vertex {
                    p: [t.x, -t.y, 0., 1.],
                    uv,
                    rgba: (d.color * gain).to_array(),
                    limits: d.limits,
                });
                if i >= 2 {
                    let j = base + i as u32;
                    indices.extend([base, j - 1, j])
                }
            }
            let end = indices.len() as u32;
            if let Some((prev, range)) = batches.last_mut()
                && *prev == bind
            {
                range.end = end
            } else {
                batches.push((bind, start..end))
            }
        }
        let [r, g, b, a] = (desc.clear * gain).to_array().map(f64::from);
        let view = target.create_view(&Default::default());
        let mut pass = sub.encoder.begin_render_pass(&w::RenderPassDescriptor {
            label: Some("layer composition"),
            color_attachments: &[Some(w::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: w::Operations {
                    load: w::LoadOp::Clear(w::Color { r, g, b, a }),
                    store: w::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        if !indices.is_empty() {
            let buffer = |usage, contents: &[u8]| {
                self.device
                    .create_buffer_init(&w::util::BufferInitDescriptor {
                        label: None,
                        usage,
                        contents,
                    })
            };
            let vb = buffer(w::BufferUsages::VERTEX, bytemuck::cast_slice(&v));
            let ib = buffer(w::BufferUsages::INDEX, bytemuck::cast_slice(&indices));
            pass.set_pipeline(&self.pipelines[pipeline]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(ib.slice(..), w::IndexFormat::Uint32);
            for (group, range) in &batches {
                pass.set_bind_group(0, group, &[]);
                pass.draw_indexed(range.clone(), 0, 0..1)
            }
        }
        Ok(())
    }
    /// Draw directly into a same-device texture or surface. Use an unorm surface for
    /// encoded SDR, an sRGB surface for linear SDR, or FP16 with scrgb=true for HDR.
    pub fn compose_into(&mut self, p: &Plan, target: &w::Texture, scrgb: bool) -> Result<()> {
        if [target.width(), target.height()] != p.size
            || !target.usage().contains(w::TextureUsages::RENDER_ATTACHMENT)
            || target.sample_count() != 1
            || target.depth_or_array_layers() != 1
        {
            return fail("invalid render target");
        }
        if scrgb && (!p.linear || target.format() != FORMAT) {
            return fail("scRGB requires a linear plan and FP16 target");
        }
        if target.format() != FORMAT && target.format().is_srgb() != p.linear {
            return fail("working space does not match surface encoding");
        }
        let device = self.device.clone();
        let result = checked(&device, || -> Result<()> {
            let mut sub = Submission {
                linear: p.linear,
                encoder: self.device.create_command_encoder(&Default::default()),
                used: Default::default(),
                intermediate: 0,
            };
            self.draw_pass(
                &mut sub,
                Pass {
                    target,
                    origin: Vec2::ZERO,
                    clear: p.clear,
                    gain: if scrgb { 203. / 80. } else { 1. },
                },
                &p.draws,
            )?;
            self.queue.submit([sub.encoder.finish()]);
            self.cache.retain(|key, _| sub.used.contains(key));
            Ok(())
        })
        .and_then(|r| r);
        if result.is_err() {
            self.cache.clear()
        }
        result
    }
    pub fn render_texture(&mut self, p: &Plan) -> Result<w::Texture> {
        let [w, h] = p.size;
        if w.max(h) > self.device.limits().max_texture_dimension_2d {
            return fail("frame exceeds device limit");
        }
        let tex = checked(&self.device, || self.surface_texture(w, h))?;
        self.compose_into(p, &tex, false)?;
        Ok(tex)
    }
    pub fn render(&mut self, p: &Plan) -> Result<Frame> {
        let tex = self.render_texture(p)?;
        self.readback(&tex, p.linear)
    }
}

impl Gpu {
    pub fn render_ss(&mut self, p: &Plan, ss: u32) -> Result<Frame> {
        if ss == 1 {
            return self.render(p);
        }
        let scaled = p.sampled(ss)?;
        let texture = self.render_texture(&scaled)?;
        self.readback(&texture, true)
            .map(|f| f.resolve(ss).finish(p.linear))
    }
}
