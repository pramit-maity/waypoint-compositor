# Layer submission and frame ownership

The library imports as `browser_compositor`. It has no dependency on the parser, layout engine, paint engine, JavaScript or networking components.

## Producer and consumer

```rust
use browser_compositor::{Assets, Compositor, Result, Scene, Tiles};

fn composite(scene_bytes: &[u8], page_png: &[u8]) -> Result<Vec<u8>> {
    let mut assets = Assets::default();
    assets.png("page", page_png)?;
    let document = Scene::read(scene_bytes)?.prepare(&assets)?;
    let mut view = Compositor::new(document);
    let mut cache = Tiles::default();
    view.wheel([30., 25.], [0., 80.])?;
    view.tick(16.)?;
    let plan = view.plan()?;
    cache.update(&plan)?;
    cache.snapshot()?.sdr_png(0., false)
}
```

* Register image keys using `Assets::png` or straight sRGB bytes with `Assets::rgba8`. `Assets::insert` takes a premultiplied linear `Frame`. `Frame::from_linear` consumes `Vec<glam::Vec4>`. Raw assets are kept alive by reference-counted immutable image versions. Replacing a key affects later submissions.
* Prepare the scene on the producer thread. Send it through a clone of `view.mailbox()` with a strictly increasing positive epoch. The mailbox holds only the newest pending submission. A document is activated when the consumer calls `view.activate()?`. The consumer retains its viewport, zoom and surviving scroll offsets. Matching anchors compensate for an insertion above the viewport. Resize separately when the viewport changes. A failed candidate plan leaves the current document and epoch intact. Submit a corrected document with a higher epoch.
* Reuse stable scrollport IDs for continuing gestures, inertia, snap delays and smooth scrolling. Removing a scrollport releases its capture. A retained animation keeps its clock if both the layer ID and animation parameters are unchanged. New and modified animations start at activation. For navigation that needs fresh state, create another `Compositor`.
* Keep the consumer on the event or rendering thread. Pass client coordinates to `wheel`, `begin_drag`, `drag_to`, `end_drag` and `zoom_at`. Use `tick(elapsed_ms)` with elapsed milliseconds. Redraw after changes and while `active()` is true. A producer must arrange an event-loop wakeup when it submits work. The library does not spawn a scheduler.
* A plan is immutable. Call `plan.hit([x,y])` to obtain the topmost enabled layer, its owning scrollport and local coordinates. Hits follow geometric bounds and clips, including transparent boxes. They do not inspect pixel alpha.
* Keep `Tiles` across frames. `update` reports the touched 128 × 128 screen tiles. Present just those regions from `working_pixels()` where possible. A full snapshot copies and optionally linearizes the buffer. Exact per-tile draw-list comparisons include image identity, order, transform, crop, clipping and opacity. A solid opaque draw covering an entire tile hides earlier contributions.
* For native rendering, keep `Gpu::new(true)?` alive and use `render_texture(&plan)` or `compose_into` on a same-device target. GPU output is premultiplied RGBA16Float in the plan's working space. Check `plan.linear()`. `Gpu::render` reads it back as a linear frame. The Windows viewer submits directly to a compatible swap chain without CPU readback. Visible source textures are cached. GPU geometry and isolated surfaces are rebuilt on redraw. The CPU tile cache applies to the CPU renderer.

## Minimal layer input

```json
{
  "width": 960,
  "height": 600,
  "background": "#f9f7f0",
  "root": {"content": [960, 1800], "bars": true},
  "layers": [
    {"id": "body", "image": "page", "rect": [0, 0, 960, 1800]},
    {"id": "top", "rect": [0, 0, 960, 48], "color": "#123840e0",
     "position": "fixed", "z": 1}
  ]
}
```

Use [model.rs](src/model.rs) for the complete schema and [journal.json](examples/journal.json) for a working nested example.

| Field | Convention |
| --- | --- |
| `width`, `height` | Physical output pixels. Visual zoom scales scene coordinates. |
| `rect` | Left, top, width, height in local CSS pixels. Positive X goes right and Y down. |
| `color` | Six or eight hex digits prefixed with #, or transparent. Colors appear beneath images. |
| `image` and `crop` | Host key and optional source pixel rect. Sampling is bilinear and clamped to crop texel centers. |
| `transform` | Six CSS matrix numbers applied about `origin`, defaulting to the rect center. |
| `z` | Sibling stacking order. Ties preserve input order. Each subtree is a unit. |
| `opacity` | 0–1. Overlapping children are isolated before group opacity. |
| `radius` and `clip` | Uniform corner radius. Set clip to constrain descendants. Scrollports always clip. |
| `pointer_events` | False skips the current layer for hit testing. Descendants are individually selectable. |
| `position` | Flow, fixed or sticky, all lowercase. Fixed layers are viewport children. Sticky ones are direct scrollport children. |
| `inset` | Top, right, bottom, left in CSS pixels. Use null for unspecified sides. |
| `scroll` | Defines a nested scrollport. Content size and initial offsets use local CSS pixels. |
| `overscroll` | Per-axis array of auto, contain or none. Both contain and none stop handoff. No rubber-band effect is drawn. |
| `snap_x`, `snap_y` | Resolved positions. An optional proximity distance limits snapping. |
| `anchor` | ID of a direct flow child whose viewport position is preserved across compatible document updates. |
| `animation` | Duration, optional delay, translation, rotation in degrees, uniform scale, opacity, repeat and alternate. See [the animation fields](src/model.rs). |

Input limits include 8 MiB of scene JSON, 16,777,216 pixels per surface, 24 million registered pixels, 16,384 layers, nesting depth 32 and 2,048 scrollports. Supersampling counts against surface limits. The standalone CLI is for controlled local inputs. The host remains responsible for isolation, memory limits, CSS resolution, content size, responsive layout and the lifetime of the rendering process.

