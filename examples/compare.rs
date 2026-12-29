//! Isolated local CSS and fragment-scroll references. No site access or scripts.
use browser_compositor::*;
use serde::Deserialize;
use std::{env, fs, process::Command};
#[derive(Deserialize)]
struct Case {
    name: String,
    html: String,
    scene: Scene,
}
fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let engine = env::var("PAINT_ENGINE").unwrap_or("chromium".into());
    let out = env::args().nth(1).ok_or("pass output.csv")?;
    let cases: Vec<Case> = serde_json::from_str(include_str!("cases.json"))?;
    let dir = env::temp_dir().join(format!(
        "compositor-fixture-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&dir)?;
    let (width, height) = (960u32, 144u32 * (cases.len() as u32).div_ceil(5));
    let dpr = 1f32;
    let mut html = String::from(
        "<!doctype html><meta charset=utf-8><style>*{margin:0;border:0}html{overflow:hidden}iframe{position:absolute;width:192px;height:144px}</style>",
    );
    for (i, c) in cases.iter().enumerate() {
        let x = i % 5 * 192;
        let y = i / 5 * 144;
        let anchor = if c.html.contains("id=\"jump\"") {
            "#jump"
        } else {
            ""
        };
        fs::write(
            dir.join(format!("f{i}.html")),
            format!(
                "<!doctype html><meta charset=utf-8><style>*{{margin:0;border:0}}html{{overflow:hidden;background:white}}</style>{}",
                c.html
            ),
        )?;
        html += &format!("<iframe style='left:{x}px;top:{y}px' src='f{i}.html{anchor}'></iframe>");
    }
    fs::write(dir.join("cases.html"), html)?;
    let input = dir.join("cases.html").canonicalize()?;
    let url = if cfg!(windows) {
        format!(
            "file:///{}",
            input
                .display()
                .to_string()
                .trim_start_matches(r"\\?\")
                .replace('\\', "/")
        )
    } else {
        format!("file://{}", input.display())
    };
    let shot = dir.join("reference.png");
    if let Some(existing) = env::var_os("PAINT_REPLAY") {
        fs::copy(existing, &shot)?;
    } else {
        let out = match engine.as_str() {
            "firefox" => {
                let profile = dir.join("profile");
                fs::create_dir(&profile)?;
                fs::write(
                    profile.join("user.js"),
                    r#"user_pref("layout.css.devPixelsPerPx","1.0");
user_pref("browser.shell.checkDefaultBrowser",false);
user_pref("datareporting.policy.dataSubmissionEnabled",false);
user_pref("browser.startup.page",0);
user_pref("network.captive-portal-service.enabled",false);
user_pref("network.connectivity-service.enabled",false);"#,
                )?;
                let dims = format!(
                    "{},{}",
                    (width as f32 * dpr) as u32,
                    (height as f32 * dpr) as u32
                );
                Command::new(env::var_os("PAINT_FIREFOX").ok_or("set PAINT_FIREFOX")?)
                    .current_dir(&dir)
                    .args(["--headless", "--no-remote", "--profile"])
                    .arg(profile)
                    .args(["--window-size", &dims, "--screenshot"])
                    .arg(&shot)
                    .arg(&url)
                    .output()?
            }
            "webkit" => {
                Command::new(env::var_os("PAINT_PLAYWRIGHT").unwrap_or_else(|| "playwright".into()))
                    .current_dir(&dir)
                    .args([
                        "screenshot",
                        "--browser",
                        "webkit",
                        "--wait-for-timeout",
                        "350",
                    ])
                    .arg(format!(
                        "--viewport-size={},{}",
                        (width as f32 * dpr) as u32,
                        (height as f32 * dpr) as u32
                    ))
                    .arg(&url)
                    .arg(&shot)
                    .output()?
            }
            "chromium" => {
                let mut cmd = Command::new(
                    env::var_os("PAINT_CHROMIUM")
                        .ok_or("Set PAINT_CHROMIUM to the executable path")?,
                );
                cmd.args([
                    "--headless",
                    "--disable-gpu",
                    "--disable-background-networking",
                    "--disable-extensions",
                    "--hide-scrollbars",
                    "--no-first-run",
                    "--force-color-profile=srgb",
                    "--virtual-time-budget=1500",
                    "--run-all-compositor-stages-before-draw",
                ]);
                if env::var("PAINT_ISOLATED_CI").as_deref() == Ok("1") {
                    cmd.arg("--no-sandbox");
                }
                cmd.current_dir(&dir)
                    .arg(format!("--user-data-dir={}", dir.join("profile").display()))
                    .arg(format!("--window-size={width},{height}"))
                    .arg(format!("--force-device-scale-factor={dpr}"))
                    .arg("--screenshot=reference.png")
                    .arg(url)
                    .output()?
            }
            _ => return Err("Unknown PAINT_ENGINE".into()),
        };
        if !out.status.success() || !shot.exists() {
            return Err(String::from_utf8_lossy(&out.stderr).into_owned().into());
        }
        if let Some(copy) = env::var_os("PAINT_CAPTURE") {
            fs::copy(&shot, copy)?;
        }
    }
    let reference = Frame::png(&fs::read(&shot)?)?;
    if (reference.width(), reference.height()) != (width, height) {
        return Err("wrong capture dimensions".into());
    }
    let rgba = |f: &Frame| -> std::result::Result<Vec<u8>, Box<dyn std::error::Error>> {
        let encoded = f.sdr_png(0., false)?;
        let mut r = png::Decoder::new(&encoded[..]).read_info()?;
        let mut buf = vec![0; r.output_buffer_size()];
        r.next_frame(&mut buf)?;
        Ok(buf)
    };
    let refdata = rgba(&reference)?;
    let at = |x: usize, y: usize| 4 * (y * width as usize + x);
    let cp = at(12, 12);
    if refdata[cp..cp + 3] != [32, 76, 219] || refdata[at(11, 12)] != 255 {
        return Err("reference calibration failed".into());
    }
    let ss = env::var("COMPOSITOR_SS")
        .unwrap_or("1".into())
        .parse::<u32>()?;
    let mut gpu = Gpu::new(false)?;
    let mut report =
        String::from("case,renderer,mean_channel_error,max_channel_error,pixels_over_32,pass\n");
    let mut passed = [0; 2];
    for (i, case) in cases.into_iter().enumerate() {
        let mut c = Compositor::new(case.scene.prepare(&Assets::default())?);
        if case.name.starts_with("snap-") {
            c.scroll_to("pane", c.offset("pane").unwrap(), false)?
        }
        let p = c.plan()?;
        for (j, f) in [Tiles::default().render_ss(&p, ss)?, gpu.render_ss(&p, ss)?]
            .iter()
            .enumerate()
        {
            let bytes = rgba(f)?;
            let (mut sum, mut peaks, mut max) = (0usize, 0usize, 0u8);
            for y in 0..144 {
                for x in 0..192 {
                    let src = at(x + 192 * (i % 5), y + 144 * (i / 5));
                    let dst = 4 * (x + y * 192);
                    let diff = [0, 1, 2].map(|k| refdata[src + k].abs_diff(bytes[dst + k]));
                    sum += diff.iter().map(|v| *v as usize).sum::<usize>();
                    let peak = diff.into_iter().max().unwrap();
                    max = max.max(peak);
                    peaks += usize::from(peak > 32);
                }
            }
            let err = sum as f32 / (144. * 192. * 3.);
            let ok = err <= 2. && peaks * 100 <= 2 * 144 * 192;
            passed[j] += usize::from(ok);
            let name = if j == 0 { "cpu" } else { "gpu" };
            report += &format!("{},{name},{err:.5},{max},{peaks},{ok}\n", case.name);
            if !ok && j == 1 {
                println!("{} {err:.3} {peaks}", case.name)
            }
        }
    }
    fs::write(out, &report)?;
    fs::remove_dir_all(dir)?;
    let total = (report.lines().count() - 1) / 2;
    println!(
        "{engine} CPU {} / {total}, GPU {} / {total}",
        passed[0], passed[1]
    );
    if passed != [total; 2] {
        std::process::exit(1)
    }
    Ok(())
}
