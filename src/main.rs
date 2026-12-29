#![forbid(unsafe_code)]
use browser_compositor::*;
use serde::Deserialize;
use std::{
    env, fs,
    io::{Read, Write},
    path::PathBuf,
    process::ExitCode,
};
#[cfg(windows)]
mod window;
type R<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const HELP: &str = r#"Browser Compositor | component 8
compositor --demo --window [--backend hardware]
compositor --demo --scroll root:0,542 --out journal.png
compositor --page painted.png --size 960,600 --out visible.png
compositor --scene file.json --image name=file.png --events actions.json --out frame.png --report stats.json
compositor --gpu-info | --gpu-test | --self-test
Options: --backend auto|hardware|gpu|cpu  --zoom FACTOR  --ss 1|2|3  --reduced-motion  --linear
         --out SDR.png  --hdr PQ.png  --exr linear.exr  --window  --scrgb  --force
In the Windows viewer use wheel, Shift+wheel, drag, Ctrl+wheel, Page Up/Down, Home, End and Esc.
"#;
fn read(path: &str, limit: usize) -> R<Vec<u8>> {
    let mut data = vec![];
    fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut data)?;
    if data.len() > limit {
        return Err("oversized input".into());
    }
    Ok(data)
}
fn demo() -> R<(Scene, Assets)> {
    let mut a = Assets::default();
    macro_rules! add {
        ($k:literal) => {
            a.png(
                $k,
                include_bytes!(concat!("../examples/assets/", $k, ".png")),
            )?
        };
    }
    add!("page");
    add!("cards");
    add!("panel");
    add!("routes");
    add!("footer");
    Ok((Scene::read(include_bytes!("../examples/journal.json"))?, a))
}
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case", deny_unknown_fields)]
enum Event {
    Scroll {
        port: String,
        to: [f32; 2],
        #[serde(default)]
        smooth: bool,
    },
    Wheel {
        at: [f32; 2],
        delta: [f32; 2],
    },
    Zoom {
        at: [f32; 2],
        scale: f32,
    },
    Resize {
        size: [u32; 2],
    },
    Tick {
        ms: f32,
    },
    Down {
        at: [f32; 2],
    },
    Move {
        at: [f32; 2],
        ms: f32,
    },
    Up {
        inertia: bool,
    },
    Reveal {
        port: String,
        rect: [f32; 4],
        #[serde(default)]
        smooth: bool,
    },
    Hit {
        at: [f32; 2],
    },
    Frame,
}
fn event(c: &mut Compositor, e: Event) -> R<Option<Hit>> {
    match e {
        Event::Scroll { port, to, smooth } => c.scroll_to(&port, to, smooth)?,
        Event::Wheel { at, delta } => {
            c.wheel(at, delta)?;
        }
        Event::Zoom { at, scale } => c.zoom_at(at, scale)?,
        Event::Resize { size: [w, h] } => c.resize(w, h)?,
        Event::Tick { ms } => c.tick(ms)?,
        Event::Down { at } => return Ok(Some(c.begin_drag(at)?)),
        Event::Move { at, ms } => c.drag_to(at, ms)?,
        Event::Up { inertia } => c.end_drag(inertia),
        Event::Reveal { port, rect, smooth } => c.scroll_into_view(&port, rect, smooth)?,
        Event::Hit { at } => return Ok(c.plan()?.hit(at)),
        Event::Frame => (),
    }
    Ok(None)
}
fn test(hardware: bool) -> R<()> {
    let mut a = Assets::default();
    a.insert(
        "white",
        Frame::from_linear(1, 1, vec![glam::Vec4::new(4., 0.5, 0., 1.)])?,
    )?;
    let d=Scene::read(br#"{"width":129,"height":65,"root":{"content":[129,200]},"layers":[{"id":"square","rect":[0,64,80,40],"image":"white"}]}"#)?;
    let mut c = Compositor::new(d.prepare(&a)?);
    let mut t = Tiles::default();
    let p = c.plan()?;
    t.update(&p)?;
    if t.update(&p)?.redrawn != 0 {
        return Err("cache mismatch".into());
    }
    let mut gpu = if hardware {
        Some(Gpu::new(true)?)
    } else {
        None
    };
    if let Some(g) = &mut gpu {
        g.render(&p)?;
    }
    c.wheel([20., 30.], [0., 60.])?;
    let p = c.plan()?;
    let f = t.render(&p)?;
    if t.damage().redrawn != 1
        || p.hit([23., 24.]).is_none_or(|h| h.id != "square")
        || f.pixel(32, 18).unwrap().x != 4.
    {
        return Err("scroll, clipping or HDR mismatch".into());
    }
    if let Some(g) = &mut gpu {
        let rendered = g.render(&p)?;
        if rendered.pixel(32, 18) != f.pixel(32, 18) || g.uploads() != 1 {
            return Err("hardware test failed".into());
        }
        println!("PASS texture reuse and HDR on {}", g.description());
    }
    let (doc, assets) = demo()?;
    let mut c = Compositor::new(doc.prepare(&assets)?);
    c.scroll_to("root", [0., 542.], false)?;
    c.wheel([350., 345.], [272., 0.])?;
    c.tick(400.)?;
    if c.offset("stories") != Some([374., 0.])
        || c.plan()?.hit([45., 55.]).unwrap().id != "masthead"
    {
        return Err("snap or fixed layer failed".into());
    }
    println!("PASS tile reuse, scroll, hit testing, HDR, snapping and fixed layers");
    Ok(())
}
fn pair<T: std::str::FromStr>(s: &str) -> R<[T; 2]>
where
    T::Err: std::error::Error + 'static,
{
    let (x, y) = s.split_once(',').ok_or("expected X,Y")?;
    Ok([x.parse()?, y.parse()?])
}
fn run() -> R<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args.is_empty() {
        #[cfg(windows)]
        return window::launch(
            {
                let (s, a) = demo()?;
                Compositor::new(s.prepare(&a)?)
            },
            "auto",
            false,
        );
        #[cfg(not(windows))]
        {
            println!("{HELP}");
            return Ok(());
        }
    }
    if args == ["--help"] || args == ["-h"] {
        println!("{HELP}");
        return Ok(());
    }
    if args == ["--gpu-info"] {
        println!("{}", Gpu::new(false)?.description());
        return Ok(());
    }
    if args == ["--gpu-test"] || args == ["--self-test"] {
        return test(args[0] == "--gpu-test");
    }
    let mut args = args.into_iter();
    let mut input = None;
    let mut assets = Assets::default();
    let mut sources = vec![];
    let mut targets = std::collections::BTreeMap::new();
    let mut backend = "auto".to_owned();
    let (mut window, mut scrgb, mut force, mut reduce, mut linear) =
        (false, false, false, false, false);
    let mut size = None;
    let mut events = vec![];
    let mut zoom = None;
    let mut ss = 1;
    while let Some(opt) = args.next() {
        let mut next = || {
            args.next()
                .ok_or_else(|| format!("missing argument for {opt}"))
        };
        match opt.as_str() {
            "--demo" if input.is_none() => {
                let (s, a) = demo()?;
                input = Some(s);
                for k in ["page", "cards", "panel", "routes", "footer"] {
                    if assets.contains(k) {
                        return Err("reserved demo image name".into());
                    }
                }
                assets.extend(&a)?
            }
            "--scene" if input.is_none() => {
                let path = next()?;
                input = Some(Scene::read(&read(&path, 8 << 20)?)?);
                sources.push(path)
            }
            "--page" if input.is_none() => {
                let path = next()?;
                let f = Frame::png(&read(&path, 128 << 20)?)?;
                let (w, h) = (f.width(), f.height());
                if assets.contains("page") {
                    return Err("reserved page image name".into());
                }
                assets.insert("page", f)?;
                sources.push(path);
                input = Some(Scene {
                    width: w.min(1184),
                    height: h.min(768),
                    root: Scroll {
                        content: [w as f32, h as f32],
                        bars: true,
                        ..Default::default()
                    },
                    layers: vec![Layer {
                        id: "page".into(),
                        rect: [0., 0., w as f32, h as f32],
                        image: Some("page".into()),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
            }
            "--image" => {
                let s = next()?;
                let (key, path) = s.split_once('=').ok_or("expected NAME=FILE")?;
                if assets.contains(key) {
                    return Err("duplicate image".into());
                }
                assets.png(key, &read(path, 128 << 20)?)?;
                sources.push(path.into())
            }
            "--scroll" => {
                let s = next()?;
                let (port, to) = s.split_once(':').ok_or("expected PORT:X,Y")?;
                events.push(Event::Scroll {
                    port: port.into(),
                    to: pair(to)?,
                    smooth: false,
                })
            }
            "--events" => {
                let path = next()?;
                events.extend(serde_json::from_slice::<Vec<Event>>(&read(
                    &path,
                    1 << 20,
                )?)?);
                sources.push(path)
            }
            "--size" => size = Some(pair(&next()?)?),
            "--ss" => ss = next()?.parse::<u32>()?,
            "--zoom" => zoom = Some(next()?.parse::<f32>()?),
            "--backend" => backend = next()?,
            "--reduced-motion" => reduce = true,
            "--linear" => linear = true,
            "--force" => force = true,
            "--window" => window = true,
            "--scrgb" => {
                window = true;
                scrgb = true;
                linear = true
            }
            "--out" | "--hdr" | "--exr" | "--report" => {
                if targets.insert(opt.clone(), next()?).is_some() {
                    return Err("duplicate output".into());
                }
            }
            _ => return Err(format!("invalid or duplicate option {opt}").into()),
        }
    }
    if !matches!(backend.as_str(), "auto" | "cpu" | "gpu" | "hardware") {
        return Err("invalid backend".into());
    }
    if targets.is_empty() && !window {
        return Err("choose an output or --window".into());
    }
    if window && (!cfg!(windows) || backend == "cpu") {
        return Err("viewer requires Windows and a GPU backend".into());
    }
    if events.len() > 4096 {
        return Err("event limit exceeded".into());
    }
    // Retain the exact handles we checked. Canonical paths alone cannot
    // distinguish hard links, and reopening a checked path could switch files.
    let mut paths = std::collections::BTreeSet::new();
    let mut existing = std::collections::BTreeMap::new();
    for path in targets.values() {
        let file = PathBuf::from(path);
        let abs = if file.try_exists()? {
            if !force {
                return Err(format!("file exists: {path} (use --force)").into());
            }
            if !file.metadata()?.is_file() {
                return Err("output must be a regular file".into());
            }
            let handle =
                same_file::Handle::from_file(fs::OpenOptions::new().write(true).open(&file)?)?;
            for source in &sources {
                if same_file::Handle::from_path(source)? == handle {
                    return Err("keep inputs and outputs distinct".into());
                }
            }
            if existing.values().any(|other| other == &handle) {
                return Err("keep outputs distinct".into());
            }
            existing.insert(path.clone(), handle);
            file.canonicalize()?
        } else {
            if file.is_symlink() {
                return Err("cannot write through a dangling link".into());
            }
            file.parent()
                .filter(|s| !s.as_os_str().is_empty())
                .unwrap_or(std::path::Path::new("."))
                .canonicalize()?
                .join(file.file_name().ok_or("invalid filename")?)
        };
        #[cfg(windows)]
        let abs = abs.to_string_lossy().to_uppercase();
        if !paths.insert(abs) {
            return Err("keep outputs distinct".into());
        }
    }
    let mut s = input.ok_or("supply --demo, --page or --scene")?;
    s.linear |= linear;
    s.reduced_motion |= reduce;
    let mut c = Compositor::new(s.prepare(&assets)?);
    if let Some([w, h]) = size {
        c.resize(w, h)?
    }
    if let Some(z) = zoom {
        c.zoom_at([0., 0.], z)?
    }
    let mut frames = vec![];
    let mut hits = vec![];
    let mut tiles = Tiles::default();
    for (i, e) in events.into_iter().enumerate() {
        if matches!(e, Event::Frame) {
            if frames.len() >= 128 {
                return Err("too many snapshots".into());
            }
            let p = c.plan()?;
            let stats = tiles.update(&p)?;
            frames.push(
                serde_json::json!({"event":i,"offsets":c.offsets(),"zoom":c.zoom(),"damage":stats}),
            );
        } else if let Some(h) = event(&mut c, e)? {
            hits.push(serde_json::json!({"event":i,"hit":h}))
        }
    }
    if !targets.is_empty() {
        let p = c.plan()?;
        let mut device = String::from("Rust CPU");
        let mut gpu = match backend.as_str() {
            "cpu" => None,
            mode => match Gpu::new(mode == "hardware") {
                Ok(g) => Some(g),
                Err(e) if mode == "auto" => {
                    eprintln!("CPU fallback: {e}");
                    None
                }
                Err(e) => return Err(e.into()),
            },
        };
        let frame = if let Some(g) = &mut gpu {
            match g.render_ss(&p, ss) {
                Ok(f) => {
                    device = g.description();
                    f
                }
                Err(e) if backend == "auto" => {
                    eprintln!("CPU fallback: {e}");
                    tiles.render_ss(&p, ss)?
                }
                Err(e) => return Err(e.into()),
            }
        } else {
            tiles.render_ss(&p, ss)?
        };
        let (w, h) = (frame.width(), frame.height());
        let peak = frame
            .pixels()
            .iter()
            .map(|p| p.truncate().max_element())
            .fold(0f32, f32::max);
        println!(
            "{w} x {h} | {} draws | {device} | peak {peak:.3}",
            p.visible_draws()
        );
        for (key, path) in targets {
            let data = match key.as_str() {
                "--out" => frame.sdr_png(0., peak > 1.001)?,
                "--hdr" => frame.hdr_png()?,
                "--exr" => frame.exr()?,
                _ => serde_json::to_vec_pretty(
                    &serde_json::json!({"device":device,"viewport":[w,h],"zoom":c.zoom(),"offsets":c.offsets(),"active":c.active(),"hits":hits,"cpu_tile_probes":frames,"texture_uploads":gpu.as_ref().map(Gpu::uploads)}),
                )?,
            };
            if let Some(handle) = existing.get_mut(&path) {
                let file = handle.as_file_mut();
                file.set_len(0)?;
                file.write_all(&data)?;
            } else {
                fs::File::create_new(path)?.write_all(&data)?;
            }
        }
    }
    #[cfg(windows)]
    if window {
        return window::launch(c, &backend, scrgb);
    }
    #[cfg(not(windows))]
    let _ = scrgb;
    Ok(())
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("compositor: {e}");
            ExitCode::FAILURE
        }
    }
}
