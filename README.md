![Waypoint Compositor · component 08 · 0.5.0 · Painted layers → Clip + blend → Visible frame](media/route.svg)

[Waypoint Browser](https://github.com/pramit-maity/waypoint-browser)  ·  [Where this fits](https://github.com/pramit-maity/waypoint-browser/tree/v0.5.0/components/browser-compositor)  ·  [Source](src/plan.rs)  ·  [Try it](#try-it)

# Compositor

**Combine painted layers and track scrolling.** Scrolling changes which pixels are visible. The compositor tracks offsets separately from painted images, plans tiles and blends the viewport over the page canvas. Waypoint also uses it to produce masks for tab labels.

![Scrolling the journal and its nested list in the compositor demo](examples/tour.gif)

*Scrolling the journal and its nested list in the compositor demo.*

## Try it

From this repository’s root, use Rust 1.100.1 with Cargo and the platform build tools. The first build needs registry access.

```sh
cargo run --locked --bin compositor -- --demo --backend cpu --scroll root:0,542 --out journal.png
```

Set the scroll offset to `root:0,0` and choose a different output name. Compare the fixed controls with the moving journal contents.

Run the library tests with `cargo test --locked --lib`.

## Why Rust here

Rust separates retained image data from mutable scroll state. A frame plan can refer to existing layers while the tile planner identifies areas that need work.

## Limits in 0.5.0

The desktop window uses egui and OpenGL for presentation. Its page compositor follows the SDR path. Hardware and HDR options in the standalone viewer do not apply to every browser frame.

## Read the code

Start with [`src/plan.rs`](src/plan.rs) and [`src/scroll.rs`](src/scroll.rs). The [original component guide](COMPONENT.md) preserves earlier examples and verification notes. Its references to bundled executables and previous version numbers describe the earlier distribution. This repository contains source.

**AI-assisted development** · Waypoint used AI assistance for implementation, integration and documentation. This component is the `v0.5.0` snapshot of the matching folder in the browser repository.

[← Paint engine](https://github.com/pramit-maity/waypoint-paint)  ·  [All twelve components](https://github.com/pramit-maity/waypoint-browser#components)  ·  [Desktop shell →](https://github.com/pramit-maity/waypoint-shell)
