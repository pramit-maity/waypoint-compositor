//! Record actual scrolling output at half size, using a stable scene palette.
use browser_compositor::*;
use std::{
    env,
    fs::{File, OpenOptions},
    io::BufWriter,
};
fn pixels(t: &mut Tiles, c: &Compositor) -> Result<Vec<u8>> {
    t.update(&c.plan()?)?;
    let p = t.working_pixels();
    let mut rgba = Vec::with_capacity(592 * 384 * 4);
    for y in 0..384 {
        for x in 0..592 {
            let i = y * 2368 + x * 2;
            let v = (p[i] + p[i + 1] + p[i + 1184] + p[i + 1185]) * 63.75;
            rgba.extend(v.to_array().map(|n| n.round() as u8))
        }
    }
    Ok(rgba)
}
fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let mut assets = Assets::default();
    macro_rules! add {
        ($k:literal) => {
            assets.png($k, include_bytes!(concat!("assets/", $k, ".png")))?
        };
    }
    add!("page");
    add!("cards");
    add!("panel");
    add!("routes");
    add!("footer");
    let doc = Scene::read(include_bytes!("journal.json"))?.prepare(&assets)?;
    let mut c = Compositor::new(doc.clone());
    let mut t = Tiles::default();
    let mut samples = vec![];
    for (pos, slide) in [(0., 0.), (542., 0.), (542., 748.), (972., 748.)] {
        c.scroll_to("root", [0., pos], false)?;
        c.scroll_to("stories", [slide, 0.], false)?;
        let rgb = pixels(&mut t, &c)?;
        for px in rgb.as_chunks::<4>().0.iter().step_by(7) {
            samples.extend_from_slice(px)
        }
    }
    let palette = color_quant::NeuQuant::new(2, 256, &samples);
    let file: File = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(env::args().nth(1).ok_or("supply output.gif")?)?;
    let mut enc = gif::Encoder::new(BufWriter::new(file), 592, 384, &palette.color_map_rgb())?;
    enc.set_repeat(gif::Repeat::Infinite)?;
    c = Compositor::new(doc);
    t.reset();
    let mut previous = vec![0u8; 592 * 384];
    let mut count = 0;
    let mut record =
        |c: &Compositor, delay: u16| -> std::result::Result<(), Box<dyn std::error::Error>> {
            let bytes = pixels(&mut t, c)?;
            let indices: Vec<_> = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| palette.index_of(p) as u8)
                .collect();
            let (mut left, mut right, mut top, mut bottom) = (592, 0, 384, 0);
            for (i, &p) in indices.iter().enumerate() {
                if count == 0 || p != previous[i] {
                    left = left.min(i % 592);
                    right = right.max(i % 592 + 1);
                    top = top.min(i / 592);
                    bottom = bottom.max(i / 592 + 1)
                }
            }
            if left >= right {
                return Ok(());
            }
            let mut region = vec![];
            for row in top..bottom {
                region.extend_from_slice(&indices[row * 592 + left..row * 592 + right])
            }
            let mut f = gif::Frame::from_indexed_pixels(
                (right - left) as u16,
                (bottom - top) as u16,
                region,
                None,
            );
            f.left = left as u16;
            f.top = top as u16;
            f.delay = delay;
            f.dispose = gif::DisposalMethod::Keep;
            enc.write_frame(&f)?;
            previous = indices;
            count += 1;
            Ok(())
        };
    record(&c, 90)?;
    for (key, axis, to, steps, pause) in [
        ("root", 1, 542., 22, 72),
        ("stories", 0, 748., 23, 72),
        ("root", 1, 937., 19, 55),
        ("routes", 1, 380., 21, 70),
        ("root", 1, 0., 32, 45),
    ] {
        let before = c.offset(key).unwrap()[axis];
        for j in 1..=steps {
            let f = j as f32 / steps as f32;
            let pos = before + (to - before) * f * f * (3. - 2. * f);
            if key == "stories" {
                let d = pos - c.offset(key).unwrap()[axis];
                c.wheel([330., 333.], [d, 0.])?;
            } else {
                c.scroll_to(key, [0., pos], false)?
            }
            record(&c, if j == steps { pause } else { 4 })?;
        }
    }
    println!("Recorded {count} frames");
    Ok(())
}
