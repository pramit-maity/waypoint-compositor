use std::{fs, path::PathBuf, process::Command};
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let name = std::env::temp_dir().join(format!(
            "test-compositor-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&name).unwrap();
        Self(name)
    }
    fn run(&self, args: &[&str]) -> bool {
        Command::new(env!("CARGO_BIN_EXE_compositor"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
            .status
            .success()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn smoke() {
    let s = Scratch::new();
    assert!(s.run(&["--self-test"]));
    assert!(s.run(&["--help"]))
}
#[test]
fn protect_inputs_and_outputs() {
    let s = Scratch::new();
    let page = s.0.join("a.json");
    fs::write(&page, "{}").unwrap();
    assert!(!s.run(&["--scene", "a.json", "--out", "./a.json", "--force"]));
    assert_eq!(fs::read_to_string(&page).unwrap(), "{}");
    fs::write(s.0.join("page.png"), "already here").unwrap();
    assert!(!s.run(&["--demo", "--out", "page.png"]));
    assert_eq!(
        fs::read_to_string(s.0.join("page.png")).unwrap(),
        "already here"
    );
    assert!(!s.run(&["--demo", "--out", "x.png", "--hdr", "./x.png", "--force"]));
    assert!(!s.0.join("x.png").exists());
}
#[test]
fn events_and_damage() {
    let s = Scratch::new();
    fs::write(
        s.0.join("actions.json"),
        include_bytes!("../examples/actions.json"),
    )
    .unwrap();
    assert!(s.run(&[
        "--demo",
        "--backend",
        "cpu",
        "--events",
        "actions.json",
        "--report",
        "report.json"
    ]));
    let r: serde_json::Value =
        serde_json::from_slice(&fs::read(s.0.join("report.json")).unwrap()).unwrap();
    assert_eq!(r["cpu_tile_probes"][1]["damage"]["redrawn"], 0);
    assert_eq!(r["hits"][0]["hit"]["id"], "masthead");
    assert_eq!(r["hits"][1]["hit"]["id"], "story-2");
    assert_eq!(r["offsets"]["stories"][0], 374.0);
    assert_eq!(r["offsets"]["routes"][1], 380.0);
    assert_eq!(r["offsets"]["root"][1], 982.0);
}
#[test]
fn malformed_cli_rejected() {
    let s = Scratch::new();
    for args in [
        vec!["--bogus"],
        vec!["--demo", "--demo"],
        vec!["--demo", "--backend", "oops", "--out", "out.png"],
        vec![
            "--demo",
            "--ss",
            "0",
            "--backend",
            "cpu",
            "--out",
            "out.png",
        ],
        vec!["--demo", "--scroll", "missing:1,2", "--out", "out.png"],
    ] {
        assert!(!s.run(&args))
    }
}
#[test]
fn read_paint_output_and_export() {
    let s = Scratch::new();
    fs::write(
        s.0.join("page.png"),
        include_bytes!("../examples/assets/page.png"),
    )
    .unwrap();
    assert!(s.run(&[
        "--page",
        "page.png",
        "--size",
        "320,280",
        "--scroll",
        "root:120,95",
        "--backend",
        "cpu",
        "--out",
        "sdr.png",
        "--hdr",
        "hdr.png",
        "--exr",
        "linear.exr"
    ]));
    for n in ["sdr.png", "hdr.png"] {
        let f = browser_compositor::Frame::png(&fs::read(s.0.join(n)).unwrap()).unwrap();
        assert_eq!((f.width(), f.height()), (320, 280))
    }
    assert_eq!(
        fs::read(s.0.join("linear.exr")).unwrap()[..4],
        [118, 47, 49, 1]
    );
}
#[test]
fn force_cannot_overwrite_a_hard_link_to_the_source() {
    let s = Scratch::new();
    let path = s.0.join("document.json");
    let original = br#"{"width":4,"height":4}"#;
    fs::write(&path, original).unwrap();
    fs::hard_link(&path, s.0.join("output.png")).unwrap();
    let ok = s.run(&[
        "--scene",
        "document.json",
        "--backend",
        "cpu",
        "--out",
        "output.png",
        "--force",
    ]);
    assert_eq!(fs::read(path).unwrap(), original);
    assert!(!ok);
}
#[test]
fn force_rejects_linked_outputs_before_writing_either() {
    let s = Scratch::new();
    let path = s.0.join("result.png");
    fs::write(&path, "unchanged").unwrap();
    fs::hard_link(&path, s.0.join("other.png")).unwrap();
    assert!(!s.run(&[
        "--demo",
        "--size",
        "8,8",
        "--backend",
        "cpu",
        "--out",
        "result.png",
        "--hdr",
        "other.png",
        "--force"
    ]));
    assert_eq!(fs::read_to_string(path).unwrap(), "unchanged");
}
#[test]
fn force_replaces_an_independent_output_without_trailing_bytes() {
    let s = Scratch::new();
    let path = s.0.join("page.png");
    fs::write(&path, [1; 4096]).unwrap();
    fs::write(s.0.join("s.json"), r#"{"width":3,"height":4}"#).unwrap();
    assert!(s.run(&[
        "--scene",
        "s.json",
        "--backend",
        "cpu",
        "--out",
        "page.png",
        "--force"
    ]));
    let bytes = fs::read(path).unwrap();
    assert!(bytes.ends_with(&[0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82]));
    let frame = browser_compositor::Frame::png(&bytes).unwrap();
    assert_eq!((frame.width(), frame.height()), (3, 4));
}
