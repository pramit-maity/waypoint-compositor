use browser_compositor::*;
use serde_json::{Value, json};
fn doc(v: Value) -> Document {
    Scene::read(&serde_json::to_vec(&v).unwrap())
        .unwrap()
        .prepare(&Assets::default())
        .unwrap()
}
fn compositor(v: Value) -> Compositor {
    Compositor::new(doc(v))
}
fn portal(x: &str, y: &str) -> Compositor {
    compositor(
        json!({"width":320,"height":220,"root":{"content":[500,900]},"layers":[
 {"id":"box","rect":[20,20,160,120],"scroll":{"content":[200,240],"overscroll":[x,y]},
 "children":[{"id":"child","rect":[5,10,150,98],"color":"#0077ff"}]}]}),
    )
}
fn basic() -> Compositor {
    compositor(json!({"width":320,"height":220,"root":{"content":[1200,2300]}}))
}
#[test]
fn child_first_then_parent() {
    let mut c = portal("auto", "auto");
    c.wheel([50., 50.], [70., 145.]).unwrap();
    assert_eq!(c.offset("box"), Some([40., 120.]));
    assert_eq!(c.offset("root"), Some([30., 25.]));
}
#[test]
fn contain_one_axis() {
    let mut c = portal("contain", "auto");
    c.wheel([50., 50.], [80., 160.]).unwrap();
    assert_eq!(c.offset("root"), Some([0., 40.]));
}
#[test]
fn block_handoff() {
    let mut c = portal("none", "none");
    assert_eq!(c.wheel([55., 55.], [150., 600.]).unwrap(), [0.; 2]);
    assert_eq!(c.offset("root"), Some([0.; 2]));
}
#[test]
fn root_remainder() {
    let mut c = basic();
    assert_eq!(c.wheel([100., 100.], [-20., 2100.]).unwrap(), [-20., 20.]);
}
#[test]
fn localized_scroll_in_rotated_panel() {
    let mut c = compositor(
        json!({"width":300,"height":300,"layers":[{"id":"rotated","rect":[50,50,200,200],"transform":[0,1,-1,0,0,0],"scroll":{"content":[200,500]}}]}),
    );
    c.wheel([110., 130.], [-100., 0.]).unwrap();
    assert_eq!(c.offset("rotated"), Some([0., 100.]))
}
#[test]
fn transformed_hit_coordinates() {
    let mut c = portal("auto", "auto");
    c.scroll_to("box", [0., 15.], false).unwrap();
    let h = c.plan().unwrap().hit([35., 25.]).unwrap();
    assert_eq!(h.id, "child");
    assert_eq!(h.port, "box");
    assert_eq!(h.local, [10., 10.]);
}
#[test]
fn nested_hit_respects_clipping() {
    let mut c = portal("auto", "auto");
    c.scroll_to("box", [25., 30.], false).unwrap();
    assert_eq!(c.plan().unwrap().hit([15., 10.]).unwrap().id, "root")
}
#[test]
fn fixed_and_sticky() {
    let mut c = compositor(
        json!({"width":400,"height":250,"root":{"content":[400,760]},"layers":[
 {"id":"header","rect":[0,0,400,26],"position":"fixed","z":4},
 {"id":"sticky","rect":[0,170,400,40],"position":"sticky","inset":[30,null,null,null]}]}),
    );
    c.scroll_to("root", [0., 210.], false).unwrap();
    let plan = c.plan().unwrap();
    assert_eq!(plan.hit([17., 16.]).unwrap().id, "header");
    assert_eq!(plan.hit([18., 33.]).unwrap().id, "sticky");
}
#[test]
fn root_clamps_after_resize() {
    let mut c = basic();
    c.scroll_to("root", [5000., 5000.], false).unwrap();
    assert_eq!(c.offset("root"), Some([880., 2080.]));
    c.resize(1000, 2100).unwrap();
    assert_eq!(c.offset("root"), Some([200., 200.]));
}
#[test]
fn smooth_scrolling_lands_exactly() {
    let mut c = basic();
    c.scroll_to("root", [350., 500.], true).unwrap();
    c.tick(130.).unwrap();
    assert_eq!(c.offset("root"), Some([175., 250.]));
    c.tick(130.).unwrap();
    assert_eq!(c.offset("root"), Some([350., 500.]));
    assert!(!c.active());
}
#[test]
fn smooth_interrupted_by_wheel() {
    let mut c = basic();
    c.scroll_to("root", [0., 600.], true).unwrap();
    c.tick(130.).unwrap();
    c.wheel([50., 60.], [0., -100.]).unwrap();
    c.tick(500.).unwrap();
    assert_eq!(c.offset("root"), Some([0., 200.]));
}
#[test]
fn instant_when_reduced() {
    let mut c = basic();
    c.reduce_motion(true);
    c.scroll_to("root", [100., 400.], true).unwrap();
    assert!(!c.active());
    assert_eq!(c.offset("root"), Some([100., 400.]))
}
#[test]
fn mandatory_snap_after_gesture() {
    let mut c = compositor(
        json!({"width":300,"height":200,"root":{"content":[1600,200],"snap_x":[0,250,610]}}),
    );
    c.wheel([5., 5.], [160., 0.]).unwrap();
    assert_eq!(c.offset("root"), Some([160., 0.]));
    c.tick(100.).unwrap();
    assert_eq!(c.offset("root"), Some([160., 0.]));
    c.tick(250.).unwrap();
    assert_eq!(c.offset("root"), Some([250., 0.]));
}
#[test]
fn proximity_snap() {
    let mut c =
        compositor(json!({"root":{"content":[900,1600],"snap_y":[0,300,600],"proximity":12}}));
    c.scroll_to("root", [0., 219.], false).unwrap();
    assert_eq!(c.offset("root"), Some([0., 219.]));
    c.scroll_to("root", [0., 290.], false).unwrap();
    assert_eq!(c.offset("root"), Some([0., 300.]));
}
#[test]
fn reveal_nearest() {
    let mut c = basic();
    c.scroll_into_view("root", [400., 320., 50., 43.], false)
        .unwrap();
    assert_eq!(c.offset("root"), Some([130., 143.]));
    c.scroll_into_view("root", [20., 190., 12., 12.], false)
        .unwrap();
    assert_eq!(c.offset("root"), Some([20., 143.]));
}
#[test]
fn zoom_keeps_world_point() {
    let mut c = basic();
    c.scroll_to("root", [101.5, 412.25], false).unwrap();
    c.zoom_at([75., 141.], 2.).unwrap();
    assert_eq!(c.offset("root"), Some([139., 482.75]));
    c.zoom_at([75., 141.], 1.).unwrap();
    assert_eq!(c.offset("root"), Some([101.5, 412.25]))
}
#[test]
fn zoom_wheel_in_screen_pixels() {
    let mut c = basic();
    c.zoom_at([0., 0.], 2.).unwrap();
    c.wheel([22., 30.], [4.5, 31.]).unwrap();
    assert_eq!(c.offset("root"), Some([2.25, 15.5]))
}
#[test]
fn pointer_capture_leaves_port() {
    let mut c = portal("auto", "auto");
    c.begin_drag([40., 105.]).unwrap();
    c.drag_to([40., -55.], 32.).unwrap();
    c.end_drag(false);
    assert_eq!(c.offset("box"), Some([0., 120.]));
    assert_eq!(c.offset("root"), Some([0., 40.]));
}
#[test]
fn dragging_scrollbar() {
    let mut c =
        compositor(json!({"width":240,"height":200,"root":{"content":[240,800],"bars":true}}));
    let hit = c.begin_drag([234., 16.]).unwrap();
    assert!(hit.id.contains("thumb"));
    c.drag_to([234., 88.], 20.).unwrap();
    c.end_drag(true);
    assert!((c.offset("root").unwrap()[1] - 300.).abs() < 0.01);
}
fn fling() -> Compositor {
    let mut c = basic();
    c.begin_drag([120., 150.]).unwrap();
    c.drag_to([120., 126.], 16.).unwrap();
    c.end_drag(true);
    c
}
#[test]
fn momentum_does_not_depend_on_display_rate() {
    let (mut a, mut b) = (fling(), fling());
    a.tick(120.).unwrap();
    for _ in 0..12 {
        b.tick(10.).unwrap()
    }
    let y = |c: &Compositor| c.offset("root").unwrap()[1];
    assert!(y(&a) > 24.);
    assert!((y(&a) - y(&b)).abs() < 0.001);
}
#[test]
fn stop_momentum() {
    let mut c = fling();
    c.tick(80.).unwrap();
    let y = c.offset("root");
    c.begin_drag([10., 10.]).unwrap();
    c.tick(200.).unwrap();
    assert_eq!(y, c.offset("root"))
}
#[test]
fn latest_complete_commit_wins() {
    let mut c = basic();
    let tx = c.mailbox();
    let next = doc(json!({"root":{"content":[1500,840]}}));
    let third = doc(json!({"root":{"content":[1000,1000]}}));
    std::thread::spawn(move || {
        tx.submit(1, next.clone()).unwrap();
        tx.submit(3, third).unwrap();
        assert!(tx.submit(2, next).is_err())
    })
    .join()
    .unwrap();
    assert_eq!(c.epoch(), 0);
    assert!(c.activate().unwrap());
    assert!(!c.activate().unwrap());
    assert_eq!(c.epoch(), 3);
    assert_eq!(c.bounds("root"), Some([680., 780.]));
}
#[test]
fn anchor_stays_on_screen() {
    let scene = |y: i32| {
        doc(
            json!({"width":200,"height":100,"root":{"content":[200,1300],"anchor":"text"},"layers":[{"id":"text","rect":[10,y,150,35]}]}),
        )
    };
    let mut c = Compositor::new(scene(300));
    c.scroll_to("root", [0., 280.], false).unwrap();
    c.mailbox().submit(1, scene(350)).unwrap();
    c.activate().unwrap();
    assert_eq!(c.offset("root"), Some([0., 330.]));
    assert_eq!(c.plan().unwrap().hit([15., 25.]).unwrap().id, "text");
}
#[test]
fn validation_errors_leave_state_unchanged() {
    let mut c = basic();
    let before = c.offsets();
    assert!(c.zoom_at([0., 0.], f32::NAN).is_err());
    assert!(c.resize(0, 1).is_err());
    assert!(c.tick(-1.).is_err());
    assert!(c.wheel([0., 0.], [0., f32::INFINITY]).is_err());
    assert!(c.scroll_to("x", [0., 1.], false).is_err());
    assert_eq!(before, c.offsets());
}
