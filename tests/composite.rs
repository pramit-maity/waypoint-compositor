use browser_compositor::*;
use glam::Vec4;
use serde_json::{Value, json};
fn engine(v: Value, assets: &Assets) -> Compositor {
    Compositor::new(
        Scene::read(&serde_json::to_vec(&v).unwrap())
            .unwrap()
            .prepare(assets)
            .unwrap(),
    )
}
fn plain(layers: Value) -> Compositor {
    engine(
        json!({"width":384,"height":256,"layers":layers}),
        &Assets::default(),
    )
}
fn render(c: &Compositor) -> Frame {
    Tiles::default().render(&c.plan().unwrap()).unwrap()
}
fn solid(id: &str, x: u32, c: &str) -> Value {
    json!({"id":id,"rect":[x,20,60,70],"color":c})
}
fn square(x: u32) -> Compositor {
    plain(json!([solid("a", x, "#ff0000")]))
}
fn close(a: Vec4, b: Vec4, eps: f32) {
    assert!((a - b).abs().max_element() <= eps, "{a:?} {b:?}")
}
fn crop() -> Compositor {
    let mut a = Assets::default();
    a.rgba8(
        "dots",
        3,
        1,
        &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255],
    )
    .unwrap();
    engine(
        json!({"width":125,"height":64,"layers":[{"id":"green","rect":[0,0,125,64],"image":"dots","crop":[1,0,1,1]}]}),
        &a,
    )
}
#[test]
fn texture_crop_does_not_bleed() {
    assert!(
        render(&crop())
            .pixels()
            .iter()
            .all(|p| *p == Vec4::new(0., 1., 0., 1.))
    )
}
#[test]
fn rounded_corner_hit() {
    let p = plain(json!([{"id":"round","rect":[10,10,100,100],"radius":50}]))
        .plan()
        .unwrap();
    assert_eq!(p.hit([10., 10.]).unwrap().id, "root");
    assert_eq!(p.hit([60., 60.]).unwrap().id, "round")
}
#[test]
fn topmost_ignores_pass_through_overlay() {
    let p=plain(json!([solid("base",20,"#00ff00"),{"id":"overlay","rect":[10,10,140,140],"color":"#0055ff99","pointer_events":false,"z":15}])).plan().unwrap();
    assert_eq!(p.hit([35., 35.]).unwrap().id, "base");
}
#[test]
fn negative_z_and_stable_order() {
    let p = plain(
        json!([solid("base",10,"#00ff00"),solid("same",10,"#0000ff"),{"id":"below","rect":[5,5,100,100],"z":-2,"color":"#ff0000"}]),
    );
    assert_eq!(p.plan().unwrap().hit([30., 30.]).unwrap().id, "same");
    assert_eq!(render(&p).pixel(30, 30).unwrap(), Vec4::new(0., 0., 1., 1.));
}
#[test]
fn opacity_is_applied_after_children() {
    let c = plain(
        json!([{"id":"outer","rect":[0,0,140,100],"color":"#ff0000","opacity":0.5,"children":[solid("inner",20,"#0000ff")]}]),
    );
    close(
        render(&c).pixel(30, 30).unwrap(),
        Vec4::new(0.214041, 0.214041, 1., 1.),
        0.00001,
    )
}
#[test]
fn transparent_frame() {
    let c = engine(
        json!({"width":64,"height":64,"background":"transparent","layers":[solid("color",0,"#ff000080")]}),
        &Assets::default(),
    );
    let f = render(&c);
    assert_eq!(f.pixel(2, 2), Some(Vec4::ZERO));
    close(
        f.pixel(2, 24).unwrap(),
        Vec4::new(0.50196, 0., 0., 0.50196),
        0.00001,
    );
}
#[test]
fn second_frame_no_work() {
    let mut t = Tiles::default();
    let p = square(15).plan().unwrap();
    assert_eq!(t.update(&p).unwrap().redrawn, 6);
    assert_eq!(t.update(&p).unwrap().reused, 6);
}
#[test]
fn changed_tile_only() {
    let mut t = Tiles::default();
    t.update(&square(15).plan().unwrap()).unwrap();
    assert_eq!(
        t.update(&square(25).plan().unwrap()).unwrap().rects,
        vec![[0, 0, 128, 128]]
    )
}
#[test]
fn move_invalidates_previous_and_new_bounds() {
    let mut t = Tiles::default();
    t.update(&square(10).plan().unwrap()).unwrap();
    let c = square(275);
    let f = t.render(&c.plan().unwrap()).unwrap();
    assert_eq!(t.damage().redrawn, 2);
    assert_eq!(f.pixels(), render(&c).pixels());
    assert_eq!(f.pixel(11, 31), Some(Vec4::ONE))
}
#[test]
fn opaque_cover_culls_damage() {
    let c = |x| {
        plain(
            json!([solid("hidden",x,"#cc00cc"),{"id":"cover","rect":[0,0,128,128],"color":"#123456"}]),
        )
    };
    let mut t = Tiles::default();
    t.update(&c(10).plan().unwrap()).unwrap();
    let d = t.update(&c(30).plan().unwrap()).unwrap();
    assert_eq!(d.culled, 1);
    assert_eq!(d.redrawn, 0)
}
#[test]
fn asset_replacement_invalidates_only_its_users() {
    let mut a = Assets::default();
    let mut t = Tiles::default();
    let v = json!({"width":512,"height":256,"layers":[{"id":"tile","image":"pic","rect":[2,12,64,64]}]});
    a.rgba8("pic", 1, 1, &[255, 255, 255, 255]).unwrap();
    let mut c = engine(v.clone(), &a);
    let previous = c.plan().unwrap();
    t.update(&previous).unwrap();
    a.rgba8("pic", 1, 1, &[255, 0, 0, 255]).unwrap();
    c.mailbox().submit(1, engine_doc(v, &a)).unwrap();
    c.activate().unwrap();
    let f = t.render(&c.plan().unwrap()).unwrap();
    assert_eq!(t.damage().redrawn, 1);
    assert_eq!(f.pixel(10, 13), Some(Vec4::new(1., 0., 0., 1.)));
    assert_eq!(t.render(&previous).unwrap().pixel(10, 13), Some(Vec4::ONE));
}
fn engine_doc(v: Value, a: &Assets) -> Document {
    Scene::read(&serde_json::to_vec(&v).unwrap())
        .unwrap()
        .prepare(a)
        .unwrap()
}
#[test]
fn transform_animation_and_reduced_motion() {
    let mut c = plain(
        json!([{"id":"motion","rect":[0,0,30,30],"animation":{"duration_ms":100,"translate":[120,0]}}]),
    );
    c.tick(50.).unwrap();
    assert_eq!(c.plan().unwrap().hit([61., 15.]).unwrap().id, "motion");
    c.reduce_motion(true);
    assert!(!c.active());
    assert_eq!(c.plan().unwrap().hit([121., 5.]).unwrap().id, "motion");
}
#[test]
fn rejects_bad_scenes() {
    for v in [
        json!({"width":0}),
        json!({"layers":[solid("x",0,"#ff0000"),solid("x",80,"#ff0000")]}),
        json!({"layers":[solid("root",0,"#ff0000")]}),
        json!({"layers":[solid("ok",0,"#oops")]}),
        json!({"layers":[{"id":"bad","rect":[0,0,2,2],"image":"absent"}]}),
        json!({"root":{"anchor":"missing"}}),
        json!({"layers":[{"id":"bad","rect":[0,0,-4,25]}]}),
        json!({"hello":true}),
    ] {
        assert!(
            Scene::read(&serde_json::to_vec(&v).unwrap())
                .and_then(|s| s.prepare(&Assets::default()))
                .is_err(),
            "{v}"
        );
    }
}
#[test]
fn pq_transfer_and_frame_roundtrip() {
    assert!((pq_encode(1000.) - 0.751827).abs() < 0.00001);
    let f = Frame::from_linear(1, 1, vec![Vec4::new(4., 1.5, 0.02, 0.75)]).unwrap();
    let encoded = f.hdr_png().unwrap();
    let g = Frame::png(&encoded).unwrap();
    close(f.pixels()[0], g.pixels()[0], 0.001);
    assert!(Frame::png(&encoded[..30]).is_err());
    assert!(Frame::from_linear(1, 1, vec![Vec4::NAN]).is_err());
}
#[test]
fn nested_scroll_matches_full_rebuild() {
    let mut c = engine(
        json!({"width":385,"height":291,"root":{"content":[440,1820]},"layers":[{"id":"scroller","rect":[19,105,215,172],"color":"#71aabf","radius":20,"scroll":{"content":[232,880]},"children":[solid("child",60,"#225577")]},{"id":"top","position":"fixed","rect":[0,0,385,16],"color":"#011547"}]}),
        &Assets::default(),
    );
    let mut t = Tiles::default();
    for i in 0..80 {
        c.scroll_to("root", [0., (i * 17 % 235) as f32], false)
            .unwrap();
        c.scroll_to("scroller", [0., (i * 7 % 118) as f32], false)
            .unwrap();
        let f = t.render(&c.plan().unwrap()).unwrap();
        assert_eq!(f.pixels(), render(&c).pixels(), "step {i}")
    }
}
#[test]
fn rejects_unbounded_work() {
    let c = square(0);
    let p = c.plan().unwrap();
    assert!(Tiles::default().render_ss(&p, 7).is_err());
    assert!(Frame::rgba8(4, 4, &[255]).is_err());
}
#[test]
#[ignore = "needs a Vulkan or DX12 adapter"]
fn differential_and_cache() {
    let mut g = Gpu::new(false).unwrap();
    println!("{}", g.description());
    let mut a = Assets::default();
    a.png("page", include_bytes!("../examples/assets/page.png"))
        .unwrap();
    a.png("cards", include_bytes!("../examples/assets/cards.png"))
        .unwrap();
    a.png("panel", include_bytes!("../examples/assets/panel.png"))
        .unwrap();
    a.png("routes", include_bytes!("../examples/assets/routes.png"))
        .unwrap();
    a.png("footer", include_bytes!("../examples/assets/footer.png"))
        .unwrap();
    let mut journal = Compositor::new(
        Scene::read(include_bytes!("../examples/journal.json"))
            .unwrap()
            .prepare(&a)
            .unwrap(),
    );
    let mut tile = Tiles::default();
    for y in [0., 542., 743., 980., 850.] {
        journal.scroll_to("root", [0., y], false).unwrap();
        let p = journal.plan().unwrap();
        let f = tile.render(&p).unwrap();
        let b = g.render(&p).unwrap();
        let max = f
            .pixels()
            .iter()
            .zip(b.pixels())
            .map(|(a, b)| (*a - *b).abs().max_element())
            .fold(0f32, f32::max);
        println!(
            "Journal offset {y} peak channel error {max}, {} uploads",
            g.uploads()
        );
        assert!(max < 0.015);
        let count = g.uploads();
        g.render(&p).unwrap();
        assert_eq!(g.uploads(), count);
    }
    let p = crop().plan().unwrap();
    let f = g.render(&p).unwrap();
    for &pixel in f.pixels() {
        close(pixel, Vec4::new(0., 1., 0., 1.), 0.002)
    }
    let isolated = plain(
        json!([{"id":"g","rect":[15,17,80,100],"color":"#ff0000","opacity":0.5,"children":[solid("inside",2,"#0000ff")]}]),
    );
    let p = isolated.plan().unwrap();
    let out = g.render_ss(&p, 2).unwrap();
    close(
        out.pixel(27, 41).unwrap(),
        render(&isolated).pixel(27, 41).unwrap(),
        0.003,
    );
    assert_eq!(g.cached_images(), 0)
}
#[test]
#[ignore = "needs a Vulkan or DX12 adapter"]
fn float_target_and_scrgb() {
    let mut a = Assets::default();
    let sample = Vec4::new(4., 0.5, 0.125, 1.);
    a.insert("highlight", Frame::from_linear(1, 1, vec![sample]).unwrap())
        .unwrap();
    let c = engine(
        json!({"width":127,"height":63,"layers":[{"id":"highlight","rect":[0,0,127,63],"image":"highlight"}]}),
        &a,
    );
    let p = c.plan().unwrap();
    assert!(p.linear());
    let mut gpu = Gpu::new(false).unwrap();
    let tex = gpu.render_texture(&p).unwrap();
    let f = gpu.readback(&tex, true).unwrap();
    close(f.pixel(0, 0).unwrap(), sample, 0.001);
    close(f.pixel(126, 62).unwrap(), sample, 0.001);
    gpu.compose_into(&p, &tex, true).unwrap();
    let sc = gpu.readback(&tex, true).unwrap();
    close(
        sc.pixel(61, 30).unwrap(),
        Vec4::new(10.15, 1.26875, 0.3171875, 1.),
        0.008,
    );
    assert_eq!(gpu.uploads(), 1);
}
