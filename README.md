![Waypoint Compositor · component 08 · 0.5.0 · Painted layers → Clip + blend → Visible frame](media/route.svg)

[Waypoint Browser](https://github.com/pramit-maity/waypoint-browser)  ·  [Where this fits](https://github.com/pramit-maity/waypoint-browser/tree/main/components/browser-compositor)  ·  [Source](src/plan.rs)  ·  [Why Rust](#why-rust)  ·  [Try it](#try-it)  ·  [Contribute](CONTRIBUTING.md)  ·  [License](LICENSE)

# Compositor

**Combine painted layers and track scrolling.** Scrolling changes which pixels are visible. The compositor tracks offsets separately from painted images, plans tiles and blends the viewport over the page canvas. Waypoint also uses it to produce masks for tab labels.

![Scrolling the journal and its nested list in the compositor demo](examples/tour.gif)

*Scrolling the journal and its nested list in the compositor demo.*

## Why Rust

**Why redraw a whole page when only one layer moved?**

[The tile cache](src/tile.rs) divides the frame into 128-pixel tiles and compares the ordered drawing operations that affect each one. It retains the previous plan and pixel buffer, then borrows the incoming [frame plan](src/plan.rs) for each update.

Rust makes the cache the owner of the retained state. The returned `Damage` report borrows that state so callers can inspect the counts before the next mutable update.

### Why it matters

Unchanged tiles can retain their pixels. The report shows which tiles were reused, redrawn or culled, so a scrolling regression can be measured.

## Try it

From this repository’s root, use Rust 1.100.1 with Cargo and the platform build tools. The first build needs registry access.

```sh
cargo run --locked --bin compositor -- --demo --backend cpu --scroll root:0,542 --out journal.png
```

Set the scroll offset to `root:0,0` and choose a different output name. Compare the fixed controls with the moving journal contents.

Run the library tests with `cargo test --locked --lib`.

## Limits in 0.5.0

The desktop window uses egui and OpenGL for presentation. Its page compositor follows the SDR path. Hardware and HDR options in the standalone viewer do not apply to every browser frame.

## Read the code

Start with [`src/plan.rs`](src/plan.rs) and [`src/scroll.rs`](src/scroll.rs). The [original component guide](COMPONENT.md) preserves earlier examples and verification notes. Its references to bundled executables and previous version numbers describe the earlier distribution. This repository contains source.

## Contributing

Contributions are welcome. Move one layer across a tile boundary. Compare the resulting pixels with a full redraw and check the reuse counts.

[Contribution guide](CONTRIBUTING.md) · [Report an issue](https://github.com/pramit-maity/waypoint-compositor/issues) · [License](LICENSE)

**[Waypoint Community License 1.0](LICENSE)** · You can build, modify, contribute and share original Waypoint code for free with credit. Identify your changes and keep the license. Selling copies or including them in a paid product requires separate written permission. You may only claim authorship of your own work. This is a source-available license. Separate licenses continue to govern third-party material.

See this component in the [Waypoint 0.5.0 source tree](https://github.com/pramit-maity/waypoint-browser/tree/main/components/browser-compositor).

[← Paint engine](https://github.com/pramit-maity/waypoint-paint)  ·  [All twelve components](https://github.com/pramit-maity/waypoint-browser#components)  ·  [Desktop shell →](https://github.com/pramit-maity/waypoint-shell)
