# Component 8 · Browser compositor and scrolling · v1.1

This standalone Rust library combines already-painted layers into a visible frame. It keeps the page’s scroll state separate from its painted images. It includes an interactive Windows x64 viewer, an offscreen command-line tool and a Rust API. Components 1–7 remain independent.

**December 2026 bug fixes.** Page updates now preserve active scrolling and unchanged layer animations. Failed updates leave the previous scene available. Exports check for hard links to inputs, and PNG decoding validates the final chunk. See the [before-and-after test results](verification/RESULTS.md).

![Scrolling the journal and the nested route list](examples/tour.gif)

## Run it on Windows 11

Extract the complete ZIP. Open the extracted `browser-compositor` folder and double-click `compositor.exe`. With no arguments it opens the built-in journal on Windows. The executable is unsigned and was cross-compiled. The viewer needs a compatible Direct3D 12 or Vulkan device. No Rust installation is required to use the executable.

To check the GPU first, click the folder address bar, type `powershell`, press Enter and run these commands.

```powershell
.\compositor.exe --gpu-info
.\compositor.exe --gpu-test
.\compositor.exe --demo --backend hardware --window
```

A hardware test pass must name a discrete or integrated graphics adapter. It checks pixel output above SDR white and texture reuse across a scroll. It rejects CPU, virtual and unknown device types. A discrete adapter is preferred. The Windows build and physical GPU still need an on-device run.

### Try these interactions

* Scroll down until the three illustrated cards are visible. The masthead stays pinned.
* Point at a card and hold Shift while turning the wheel. The row scrolls horizontally and snaps into place.
* Scroll the list of walking routes in the pale green panel. Once the inner list reaches its end, remaining movement passes to the page.
* Drag content to pan, or drag a scrollbar thumb. Ctrl + wheel zooms around the pointer. Ctrl + 0 resets zoom. Two-finger touch changes scale and position.
* Use Home, End, Page Up, Page Down, Space or the arrow keys to move the page. Escape closes the viewer.

The journal is a local interaction demo. Text and links in its painted images have no application behavior. No websites or scripts are loaded.

## Use a real Component 7 output

For a painted PNG named `page.png` in this folder, use the following command.

```powershell
.\compositor.exe --page .\page.png --size 960,600 --window
```

A single PNG is one scrollable layer. Independent sticky and fixed elements require separate surfaces and resolved layer geometry. [The scene example](examples/journal.json) crops several regions from a single texture and places others on independent layers. It can be edited in RSCode. Running `--demo` uses embedded copies. To see edits, load the JSON explicitly.

```powershell
.\compositor.exe --scene .\examples\journal.json --image page=examples/assets/page.png --image cards=examples/assets/cards.png --image panel=examples/assets/panel.png --image routes=examples/assets/routes.png --image footer=examples/assets/footer.png --window
```

### Offscreen output

These commands work with the CPU renderer even without a compatible graphics device.

```powershell
.\compositor.exe --self-test
.\compositor.exe --demo --backend cpu --scroll root:0,542 --out journal.png
.\compositor.exe --demo --backend cpu --events examples/actions.json --out routes.png --report stats.json
Start-Process .\journal.png
```

Existing files are protected unless you pass `--force`. Keep input and output files distinct even when replacing an existing file. The CLI checks for hard links between inputs and outputs and among outputs. The event replay accepts a list of tagged operations, including scroll, wheel, zoom, resize, reveal, down, move, up, tick, hit and frame. See [actions.json](examples/actions.json) for a reproducible sequence. Time advances in milliseconds. Each `frame` operation records a CPU tile probe. The final export uses the requested backend.

| Setting | Behavior |
| --- | --- |
| `--backend auto` | Prefer a wgpu adapter. If offscreen initialization or rendering fails, report why and use the CPU path. |
| `--backend hardware` | Require a discrete or integrated GPU. |
| `--backend gpu` | Require wgpu. Software Vulkan adapters are allowed. |
| `--backend cpu` | Use the tiled Rust renderer for offscreen outputs. |
| `--ss 2` | Use two samples on each axis for exported images. Values 1, 2 and 3 are supported. The viewer and CPU tile probes use native resolution. |
| `--reduced-motion` | Complete smooth transitions instantly and suppress inertia and repeating movement. |
| `--linear` | Composite in linear light. The default for ordinary SDR pages is encoded sRGB. |
| `--scrgb` | Open a Windows DX12 FP16 proof window using linear scRGB. A compatible device, OS settings and HDR display are needed to evaluate physical output. |

### HDR

```powershell
.\compositor.exe --page .\painted-pq.png --size 800,520 --scroll root:200,100 --out sdr.png --hdr hdr.png --exr linear.exr
.\compositor.exe --page .\painted-pq.png --scrgb
```

The sample filename above represents a file supplied by the painter. Ordinary untagged PNGs are interpreted as sRGB. Tagged full-range BT.2020 PQ RGB or RGBA 16-bit PNGs are decoded into extended linear sRGB. Out-of-range samples select linear compositing. The reference white is 203 cd/m². Linear exports use premultiplied floating-point OpenEXR. HDR PNGs use straight RGB, linear alpha and cICP 9, 16, 0, 1. The SDR window can clip highlights. Use the SDR export for a tone-mapped view.

## Integrating the library

See [the Rust API guide](INTEGRATION.md), [test results and known limitations](verification/RESULTS.md) and [crate notices](SOURCES.md). The current component handles resolved 2D layer trees. A host supplies painted bitmaps, input and viewport changes. Live navigation, layout, full DOM event dispatch and the desktop browser shell remain separate.

## Build

Use stable Rust with the platform linker. The first build downloads the locked Rust crates. Tests were built with Rust 1.100.1.

```powershell
cargo build --release --locked
cargo test --locked
cargo test --release --locked -- --include-ignored
cargo fmt --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo run --release --locked --example tour -- replay.gif
```

The two opt-in GPU tests require a Vulkan or DX12 adapter. The GIF recorder uses the CPU compositor and writes to a fresh filename. The reference runner is separate from the normal test suite.

