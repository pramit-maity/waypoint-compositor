# Component 8 v1.1 verification

The Windows x64 binary is cross-compiled and unsigned. Runtime testing used Linux x64 with no physical GPU, HDR display or Windows event loop. The Vulkan backends executed real wgpu draw calls in software. Results do not establish hardware speed or a smooth frame rate on any particular PC.

## What changed

The original archive passed its 48 tests. Running the [expanded suite](before-after.csv) against the original source produced 52 passes and 21 failures. This revision passed all 73. The failures include multiple examples of the same problem. The [new compositor tests](../tests/audit.rs) and [CLI tests](../tests/cli.rs) are part of the project.

| Area | Repair and evidence |
| --- | --- |
| Output files | An output hard-linked to an input could overwrite the input under `--force`. The CLI now compares open file handles before writing. Two names for a single output are rejected. A normal overwrite still works. |
| Document updates | Matching scrollports retain gestures, momentum, snap timers and smooth scrolling. Layout changes update anchors and bounds. The candidate must produce a valid plan before replacing the current document. |
| Clipping and input | The captured scroll chain retains its local axes when an ancestor moves outside the visible area. Scrollbar capture accounts for changed thumb lengths. Repeated viewport or zoom notifications with unchanged values preserve motion. |
| Motion timing | An overdue frame now spends the time left after inertia on settling and snapping. In a 2-second replay, v1 stopped at about 336 px with work still pending. The new result is 400 px and idle for both one long tick and 200 short ticks. |
| Animation | Matching animations preserve their own clocks. Added or modified animations start independently. Double precision keeps repeating motion stable in a simulated 24-hour tab. An animation with 60 frames and 15 document updates also matched a full repaint every frame. |
| Input checks | The decoder finishes the PNG stream for both SDR and PQ. A missing or corrupt final chunk fails. Signed hex pairs such as `+f` are rejected. |

## 1. Build and device checks

Rust 1.100.1 compiled the Linux and [Windows builds](win2.txt). Formatting and Clippy with warnings denied passed for Linux all targets and the Windows binary. The archive includes [the SHA-256 digest](windows-sha256.txt), [static imports](windows-imports.txt) and [dependency tree](windows-crates.txt). The [hardware-only test](outputs.txt) rejected llvmpipe and SwiftShader as expected. Run `.\compositor.exe --gpu-test` on the target PC to test a real discrete or integrated adapter. Direct3D 12, touch hardware, the live Windows viewer, HDR signaling and refresh timing are unverified.

## 2. Automated tests

| Configuration | Result |
| --- | ---: |
| [Debug, Mesa llvmpipe](debug.txt) | 73 / 73 |
| [Release, Mesa llvmpipe](release.txt) | 73 / 73 |
| [Release, SwiftShader](swift.txt) | 73 / 73 |

These are three runs of the same suite. One shader test, eight CLI tests, 22 additional regression checks, 18 composition tests and 24 scrolling tests ran in each configuration. Two tests require a Vulkan or DX12 device and use `--include-ignored`. Tests cover transformed input, nested scroll handoff, clipping, zoom anchoring, kinetic motion, reduced motion, snap, sticky and fixed layers, thumb dragging, atomic pending document selection, asset replacement, crop isolation, stale-pixel detection, transparency, color formats and invalid input.

## 3. Independent browser comparisons

The [Rust runner](../examples/compare.rs) generates 40 local HTML documents in independent 192 × 144 iframes. The [fixtures](../examples/cases.json) pair CSS with resolved layer trees. Fragment targets move root and inner scrollports. These are comparisons of the resulting pixels. They do not compare native input timing or browser animation physics.

This recheck replayed the [three saved screenshots](references/) from v1, captured on Linux with Chromium Headless Shell, Firefox headless and Playwright WebKit. All nine comparison CSV files matched the original scores byte for byte. These runs used the same references so that changes in the compositor could be isolated. A calibration swatch and dimensions are checked before scoring. Each row compares every RGB channel. A pass requires a mean absolute channel difference of at most 2 on a 0–255 scale and at most 2% of pixels with any channel difference above 32. The thresholds are unchanged across all runs.

| Samples per axis | Chromium | Firefox | WebKit | Total per renderer |
| --- | ---: | ---: | ---: | ---: |
| [1, default](ss1/) | 39/40 | 40/40 | 40/40 | 119/120 |
| [2](ss2/) | 40/40 | 40/40 | 40/40 | 120/120 |
| [3](ss3/) | 40/40 | 39/40 | 40/40 | 119/120 |

The CPU renderer and Vulkan on llvmpipe achieved these totals independently. At two samples per axis, 84 of 120 cells were pixel-exact for each renderer. The others were within tolerance. The one-sample Chromium scale case had 574 pixels over 32. The three-sample Firefox scale case had 575. The two-sample export is useful when transformed edges matter. Native resolution is used for the interactive viewer. These measurements cover only the selected fixtures and do not imply universal browser compatibility.

Reproduce a comparison from the project folder in PowerShell.

```powershell
$env:PAINT_ENGINE="chromium"
$env:PAINT_REPLAY=(Resolve-Path .\verification\references\chromium.png).Path
$env:COMPOSITOR_SS="2"
cargo run --locked --release --example compare -- result.csv
```

Choose matching engine and PNG names for firefox or webkit. A failed case produces a nonzero exit after writing the CSV. To capture fresh local fixtures, remove the replay variable. Set PAINT_CHROMIUM or PAINT_FIREFOX to a browser executable or provide the Playwright CLI and its WebKit build. Only use bundled trusted fixtures for captures. The isolated Chromium test environment supported a separate opt-in CI switch. Leave it unset on desktop systems.

## 4. Damage and texture reuse

An 80-position sequence of nested scroll changes matched fully recomputed CPU frames exactly. In [the demo replay](tile-report.json) the 1184 × 768 viewport spans 60 screen tiles. The first frame drew all 60, the unchanged frame redrew zero, a horizontal card move redrew 36, and an inner list scroll redrew 20. When the list reached its boundary, scrolling continued on the root. This is workload-specific. A large page movement can affect almost the entire viewport. The GPU uses visible texture reuse and full redraws. The CPU damage counts do not measure GPU render cost. Repeated GPU draws without changes required zero additional source image uploads.

## 5. Interoperability

The included [page texture](../examples/assets/page.png) and additional illustrated panels came from the standalone painter. A separate test loaded Component 7's 16-bit BT.2020 PQ orbit sample, scrolled to (200,100) and exported an 800 × 520 crop. Peak premultiplied RGB was 4.977 times reference white. [FFprobe](outputs.txt) identified full-range BT.2020 PQ RGBA16 PNG and linear float32 EXR. The small GIF records 118 CPU-rendered frames over 8.52 seconds. The recording illustrates interactions. Its playback speed is independent of rendering throughput.

### Scope

This release handles 2D affine layers, isolated opacity groups, uniform rounded clips and already-painted surfaces. It does not implement the complete CSS stacking algorithm, arbitrarily shaped masks, backdrop filtering, 3D depth sorting, partial texture uploads, out-of-process frames, a DOM, layout, network access or website navigation. Such content must be resolved by the host or flattened by a painter. GPU assets currently enter through pixel or PNG buffers. Full cross-component zero-copy texture sharing is outstanding.

### Design references

[CSS Overscroll Behavior](https://www.w3.org/TR/css-overscroll-1/) · [CSS Scroll Snap](https://www.w3.org/TR/css-scroll-snap-1/) · [Chromium compositor overview](https://chromium.googlesource.com/chromium/src/+/main/cc/README.md)

