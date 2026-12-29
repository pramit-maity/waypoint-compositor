//! Reproductions for the follow-up review of the standalone compositor.
use browser_compositor::*;
use serde_json::{Value, json};

fn doc(v: Value) -> Document {
    Scene::read(&serde_json::to_vec(&v).unwrap())
        .unwrap()
        .prepare(&Assets::default())
        .unwrap()
}
fn page() -> Document {
    doc(json!({"width":200,"height":200,"root":{"content":[200,1600]}}))
}
fn update(c: &mut Compositor, d: Document) {
    c.mailbox().submit(c.epoch() + 1, d).unwrap();
    assert!(c.activate().unwrap());
}
#[test]
fn smooth_scroll_survives_commit() {
    let mut c = Compositor::new(page());
    c.scroll_to("root", [0., 400.], true).unwrap();
    c.tick(130.).unwrap();
    update(&mut c, page());
    c.tick(130.).unwrap();
    assert_eq!(c.offset("root"), Some([0., 400.]));
}
#[test]
fn drag_survives_commit() {
    let mut c = Compositor::new(page());
    c.begin_drag([100., 150.]).unwrap();
    update(&mut c, page());
    c.drag_to([100., 50.], 50.).unwrap();
    assert_eq!(c.offset("root"), Some([0., 100.]));
}
#[test]
fn momentum_survives_commit() {
    let mut c = Compositor::new(page());
    c.begin_drag([100., 150.]).unwrap();
    c.drag_to([100., 50.], 50.).unwrap();
    c.end_drag(true);
    update(&mut c, page());
    c.tick(50.).unwrap();
    assert!(c.offset("root").unwrap()[1] > 100.);
}
#[test]
fn retained_and_new_layers_have_independent_clocks() {
    let a =
        json!({"id":"a","rect":[0,0,20,20],"animation":{"duration_ms":100,"translate":[120,0]}});
    let b =
        json!({"id":"b","rect":[0,50,20,20],"animation":{"duration_ms":100,"translate":[120,0]}});
    let mut c = Compositor::new(doc(json!({"layers":[a]})));
    c.tick(50.).unwrap();
    update(&mut c, doc(json!({"layers":[a,b]})));
    let p = c.plan().unwrap();
    assert_eq!(p.hit([65., 5.]).unwrap().id, "a");
    assert_eq!(p.hit([5., 55.]).unwrap().id, "b");
    c.tick(50.).unwrap();
    assert!(c.active());
    assert_eq!(c.plan().unwrap().hit([65., 55.]).unwrap().id, "b");
    c.tick(50.).unwrap();
    assert!(!c.active());
}
#[test]
fn failed_composition_does_not_replace_the_active_document() {
    let mut c = Compositor::new(page());
    c.scroll_to("root", [0., 200.], false).unwrap();
    let bad = doc(
        json!({"layers":[{"id":"a","rect":[0,0,10,10],"transform":[100000,0,0,100000,0,0],
        "children":[{"id":"b","rect":[0,0,10,10],"transform":[100000,0,0,100000,0,0]}]}]}),
    );
    assert!(Compositor::new(bad.clone()).plan().is_err());
    c.mailbox().submit(1, bad).unwrap();
    assert!(c.activate().is_err());
    assert_eq!(c.epoch(), 0);
    assert!(c.plan().is_ok());
    assert_eq!(c.offset("root"), Some([0., 200.]));
    c.mailbox().submit(2, page()).unwrap();
    assert!(c.activate().unwrap());
}
#[test]
fn nested_drag_keeps_handing_off_after_port_leaves_view() {
    let mut c = Compositor::new(doc(
        json!({"width":200,"height":200,"root":{"content":[200,1200]},
        "layers":[{"id":"inner","rect":[0,0,100,80],"scroll":{"content":[100,100]}}]}),
    ));
    c.begin_drag([40., 70.]).unwrap();
    c.drag_to([40., -50.], 100.).unwrap();
    assert_eq!(c.offset("root"), Some([0., 100.]));
    c.drag_to([40., -100.], 100.).unwrap();
    assert_eq!(c.offset("root"), Some([0., 150.]));
}
fn snapping() -> Document {
    doc(
        json!({"width":200,"height":200,"root":{"content":[200,1200],"snap_y":[0,200,400,600,800,1000]}}),
    )
}
#[test]
fn deferred_snap_survives_commit() {
    let mut c = Compositor::new(snapping());
    c.wheel([40., 40.], [0., 165.]).unwrap();
    c.tick(70.).unwrap();
    update(&mut c, snapping());
    c.tick(220.).unwrap();
    assert_eq!(c.offset("root"), Some([0., 200.]));
}
#[test]
fn late_frame_finishes_inertia_and_snap() {
    let run = |count| {
        let mut c = Compositor::new(snapping());
        c.begin_drag([40., 150.]).unwrap();
        c.drag_to([40., 50.], 50.).unwrap();
        c.end_drag(true);
        for _ in 0..count {
            c.tick(2000. / count as f32).unwrap();
        }
        (c.offset("root"), c.active())
    };
    assert_eq!(run(1), run(200));
}
#[test]
fn reject_truncated_sdr_png() {
    let data = Frame::rgba8(1, 1, &[255; 4])
        .unwrap()
        .sdr_png(0., false)
        .unwrap();
    Frame::png(&data).unwrap();
    assert!(Frame::png(&data[..data.len() - 12]).is_err());
}
#[test]
fn reject_truncated_hdr_png() {
    let data = Frame::rgba8(1, 1, &[255; 4]).unwrap().hdr_png().unwrap();
    Frame::png(&data).unwrap();
    assert!(Frame::decode_pq(&data[..data.len() - 12]).is_err());
}
#[test]
fn reject_signed_hex_channels() {
    let scene = Scene {
        background: "#12+f00".into(),
        ..Scene::default()
    };
    assert!(scene.prepare(&Assets::default()).is_err());
}
#[test]
fn require_valid_png_end_chunk() {
    let frame = Frame::rgba8(1, 1, &[255; 4]).unwrap();
    for mut bytes in [frame.sdr_png(0., false).unwrap(), frame.hdr_png().unwrap()] {
        let last = bytes.len() - 1;
        assert!(Frame::png(&bytes[..last]).is_err());
        bytes[last] ^= 1;
        assert!(Frame::png(&bytes).is_err());
    }
}
#[test]
fn changes_to_a_single_animation_reset_only_that_clock() {
    let scene = |dx| {
        doc(
            json!({"layers":[{"id":"a","rect":[0,0,20,20],"animation":{"duration_ms":100,"translate":[120,0]}},
      {"id":"b","rect":[0,50,20,20],"animation":{"duration_ms":100,"translate":[dx,0]}}]}),
        )
    };
    let mut c = Compositor::new(scene(120));
    c.tick(50.).unwrap();
    update(&mut c, scene(130));
    let p = c.plan().unwrap();
    assert_eq!(p.hit([65., 5.]).unwrap().id, "a");
    assert_eq!(p.hit([5., 55.]).unwrap().id, "b");
}
#[test]
fn repeat_does_not_lose_subframe_time_on_a_long_lived_tab() {
    let mut c = Compositor::new(doc(
        json!({"layers":[{"id":"a","rect":[0,0,10,10],"animation":{"duration_ms":10,"translate":[120,0],"repeat":true}}]}),
    ));
    c.tick(86_400_000.).unwrap();
    c.tick(5.).unwrap();
    assert_eq!(c.plan().unwrap().hit([65., 5.]).unwrap().id, "a");
}
#[test]
fn a_clipped_ancestor_does_not_interrupt_capture() {
    let mut c = Compositor::new(doc(
        json!({"width":200,"height":200,"root":{"content":[200,1200]},
        "layers":[{"id":"mask","rect":[0,0,100,80],"clip":true,"children":[
        {"id":"inner","rect":[0,0,100,80],"scroll":{"content":[100,100]}}]}]}),
    ));
    c.begin_drag([40., 70.]).unwrap();
    c.drag_to([40., -50.], 100.).unwrap();
    assert_eq!(c.offset("root"), Some([0., 100.]));
    c.drag_to([40., -100.], 100.).unwrap();
    assert_eq!(c.offset("root"), Some([0., 150.]));
    c.drag_to([40., -75.], 100.).unwrap();
    assert_eq!(c.offset("inner"), Some([0., 0.]));
    assert_eq!(c.offset("root"), Some([0., 145.]));
}
#[test]
fn insertion_during_smooth_scroll_moves_both_endpoints() {
    let d = |y| {
        doc(
            json!({"width":200,"height":200,"root":{"content":[200,1200],"anchor":"row"},
        "layers":[{"id":"row","rect":[0,y,100,20]}]}),
        )
    };
    let mut c = Compositor::new(d(250));
    c.scroll_to("root", [0., 400.], true).unwrap();
    c.tick(130.).unwrap();
    update(&mut c, d(310));
    assert_eq!(c.offset("root"), Some([0., 260.]));
    c.tick(130.).unwrap();
    assert_eq!(c.offset("root"), Some([0., 460.]));
}
#[test]
fn shrink_during_smooth_scroll_keeps_offsets_in_bounds() {
    let mut c = Compositor::new(page());
    c.scroll_to("root", [0., 800.], true).unwrap();
    c.tick(45.).unwrap();
    update(&mut c, doc(json!({"root":{"content":[200,350]}})));
    for _ in 0..26 {
        c.tick(10.).unwrap();
        assert!(c.offset("root").unwrap()[1] <= 150.);
    }
    assert_eq!(c.offset("root"), Some([0., 150.]));
}
#[test]
fn removed_port_releases_capture_and_inertia() {
    for fling in [false, true] {
        let mut c = Compositor::new(doc(
            json!({"layers":[{"id":"old","rect":[0,0,100,100],"scroll":{"content":[100,600]}}]}),
        ));
        c.begin_drag([30., 85.]).unwrap();
        c.drag_to([30., 35.], 15.).unwrap();
        if fling {
            c.end_drag(true);
        }
        update(&mut c, page());
        c.drag_to([30., 5.], 15.).unwrap();
        c.tick(50.).unwrap();
        assert_eq!(c.offset("old"), None);
        assert_eq!(c.offset("root"), Some([0.; 2]));
        assert!(!c.active());
    }
}
#[test]
fn repeated_resize_and_zoom_notifications_do_not_cancel_motion() {
    let mut c = Compositor::new(page());
    c.scroll_to("root", [0., 400.], true).unwrap();
    c.tick(130.).unwrap();
    c.resize(200, 200).unwrap();
    c.zoom_at([50., 50.], 1.).unwrap();
    c.tick(130.).unwrap();
    assert_eq!(c.offset("root"), Some([0., 400.]));
}
#[test]
fn changing_scrollbar_length_updates_a_captured_thumb() {
    let scene = |h| doc(json!({"width":240,"height":200,"root":{"content":[240,h],"bars":true}}));
    let mut c = Compositor::new(scene(800));
    assert!(c.begin_drag([234., 16.]).unwrap().id.contains("thumb"));
    update(&mut c, scene(400));
    c.drag_to([234., 88.], 20.).unwrap();
    assert!((c.offset("root").unwrap()[1] - 150.).abs() < 0.01);
    update(&mut c, scene(180));
    c.drag_to([234., 100.], 20.).unwrap();
    assert_eq!(c.offset("root"), Some([0., 0.]));
}
#[test]
fn release_distance_is_independent_of_frame_rate() {
    let run = |count| {
        let mut c = Compositor::new(page());
        c.begin_drag([40., 150.]).unwrap();
        c.drag_to([40., 50.], 50.).unwrap();
        c.end_drag(true);
        for _ in 0..count {
            c.tick(2000. / count as f32).unwrap();
        }
        assert!(!c.active());
        c.offset("root").unwrap()[1]
    };
    for count in [2, 10, 30, 60, 120, 240] {
        assert!((run(count) - run(1)).abs() < 0.002);
    }
}
#[test]
fn commits_reusing_a_layer_keep_cached_and_repainted_pixels_equal() {
    let scene = |color: &str| {
        doc(json!({"width":260,"height":80,"layers":[
        {"id":"a","rect":[2,5,30,25],"color":color,
        "animation":{"duration_ms":360,"translate":[200,0],"repeat":true,"alternate":true}}]}))
    };
    let mut c = Compositor::new(scene("#123456"));
    let mut tiles = Tiles::default();
    for n in 1..=60 {
        c.tick(12.).unwrap();
        if n % 4 == 0 {
            update(
                &mut c,
                scene(if n % 8 == 0 { "#123456" } else { "#559911" }),
            );
        }
        let p = c.plan().unwrap();
        let cached = tiles.render(&p).unwrap();
        let full = Tiles::default().render(&p).unwrap();
        assert!(cached.pixels() == full.pixels(), "stale tile on frame {n}");
        if n == 30 {
            assert_eq!(p.hit([208., 10.]).unwrap().id, "a");
        }
    }
}
