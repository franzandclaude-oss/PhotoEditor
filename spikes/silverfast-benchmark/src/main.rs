//! The editor's Auto against SilverFast's own conversion (stage 3, Task 16).
//!
//! - `silverfast-benchmark export <raw scan> <out dir>`: opens the raw
//!   negative, asks Auto for the conversion (`AutoMode::Start`, nothing else
//!   touched), and writes `editor.tif`: the whole frame, original size,
//!   16-bit, uncompressed, in Gray Gamma 2.2 (grey) or sRGB (colour).
//! - `silverfast-benchmark compare <silverfast.tif> <editor.tif> <out dir>`:
//!   lines the two up (the SilverFast file is cropped and may be another size:
//!   the best match of scale and offset, found on reduced copies and refined
//!   at full size, **reported**), then, for the overlap, reports the colour
//!   difference (CIE ΔE 2000: mean, 95th and 99th percentile, worst), the
//!   mean signed lightness difference, a table by tone, and writes
//!   `compare.txt` and `compare.png` (SilverFast | editor | where they differ).
//! - `silverfast-benchmark run <silverfast.tif> <raw scan> <out dir>`: both.
//!
//! Grey: both sides are read as Gray Gamma 2.2 (what
//! SilverFast's `GammaMakernotes="2.2"` says, and what the export writes),
//! taken to CIE L* against a D50 white. For neutral colours ΔE 2000 reduces
//! to the lightness difference over its weighting `S_L`, which is computed
//! exactly; no profile conversion is involved, so no Little CMS. A colour
//! Colour: both files are sRGB, compared in Lab (D65) with the full ΔE 2000.

use std::error::Error;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufReader, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use pe_engine::{
    AutoMode, Destination, DestinationNow, Develop, EditDoc, ExportFormat, ExportSize, ExportSpec,
    LevelAt, Linearizer, OutputProfile, Progress, Renderer, Scan, ScanMemory, SourceFile,
    TileCache, cache_budget, classify, destination_now, export, load_scan, render_preview,
    scan_bytes_needed,
};
use pe_color::IccProfile;
use pe_io::Channels;
use tiff::decoder::{Decoder, DecodingResult};

type Res<T> = Result<T, Box<dyn Error>>;

fn main() -> Res<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["info", f] => info(Path::new(f)),
        ["profile", f] => profile(Path::new(f)),
        ["fit", sf, ed] => fit(Path::new(sf), Path::new(ed)),
        ["levels", f] => levels(Path::new(f), None),
        ["levels", f, dir] => levels(Path::new(f), Some(Path::new(dir))),
        ["export", scan, out] => export_editor(Path::new(scan), Path::new(out)),
        ["compare", sf, ed, out] => compare(Path::new(sf), Path::new(ed), Path::new(out)),
        ["sheet", sf, scan, out] => sheet(Path::new(sf), Path::new(scan), Path::new(out)),
        ["run", sf, scan, out] => {
            export_editor(Path::new(scan), Path::new(out))?;
            compare(
                Path::new(sf),
                &Path::new(out).join("editor.tif"),
                Path::new(out),
            )
        }
        _ => {
            eprintln!(
                "usage: silverfast-benchmark export <raw scan> <out dir>\n       \
                 silverfast-benchmark compare <silverfast.tif> <editor.tif> <out dir>\n       \
                 silverfast-benchmark run <silverfast.tif> <raw scan> <out dir>\n       \
                 silverfast-benchmark sheet <silverfast.tif> <raw scan> <out dir>"
            );
            std::process::exit(2);
        }
    }
}

// ---------------------------------------------------------------- export

/// Opens the scan and runs Auto (with the SF_* experiment variables).
/// `exposure` (when given) replaces Auto's exposure after Auto has run, as
/// `SF_EXPOSURE` does, and takes precedence over it.
/// Returns the scan, the document with Auto's conversion, whether the scan
/// is grey, and the memory budget and source that loading used.
fn prepare(
    scan_path: &Path,
    exposure: Option<f32>,
) -> Res<(Scan, EditDoc, bool, Arc<ScanMemory>)> {
    let mut src = SourceFile::open(scan_path)?;
    let opened = src.stamp()?;
    let header = src.header()?;
    let grey = header.image.channels == Channels::Gray;
    let lin = Linearizer::identity();
    let memory = ScanMemory::new(4 << 30);
    let needed = scan_bytes_needed(&header).ok_or("too large")?;
    let grant = memory.reserve(needed).ok_or("over budget")?;
    let cancel = AtomicBool::new(false);
    let progress = Progress {
        report: &|_| {},
        cancel: &cancel,
    };
    let scan = load_scan(&mut src, opened, &lin, 0, grant, &progress)?;
    let film = classify(&header.meta, header.image.channels, None);
    let bare = EditDoc {
        film,
        ..EditDoc::default()
    };
    let renderer = Renderer::new(
        scan.clone(),
        Arc::new(TileCache::new(cache_budget(8 << 30))),
    );
    // SF_BASE="r,g,b": a film base to use when Auto finds no border (as
    // the roll's setting would be), to see what a better base does.
    let roll = std::env::var("SF_BASE").ok().map(|t| {
        let v: Vec<f32> = t.split(',').map(|x| x.trim().parse().unwrap()).collect();
        ([v[0], v[1], v[2]], pe_engine::BaseFrom::Roll)
    });
    let auto = renderer.auto_conversion(&bare, AutoMode::Start, roll, true, None)?;
    println!(
        "Auto: base {:?} from {:?}; black {:?}, white {:?}; exposure {}, contrast {}",
        auto.conversion.base,
        auto.conversion.base_from,
        auto.conversion.shadows,
        auto.conversion.highlights,
        auto.conversion.exposure,
        auto.conversion.contrast,
    );
    let mut auto = auto;
    // Experiments: SF_LINK=1 gives every channel the same black (the
    // least) and white (the mean) density; SF_EXPOSURE, SF_CONTRAST.
    if std::env::var("SF_LINK").is_ok() {
        let c = &mut auto.conversion;
        let lo = c.shadows.iter().copied().fold(f32::MAX, f32::min);
        let hi = c.highlights.iter().sum::<f32>() / 3.0;
        c.shadows = [lo; 3];
        c.highlights = [hi; 3];
    }
    // Experiment: SF_BLACK = zero | min | mean and SF_WHITE = min | mean | max
    // give all three channels the same black / white density (zero puts the
    // black at the film base).
    {
        let c = &mut auto.conversion;
        let m = |v: [f32; 3], how: &str| match how {
            "zero" => 0.0,
            "min" => v.iter().copied().fold(f32::MAX, f32::min),
            "max" => v.iter().copied().fold(f32::MIN, f32::max),
            _ => v.iter().sum::<f32>() / 3.0,
        };
        if let Ok(h) = std::env::var("SF_BLACK") {
            c.shadows = [m(c.shadows, &h); 3];
        }
        if let Ok(h) = std::env::var("SF_WHITE") {
            c.highlights = [m(c.highlights, &h); 3];
        }
    }
    if let Ok(t) = std::env::var("SF_EXPOSURE") {
        auto.conversion.exposure = t.parse().unwrap();
    }
    if let Some(e) = exposure {
        auto.conversion.exposure = e;
    }
    if let Ok(t) = std::env::var("SF_CONTRAST") {
        auto.conversion.contrast = t.parse().unwrap();
    }
    let doc = EditDoc {
        conversion: Some(auto.conversion),
        ..bare
    };
    Ok((scan, doc, grey, memory))
}

fn export_editor(scan_path: &Path, outdir: &Path) -> Res<()> {
    export_editor_at(scan_path, outdir, None)
}

fn export_editor_at(scan_path: &Path, outdir: &Path, exposure: Option<f32>) -> Res<()> {
    std::fs::create_dir_all(outdir)?;
    let outdir = outdir.canonicalize()?;
    let (scan, doc, grey, memory) = prepare(scan_path, exposure)?;
    let cancel = AtomicBool::new(false);
    let progress = Progress {
        report: &|_| {},
        cancel: &cancel,
    };
    let level0 = scan.level0_only();
    let level0_renderer = Renderer::new(
        level0.clone(),
        Arc::new(TileCache::new(cache_budget(8 << 30))),
    );
    let spec = ExportSpec {
        format: ExportFormat::Tiff {
            sixteen_bit: true,
            lzw: false,
        },
        size: ExportSize::Original,
        profile: if grey {
            OutputProfile::GrayGamma22
        } else {
            OutputProfile::Srgb
        },
    };
    let dest = outdir.join("editor.tif");
    let expected = match destination_now(&dest, &level0) {
        DestinationNow::Present(stamp) => Destination::Confirmed(stamp),
        _ => Destination::Absent,
    };
    export(
        &level0_renderer,
        &level0,
        &doc,
        &spec,
        None,
        &dest,
        expected,
        &memory,
        &progress,
    )?;
    println!("wrote {}", dest.display());
    Ok(())
}

/// Step 2b: the picture drawn from each reduced level against the one drawn
/// from level 0, both made the same size (the smallest level's long edge),
/// as ΔE 2000 mean and 95th percentile.
fn levels(scan_path: &Path, out: Option<&Path>) -> Res<()> {
    let (scan, doc, _grey, _memory) = prepare(scan_path, None)?;
    let srgb = IccProfile::srgb();
    let small = scan.smallest_level();
    let edge = small.width.max(small.height);
    let draw = |n: u8| -> Res<(u32, u32, Vec<u8>)> {
        let raster = scan.level(n);
        let at = if n == 0 {
            LevelAt::of_level0(raster)
        } else {
            LevelAt { number: n, scan_size: (scan.level0.width, scan.level0.height) }
        };
        let develop = Develop::build(&doc, raster.channels);
        Ok(render_preview(raster, at, &srgb, &doc, &develop, edge)?)
    };
    let (w0, h0, base) = draw(0)?;
    // With an output folder: level 0 | level 1 | smallest level | the
    // smallest level's difference from level 0 (4x, as grey), each shown
    // 3x larger (nearest) so the detail can be seen.
    if let Some(dir) = out {
        std::fs::create_dir_all(dir)?;
        let last = scan.level_count() - 1;
        let (w1, h1, l1) = draw(1)?;
        let (wl, hl, ll) = draw(last)?;
        let (cw, chh) = (w0.min(w1).min(wl) as usize, h0.min(h1).min(wl.min(w0)).min(hl) as usize);
        let ch = base.len() / (w0 as usize * h0 as usize);
        let z = 3;
        let mut img = vec![0u8; cw * 4 * z * chh * z * 3];
        let stride = cw * 4 * z;
        for y in 0..chh * z {
            for x in 0..cw * z {
                let (sx, sy) = (x / z, y / z);
                let get = |v: &[u8], w: u32, c: usize| v[(sy * w as usize + sx) * ch + if ch == 1 { 0 } else { c }];
                for c in 0..3 {
                    let (a, b, d) = (get(&base, w0, c), get(&l1, w1, c), get(&ll, wl, c));
                    img[(y * stride + x) * 3 + c] = a;
                    img[(y * stride + cw * z + x) * 3 + c] = b;
                    img[(y * stride + 2 * cw * z + x) * 3 + c] = d;
                    let diff = (i32::from(a) - i32::from(d)).unsigned_abs().min(63) as u8 * 4;
                    img[(y * stride + 3 * cw * z + x) * 3 + c] = diff;
                }
            }
        }
        let name = scan_path.file_stem().unwrap().to_string_lossy().to_string();
        write_png(&dir.join(format!("{name}-levels.png")), cw * 4 * z, chh * z, 2, &img)?;
    }
    let ch = base.len() / (w0 as usize * h0 as usize);
    let px = |v: &[u8], i: usize| -> [f32; 3] {
        let g = |k: usize| srgb_to_linear(f32::from(v[i * ch + if ch == 1 { 0 } else { k }]) / 255.0);
        [g(0), g(1), g(2)]
    };
    println!("{scan_path:?}: {} levels, compared at {w0}x{h0}", scan.level_count());
    for n in 1..scan.level_count() {
        let (w, h, rgb) = draw(n)?;
        // Rounding can leave the two a pixel apart: compare the common
        // top-left part, and say so.
        let (cw, chh) = (w.min(w0) as usize, h.min(h0) as usize);
        let note = if (w, h) != (w0, h0) { format!(" (sizes {w}x{h} vs {w0}x{h0}, common part)") } else { String::new() };
        let mut des: Vec<f32> = (0..cw * chh)
            .map(|k| {
                let (x, y) = (k % cw, k / cw);
                de2000(
                    lab(px(&base, y * w0 as usize + x)),
                    lab(px(&rgb, y * w as usize + x)),
                )
            })
            .collect();
        // Signed mean (level n minus level 0): encoded 8-bit R, G, B and
        // Lab L*, a*, b*; over everything, and over the middle (5% border off).
        let mut sums = [[0f64; 6]; 2];
        let mut counts = [0f64; 2];
        for k in 0..cw * chh {
            let (x, y) = (k % cw, k / cw);
            let (i0, i1) = (y * w0 as usize + x, y * w as usize + x);
            let (l0, l1) = (lab(px(&base, i0)), lab(px(&rgb, i1)));
            let mid = x >= cw / 20 && x < cw - cw / 20 && y >= chh / 20 && y < chh - chh / 20;
            for (s, on) in [(0, true), (1, mid)] {
                if !on {
                    continue;
                }
                counts[s] += 1.0;
                for c in 0..3 {
                    let e = |v: &[u8], i: usize| f64::from(v[i * ch + if ch == 1 { 0 } else { c }]);
                    sums[s][c] += e(&rgb, i1) - e(&base, i0);
                    sums[s][3 + c] += f64::from(l1[c] - l0[c]);
                }
            }
        }
        for (s, name) in [(0, "all"), (1, "middle")] {
            let m: Vec<f64> = sums[s].iter().map(|v| v / counts[s]).collect();
            println!(
                "level {n} signed mean, {name}: R {:+.2} G {:+.2} B {:+.2} (of 255); L* {:+.2} a* {:+.2} b* {:+.2}",
                m[0], m[1], m[2], m[3], m[4], m[5]
            );
        }
        let mean = des.iter().sum::<f32>() / des.len() as f32;
        des.sort_by(f32::total_cmp);
        let p95 = des[des.len() * 95 / 100];
        let r = scan.level(n);
        println!("level {n} ({}x{}): dE2000 mean {mean:.3}, 95th {p95:.3}{note}", r.width, r.height);
    }
    Ok(())
}

// --------------------------------------------------------------- compare

struct Plane {
    w: usize,
    h: usize,
    /// Linear light Y, 0..1, row-major.
    y: Vec<f32>,
    /// Linear sRGB (3 per pixel) for a colour file; empty for grey.
    rgb: Vec<f32>,
}

fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// Grey (taken as Gray Gamma 2.2) or colour (taken as sRGB: both sides of
/// the colour comparison are written in sRGB) from an 8- or 16-bit TIFF.
fn read_grey(path: &Path) -> Res<Plane> {
    let mut d = Decoder::new(BufReader::new(File::open(path)?))?;
    let (w, h) = d.dimensions()?;
    let (w, h) = (w as usize, h as usize);
    let img = d.read_image()?;
    let enc: Vec<f32> = match img {
        DecodingResult::U8(v) => v.iter().map(|&x| f32::from(x) / 255.0).collect(),
        DecodingResult::U16(v) => v.iter().map(|&x| f32::from(x) / 65535.0).collect(),
        _ => return Err("only 8- and 16-bit files are read".into()),
    };
    if enc.len() == 3 * w * h {
        let rgb: Vec<f32> = enc.iter().map(|&v| srgb_to_linear(v)).collect();
        let y = rgb
            .chunks_exact(3)
            .map(|c| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2])
            .collect();
        return Ok(Plane { w, h, y, rgb });
    }
    if enc.len() != w * h {
        return Err(format!("{}: neither a one- nor a three-channel file", path.display()).into());
    }
    Ok(Plane {
        w,
        h,
        y: enc.iter().map(|&v| v.powf(2.2)).collect(),
        rgb: Vec::new(),
    })
}

fn lstar(y: f32) -> f32 {
    if y > 216.0 / 24389.0 {
        116.0 * y.cbrt() - 16.0
    } else {
        y * 24389.0 / 27.0
    }
}

/// Box reduction by `f` (average of linear light).
fn reduce(p: &Plane, f: usize) -> Plane {
    if f == 1 {
        return Plane {
            w: p.w,
            h: p.h,
            y: p.y.clone(),
            rgb: p.rgb.clone(),
        };
    }
    let (w, h) = (p.w / f, p.h / f);
    let mut y = vec![0f32; w * h];
    let mut rgb = vec![0f32; if p.rgb.is_empty() { 0 } else { w * h * 3 }];
    for oy in 0..h {
        for ox in 0..w {
            let mut s = 0f32;
            let mut c = [0f32; 3];
            for j in 0..f {
                let row = (oy * f + j) * p.w + ox * f;
                for i in 0..f {
                    s += p.y[row + i];
                    if !p.rgb.is_empty() {
                        for k in 0..3 {
                            c[k] += p.rgb[(row + i) * 3 + k];
                        }
                    }
                }
            }
            let n = (f * f) as f32;
            y[oy * w + ox] = s / n;
            if !rgb.is_empty() {
                for k in 0..3 {
                    rgb[(oy * w + ox) * 3 + k] = c[k] / n;
                }
            }
        }
    }
    Plane { w, h, y, rgb }
}

fn to_l(p: &Plane) -> Vec<f32> {
    p.y.iter().map(|&v| lstar(v)).collect()
}

/// A grid of L* with its size.
struct Grid<'a> {
    l: &'a [f32],
    w: usize,
    h: usize,
}

/// Bilinear sample at a position in the grid's own pixels (centres at
/// +0.5). `None` outside.
fn sample(g: &Grid, x: f32, y: f32) -> Option<f32> {
    let (x, y) = (x - 0.5, y - 0.5);
    if x < 0.0 || y < 0.0 || x > (g.w - 1) as f32 || y > (g.h - 1) as f32 {
        return None;
    }
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(g.w - 1), (y0 + 1).min(g.h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let a = g.l[y0 * g.w + x0] * (1.0 - fx) + g.l[y0 * g.w + x1] * fx;
    let b = g.l[y1 * g.w + x0] * (1.0 - fx) + g.l[y1 * g.w + x1] * fx;
    Some(a * (1.0 - fy) + b * fy)
}

/// A placement: SilverFast pixel (x, y), in its own full-size pixels, is at
/// editor pixel (s·x + dx, s·y + dy), in full-size pixels.
#[derive(Clone, Copy, Debug)]
struct Place {
    s: f32,
    dx: f32,
    dy: f32,
}

/// Pearson correlation of L* over the SilverFast interior (its outer 2% left
/// out), sampled every `stride` pixels, against the editor grid. Both grids
/// are at reduction `f`.
fn ncc(sf: &Grid, ed: &Grid, f: usize, p: Place, stride: usize) -> Option<f32> {
    let margin_x = sf.w / 50;
    let margin_y = sf.h / 50;
    let (mut n, mut sa, mut sb, mut saa, mut sbb, mut sab) =
        (0f64, 0f64, 0f64, 0f64, 0f64, 0f64);
    let mut y = margin_y;
    while y < sf.h - margin_y {
        let mut x = margin_x;
        while x < sf.w - margin_x {
            let fx = (x as f32 + 0.5) * f as f32;
            let fy = (y as f32 + 0.5) * f as f32;
            let ex = (p.s * fx + p.dx) / f as f32;
            let ey = (p.s * fy + p.dy) / f as f32;
            if let Some(e) = sample(ed, ex, ey) {
                let b = f64::from(sf.l[y * sf.w + x]);
                let a = f64::from(e);
                n += 1.0;
                sa += a;
                sb += b;
                saa += a * a;
                sbb += b * b;
                sab += a * b;
            }
            x += stride;
        }
        y += stride;
    }
    // Most of the SilverFast interior must lie inside the editor frame.
    let total = (((sf.w - 2 * margin_x) / stride) * ((sf.h - 2 * margin_y) / stride)) as f64;
    if n < 0.9 * total {
        return None;
    }
    let cov = sab / n - (sa / n) * (sb / n);
    let va = saa / n - (sa / n) * (sa / n);
    let vb = sbb / n - (sb / n) * (sb / n);
    if va <= 1e-9 || vb <= 1e-9 {
        return None;
    }
    Some((cov / (va * vb).sqrt()) as f32)
}

fn align(sf_full: &Plane, ed_full: &Plane) -> Res<(Place, f32)> {
    // Stage 1: 1/16 size, a wide search.
    let f1 = 16;
    let (s1, e1) = (reduce(sf_full, f1), reduce(ed_full, f1));
    let (sl1, el1) = (to_l(&s1), to_l(&e1));
    let (sg1, eg1) = (
        Grid { l: &sl1, w: s1.w, h: s1.h },
        Grid { l: &el1, w: e1.w, h: e1.h },
    );
    let mut best: Option<(f32, Place)> = None;
    let nominal = ed_full.h as f32 / sf_full.h as f32;
    for k in -6i32..=6 {
        let s = nominal * (1.0 + k as f32 * 0.01);
        let slack = 40.0 * f1 as f32 / 2.0;
        let dx_hi = ed_full.w as f32 - s * sf_full.w as f32 + slack;
        let dy_hi = ed_full.h as f32 - s * sf_full.h as f32 + slack;
        let step = f1 as f32 / 2.0;
        let mut dy = -slack;
        while dy <= dy_hi {
            let mut dx = -slack;
            while dx <= dx_hi {
                let p = Place { s, dx, dy };
                if let Some(c) = ncc(&sg1, &eg1, f1, p, 2) {
                    if best.is_none_or(|(b, _)| c > b) {
                        best = Some((c, p));
                    }
                }
                dx += step;
            }
            dy += step;
        }
    }
    let (c1, p1) = best.ok_or("no placement with enough overlap (are these the same frame?)")?;
    eprintln!("stage 1 (1/16): correlation {c1:.4} at {p1:?}");

    // Stage 2: 1/4 size, around the best.
    let f2 = 4;
    let (s2, e2) = (reduce(sf_full, f2), reduce(ed_full, f2));
    let (sl2, el2) = (to_l(&s2), to_l(&e2));
    let (sg2, eg2) = (
        Grid { l: &sl2, w: s2.w, h: s2.h },
        Grid { l: &el2, w: e2.w, h: e2.h },
    );
    let mut best2 = (f32::MIN, p1);
    for ks in -5i32..=5 {
        let s = p1.s * (1.0 + ks as f32 * 0.002);
        for jy in -12i32..=12 {
            for jx in -12i32..=12 {
                let p = Place {
                    s,
                    dx: p1.dx + jx as f32 * 2.0,
                    dy: p1.dy + jy as f32 * 2.0,
                };
                if let Some(c) = ncc(&sg2, &eg2, f2, p, 2) {
                    if c > best2.0 {
                        best2 = (c, p);
                    }
                }
            }
        }
    }
    eprintln!("stage 2 (1/4): correlation {:.4} at {:?}", best2.0, best2.1);

    // Stage 3: full size, small steps.
    let (sl3, el3) = (to_l(sf_full), to_l(ed_full));
    let (sg3, eg3) = (
        Grid { l: &sl3, w: sf_full.w, h: sf_full.h },
        Grid { l: &el3, w: ed_full.w, h: ed_full.h },
    );
    let p2 = best2.1;
    let mut best3 = (f32::MIN, p2);
    for ks in -4i32..=4 {
        let s = p2.s * (1.0 + ks as f32 * 0.0005);
        for jy in -4i32..=4 {
            for jx in -4i32..=4 {
                let p = Place {
                    s,
                    dx: p2.dx + jx as f32,
                    dy: p2.dy + jy as f32,
                };
                if let Some(c) = ncc(&sg3, &eg3, 1, p, 5) {
                    if c > best3.0 {
                        best3 = (c, p);
                    }
                }
            }
        }
    }
    eprintln!("stage 3 (full): correlation {:.4} at {:?}", best3.0, best3.1);
    Ok((best3.1, best3.0))
}

/// CIE ΔE 2000 for two neutral colours (a = b = 0): the lightness
/// difference over `S_L`.
fn de2000_neutral(l1: f32, l2: f32) -> f32 {
    let lbar = (l1 + l2) / 2.0;
    let t = (lbar - 50.0) * (lbar - 50.0);
    let sl = 1.0 + 0.015 * t / (20.0 + t).sqrt();
    (l2 - l1).abs() / sl
}

fn percentile(sorted: &[f32], q: f32) -> f32 {
    let i = ((sorted.len() - 1) as f32 * q).round() as usize;
    sorted[i]
}

fn compare(sf_path: &Path, ed_path: &Path, outdir: &Path) -> Res<()> {
    std::fs::create_dir_all(outdir)?;
    let sf = read_grey(sf_path)?;
    let ed = read_grey(ed_path)?;
    println!(
        "SilverFast {}x{} ({}), editor {}x{} ({})",
        sf.w,
        sf.h,
        sf_path.display(),
        ed.w,
        ed.h,
        ed_path.display()
    );
    let (p, corr) = align(&sf, &ed)?;
    if !sf.rgb.is_empty() && !ed.rgb.is_empty() {
        return compare_colour(sf_path, ed_path, outdir, &sf, &ed, p, corr);
    }

    // Compare at 1/4 size (grain averaged away), on the SilverFast grid.
    let f = 4;
    let (s4, e4) = (reduce(&sf, f), reduce(&ed, f));
    let (sl, el) = (to_l(&s4), to_l(&e4));
    let eg = Grid {
        l: &el,
        w: e4.w,
        h: e4.h,
    };
    let (mx, my) = (s4.w / 50, s4.h / 50);
    let mut des = Vec::new();
    let mut signed = 0f64;
    let mut worst = (0f32, 0usize, 0usize);
    let mut panel_ed = vec![0u8; s4.w * s4.h];
    let mut panel_diff = vec![128u8; s4.w * s4.h];
    // (count, sum SF L*, sum editor L*, sum ΔE, sum signed) by SilverFast L*
    let mut bins = vec![(0usize, 0f64, 0f64, 0f64, 0f64); 10];
    for y in my..s4.h - my {
        for x in mx..s4.w - mx {
            let fx = (x as f32 + 0.5) * f as f32;
            let fy = (y as f32 + 0.5) * f as f32;
            let ex = (p.s * fx + p.dx) / f as f32;
            let ey = (p.s * fy + p.dy) / f as f32;
            let Some(e) = sample(&eg, ex, ey) else {
                continue;
            };
            let s = sl[y * s4.w + x];
            let de = de2000_neutral(s, e);
            if de > worst.0 {
                worst = (de, x, y);
            }
            des.push(de);
            signed += f64::from(e - s);
            let t = &mut bins[((s / 10.0) as usize).min(9)];
            t.0 += 1;
            t.1 += f64::from(s);
            t.2 += f64::from(e);
            t.3 += f64::from(de);
            t.4 += f64::from(e - s);
            panel_ed[y * s4.w + x] = (e * 2.55).clamp(0.0, 255.0) as u8;
            panel_diff[y * s4.w + x] = (128.0 + (e - s) * 2.5).clamp(0.0, 255.0) as u8;
        }
    }
    if des.is_empty() {
        return Err("no overlap".into());
    }
    let n = des.len();
    let mean = des.iter().map(|&d| f64::from(d)).sum::<f64>() / n as f64;
    let mut sorted = des.clone();
    sorted.sort_by(f32::total_cmp);

    let mut r = String::new();
    writeln!(r, "SilverFast: {} ({}x{})", sf_path.display(), sf.w, sf.h)?;
    writeln!(r, "Editor:     {} ({}x{})", ed_path.display(), ed.w, ed.h)?;
    writeln!(
        r,
        "Alignment: SilverFast pixel (x, y) is editor pixel ({:.4}x + {:.1}, {:.4}y + {:.1}); \
         scale {:.4}; the SilverFast crop starts {:.0} px right and {:.0} px down in the editor \
         frame; correlation of lightness over the overlap {:.4}",
        p.s, p.dx, p.s, p.dy, p.s, p.dx, p.dy, corr
    )?;
    writeln!(
        r,
        "Compared at 1/4 size over {} pixels ({:.1}% of the SilverFast frame, its outer 2% left out).",
        n,
        100.0 * n as f64 / (s4.w * s4.h) as f64
    )?;
    writeln!(
        r,
        "ΔE 2000 (neutral): mean {:.2}   95th {:.2}   99th {:.2}   worst {:.2} at ({}, {})",
        mean,
        percentile(&sorted, 0.95),
        percentile(&sorted, 0.99),
        worst.0,
        worst.1 * f,
        worst.2 * f
    )?;
    writeln!(
        r,
        "Mean signed lightness difference (editor - SilverFast): {:+.2} L*",
        signed / n as f64
    )?;
    writeln!(r, "\nBy SilverFast lightness (L* 0 to 100, ten bins):")?;
    writeln!(
        r,
        "  SF L*      share   SF mean  editor mean   editor-SF   mean dE"
    )?;
    for (i, t) in bins.iter().enumerate() {
        if t.0 == 0 {
            continue;
        }
        let c = t.0 as f64;
        writeln!(
            r,
            "  {:>3}-{:<3}   {:>5.1}%   {:>6.1}   {:>9.1}   {:>+9.1}   {:>6.2}",
            i * 10,
            i * 10 + 10,
            100.0 * c / n as f64,
            t.1 / c,
            t.2 / c,
            t.4 / c,
            t.3 / c
        )?;
    }
    println!("{r}");
    std::fs::write(outdir.join("compare.txt"), &r)?;

    // The picture: SilverFast | editor | difference (grey 128 = equal;
    // lighter = the editor is lighter).
    let (pw, ph) = (s4.w, s4.h);
    let mut img = vec![0u8; pw * 3 * ph];
    for y in 0..ph {
        for x in 0..pw {
            img[y * pw * 3 + x] = (sl[y * pw + x] * 2.55).clamp(0.0, 255.0) as u8;
            img[y * pw * 3 + pw + x] = panel_ed[y * pw + x];
            img[y * pw * 3 + 2 * pw + x] = panel_diff[y * pw + x];
        }
    }
    let png = outdir.join("compare.png");
    write_png_grey(&png, pw * 3, ph, &img)?;
    println!("wrote {} and compare.txt", png.display());
    Ok(())
}

// ---------------------------------------------------------------- colour

/// Linear sRGB to CIE Lab (D65 white: both files are sRGB, so the white is
/// the same on both sides).
fn lab(c: [f32; 3]) -> [f32; 3] {
    let (r, g, b) = (c[0], c[1], c[2]);
    let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883;
    let f = |t: f32| {
        if t > 216.0 / 24389.0 {
            t.cbrt()
        } else {
            (24389.0 / 27.0 * t + 16.0) / 116.0
        }
    };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// CIE ΔE 2000 (Sharma, Wu and Dalal's formulation).
fn de2000(l1: [f32; 3], l2: [f32; 3]) -> f32 {
    let a = [f64::from(l1[0]), f64::from(l1[1]), f64::from(l1[2])];
    let b = [f64::from(l2[0]), f64::from(l2[1]), f64::from(l2[2])];
    let c1 = a[1].hypot(a[2]);
    let c2 = b[1].hypot(b[2]);
    let cbar = (c1 + c2) / 2.0;
    let g = 0.5 * (1.0 - (cbar.powi(7) / (cbar.powi(7) + 25f64.powi(7))).sqrt());
    let (a1p, a2p) = ((1.0 + g) * a[1], (1.0 + g) * b[1]);
    let (c1p, c2p) = (a1p.hypot(a[2]), a2p.hypot(b[2]));
    let hue = |y: f64, x: f64| {
        if x == 0.0 && y == 0.0 {
            0.0
        } else {
            let h = y.atan2(x).to_degrees();
            if h < 0.0 { h + 360.0 } else { h }
        }
    };
    let (h1p, h2p) = (hue(a[2], a1p), hue(b[2], a2p));
    let dl = b[0] - a[0];
    let dc = c2p - c1p;
    let dh = if c1p * c2p == 0.0 {
        0.0
    } else if (h2p - h1p).abs() <= 180.0 {
        h2p - h1p
    } else if h2p - h1p > 180.0 {
        h2p - h1p - 360.0
    } else {
        h2p - h1p + 360.0
    };
    let dhp = 2.0 * (c1p * c2p).sqrt() * (dh.to_radians() / 2.0).sin();
    let lbar = (a[0] + b[0]) / 2.0;
    let cbp = (c1p + c2p) / 2.0;
    let hbp = if c1p * c2p == 0.0 {
        h1p + h2p
    } else if (h1p - h2p).abs() <= 180.0 {
        (h1p + h2p) / 2.0
    } else if h1p + h2p < 360.0 {
        (h1p + h2p + 360.0) / 2.0
    } else {
        (h1p + h2p - 360.0) / 2.0
    };
    let t = 1.0 - 0.17 * (hbp - 30.0).to_radians().cos()
        + 0.24 * (2.0 * hbp).to_radians().cos()
        + 0.32 * (3.0 * hbp + 6.0).to_radians().cos()
        - 0.20 * (4.0 * hbp - 63.0).to_radians().cos();
    let dth = 30.0 * (-((hbp - 275.0) / 25.0).powi(2)).exp();
    let rc = 2.0 * (cbp.powi(7) / (cbp.powi(7) + 25f64.powi(7))).sqrt();
    let sl = 1.0 + 0.015 * (lbar - 50.0).powi(2) / (20.0 + (lbar - 50.0).powi(2)).sqrt();
    let sc = 1.0 + 0.045 * cbp;
    let sh = 1.0 + 0.015 * cbp * t;
    let rt = -(2.0 * dth).to_radians().sin() * rc;
    ((dl / sl).powi(2) + (dc / sc).powi(2) + (dhp / sh).powi(2) + rt * (dc / sc) * (dhp / sh))
        .sqrt() as f32
}

fn sample_rgb(p: &Plane, x: f32, y: f32) -> Option<[f32; 3]> {
    let (x, y) = (x - 0.5, y - 0.5);
    if x < 0.0 || y < 0.0 || x > (p.w - 1) as f32 || y > (p.h - 1) as f32 {
        return None;
    }
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(p.w - 1), (y0 + 1).min(p.h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let mut o = [0f32; 3];
    for (k, v) in o.iter_mut().enumerate() {
        let g = |xx: usize, yy: usize| p.rgb[(yy * p.w + xx) * 3 + k];
        let a = g(x0, y0) * (1.0 - fx) + g(x1, y0) * fx;
        let b = g(x0, y1) * (1.0 - fx) + g(x1, y1) * fx;
        *v = a * (1.0 - fy) + b * fy;
    }
    Some(o)
}

fn compare_colour(
    sf_path: &Path,
    ed_path: &Path,
    outdir: &Path,
    sf: &Plane,
    ed: &Plane,
    p: Place,
    corr: f32,
) -> Res<()> {
    let f = 4;
    let (s4, e4) = (reduce(sf, f), reduce(ed, f));
    let (mx, my) = (s4.w / 50, s4.h / 50);
    let (pw, ph) = (s4.w, s4.h);
    let mut des = Vec::new();
    let mut worst = (0f32, 0usize, 0usize);
    let mut sums = [0f64; 3];
    // count, SF L*, SF chroma, editor chroma, dL, da, db, dE, by SF L*
    let mut bins = vec![[0f64; 8]; 10];
    let mut img = vec![0u8; pw * 3 * ph * 3];
    let enc = |c: [f32; 3]| {
        [
            (linear_to_srgb(c[0]) * 255.0).round() as u8,
            (linear_to_srgb(c[1]) * 255.0).round() as u8,
            (linear_to_srgb(c[2]) * 255.0).round() as u8,
        ]
    };
    for y in my..ph - my {
        for x in mx..pw - mx {
            let fx = (x as f32 + 0.5) * f as f32;
            let fy = (y as f32 + 0.5) * f as f32;
            let ex = (p.s * fx + p.dx) / f as f32;
            let ey = (p.s * fy + p.dy) / f as f32;
            let Some(e) = sample_rgb(&e4, ex, ey) else {
                continue;
            };
            let o = (y * pw + x) * 3;
            let s = [s4.rgb[o], s4.rgb[o + 1], s4.rgb[o + 2]];
            let (ls, le) = (lab(s), lab(e));
            let de = de2000(ls, le);
            if de > worst.0 {
                worst = (de, x, y);
            }
            des.push(de);
            let (cs, ce) = (ls[1].hypot(ls[2]), le[1].hypot(le[2]));
            for k in 0..3 {
                sums[k] += f64::from(le[k] - ls[k]);
            }
            let t = &mut bins[((ls[0] / 10.0) as usize).clamp(0, 9)];
            t[0] += 1.0;
            t[1] += f64::from(ls[0]);
            t[2] += f64::from(cs);
            t[3] += f64::from(ce);
            t[4] += f64::from(le[0] - ls[0]);
            t[5] += f64::from(le[1] - ls[1]);
            t[6] += f64::from(le[2] - ls[2]);
            t[7] += f64::from(de);
            let d = (de * 12.0).clamp(0.0, 255.0) as u8;
            for (panel, rgb) in [(0usize, enc(s)), (1, enc(e)), (2, [d, d, d])] {
                let q = (y * pw * 3 + panel * pw + x) * 3;
                img[q..q + 3].copy_from_slice(&rgb);
            }
        }
    }
    if des.is_empty() {
        return Err("no overlap".into());
    }
    let n = des.len();
    let nf = n as f64;
    let mean = des.iter().map(|&d| f64::from(d)).sum::<f64>() / nf;
    let mut sorted = des.clone();
    sorted.sort_by(f32::total_cmp);
    let mut r = String::new();
    writeln!(r, "SilverFast: {} ({}x{}), read as sRGB", sf_path.display(), sf.w, sf.h)?;
    writeln!(r, "Editor:     {} ({}x{}), exported as sRGB", ed_path.display(), ed.w, ed.h)?;
    writeln!(
        r,
        "Alignment: SilverFast pixel (x, y) is editor pixel ({:.4}x + {:.1}, {:.4}y + {:.1}); \
         correlation of lightness over the overlap {:.4}",
        p.s, p.dx, p.s, p.dy, corr
    )?;
    writeln!(
        r,
        "Compared at 1/4 size over {} pixels ({:.1}% of the frame, outer 2% left out).",
        n,
        100.0 * nf / (pw * ph) as f64
    )?;
    writeln!(
        r,
        "dE 2000 (colour, Lab with D65 white): mean {:.2}   95th {:.2}   99th {:.2}   worst {:.2} at ({}, {})",
        mean,
        percentile(&sorted, 0.95),
        percentile(&sorted, 0.99),
        worst.0,
        worst.1 * f,
        worst.2 * f
    )?;
    writeln!(
        r,
        "Mean signed difference (editor - SilverFast): L* {:+.2}   a* {:+.2}   b* {:+.2}",
        sums[0] / nf,
        sums[1] / nf,
        sums[2] / nf
    )?;
    writeln!(r, "\nBy SilverFast lightness (L* 0 to 100, ten bins); differences are editor minus SilverFast:")?;
    writeln!(
        r,
        "  SF L*      share  SF mean L*  SF chroma  editor chroma    dL*     da*     db*   mean dE"
    )?;
    for (i, t) in bins.iter().enumerate() {
        if t[0] == 0.0 {
            continue;
        }
        let c = t[0];
        writeln!(
            r,
            "  {:>3}-{:<3}   {:>5.1}%   {:>8.1}   {:>8.1}   {:>11.1}   {:>+6.1}  {:>+6.1}  {:>+6.1}   {:>6.2}",
            i * 10,
            i * 10 + 10,
            100.0 * c / nf,
            t[1] / c,
            t[2] / c,
            t[3] / c,
            t[4] / c,
            t[5] / c,
            t[6] / c,
            t[7] / c
        )?;
    }
    println!("{r}");
    std::fs::write(outdir.join("compare.txt"), &r)?;
    let png = outdir.join("compare.png");
    write_png(&png, pw * 3, ph, 2, &img)?;
    println!("wrote {} and compare.txt", png.display());
    Ok(())
}

// ------------------------------------------------------------------ PNG

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (n, t) in table.iter_mut().enumerate() {
        let mut c = n as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *t = c;
    }
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = table[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

/// An 8-bit grey PNG with stored (uncompressed) deflate blocks.
fn write_png_grey(path: &Path, w: usize, h: usize, pixels: &[u8]) -> Res<()> {
    write_png(path, w, h, 0, pixels)
}

/// `colour_type` 0 = grey, 2 = RGB (8-bit).
fn write_png(path: &Path, w: usize, h: usize, colour_type: u8, pixels: &[u8]) -> Res<()> {
    let bpp = if colour_type == 2 { 3 } else { 1 };
    let mut raw = Vec::with_capacity((w * bpp + 1) * h);
    for y in 0..h {
        raw.push(0);
        raw.extend_from_slice(&pixels[y * w * bpp..(y + 1) * w * bpp]);
    }
    let mut z = vec![0x78, 0x01];
    let mut chunks = raw.chunks(65535).peekable();
    while let Some(c) = chunks.next() {
        z.push(u8::from(chunks.peek().is_none()));
        z.extend_from_slice(&(c.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(c.len() as u16)).to_le_bytes());
        z.extend_from_slice(c);
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut chunk = |kind: &[u8; 4], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc32(&body).to_be_bytes());
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, colour_type, 0, 0, 0]);
    chunk(b"IHDR", &ihdr);
    if colour_type == 2 {
        // Tagged sRGB (perceptual intent), so a viewer shows what is meant.
        chunk(b"sRGB", &[0]);
    }
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    File::create(path)?.write_all(&out)?;
    Ok(())
}

// ------------------------------------------------------------------ info

fn info(path: &Path) -> Res<()> {
    let mut d = Decoder::new(BufReader::new(File::open(path)?))?;
    let (w, h) = d.dimensions()?;
    println!("{}: {w}x{h}, {:?}", path.display(), d.colortype()?);
    for (name, tag) in [
        ("ICC", tiff::tags::Tag::IccProfile),
        ("Software", tiff::tags::Tag::Software),
        ("ImageDescription", tiff::tags::Tag::ImageDescription),
    ] {
        if let Ok(v) = d.get_tag_u8_vec(tag) {
            let txt: String = v
                .iter()
                .map(|&b| if (32..127).contains(&b) { b as char } else { '.' })
                .collect();
            let shown: String = txt.chars().take(if name == "ICC" { 400 } else { 600 }).collect();
            println!("  {name} ({} bytes): {shown}", v.len());
        } else if let Ok(s) = d.get_tag_ascii_string(tag) {
            println!("  {name}: {}", s.chars().take(600).collect::<String>());
        }
    }
    Ok(())
}

// --------------------------------------------------------------- profile

/// `profile <raw.tif>`: mean of each channel along lines running in from
/// each edge (rows from the top and bottom, columns from the left and
/// right, over the middle half of the other direction), to see where a
/// film border is and how clear it is.
fn profile(path: &Path) -> Res<()> {
    let mut d = Decoder::new(BufReader::new(File::open(path)?))?;
    let (w, h) = d.dimensions()?;
    let (w, h) = (w as usize, h as usize);
    let v: Vec<f32> = match d.read_image()? {
        DecodingResult::U16(v) => v.iter().map(|&x| f32::from(x) / 65535.0).collect(),
        DecodingResult::U8(v) => v.iter().map(|&x| f32::from(x) / 255.0).collect(),
        _ => return Err("8- or 16-bit only".into()),
    };
    let ch = v.len() / (w * h);
    let px = |x: usize, y: usize, c: usize| v[(y * w + x) * ch + c];
    let (x0, x1) = (w / 4, 3 * w / 4);
    let (y0, y1) = (h / 4, 3 * h / 4);
    let n = 400usize;
    for (name, count, along) in [("TOP rows", n, 0), ("BOTTOM rows", n, 1), ("LEFT cols", n, 2), ("RIGHT cols", n, 3)] {
        println!("{name} (distance from the edge: mean R G B)");
        let mut i = 0;
        while i < count {
            let mut m = [0f64; 3];
            let mut cnt = 0f64;
            match along {
                0 | 1 => {
                    let y = if along == 0 { i } else { h - 1 - i };
                    for x in (x0..x1).step_by(3) {
                        for c in 0..ch.min(3) { m[c] += f64::from(px(x, y, c)); }
                        cnt += 1.0;
                    }
                }
                _ => {
                    let x = if along == 2 { i } else { w - 1 - i };
                    for y in (y0..y1).step_by(3) {
                        for c in 0..ch.min(3) { m[c] += f64::from(px(x, y, c)); }
                        cnt += 1.0;
                    }
                }
            }
            println!("  {:>4}: {:.4} {:.4} {:.4}", i, m[0] / cnt, m[1] / cnt, m[2] / cnt);
            i += if i < 100 { 5 } else { 25 };
        }
    }
    Ok(())
}

// ------------------------------------------------------------------- fit

/// Pairs (SilverFast, editor) of linear sRGB at 1/4 size over the overlap.
fn pairs(sf: &Plane, ed: &Plane, p: Place) -> Vec<([f32; 3], [f32; 3])> {
    let f = 4;
    let (s4, e4) = (reduce(sf, f), reduce(ed, f));
    let (mx, my) = (s4.w / 50, s4.h / 50);
    let mut out = Vec::new();
    for y in my..s4.h - my {
        for x in mx..s4.w - mx {
            let fx = (x as f32 + 0.5) * f as f32;
            let fy = (y as f32 + 0.5) * f as f32;
            let ex = (p.s * fx + p.dx) / f as f32;
            let ey = (p.s * fy + p.dy) / f as f32;
            if let Some(e) = sample_rgb(&e4, ex, ey) {
                let o = (y * s4.w + x) * 3;
                out.push(([s4.rgb[o], s4.rgb[o + 1], s4.rgb[o + 2]], e));
            }
        }
    }
    out
}

/// Least squares for each of 3 outputs: rows are (target, input); each row
/// of the design matrix is `feat(input)`; returns w[output][feature].
fn lsq(rows: &[([f32; 3], [f32; 3])], feat: &dyn Fn([f32; 3]) -> Vec<f64>) -> Vec<Vec<f64>> {
    let n = feat([0.0; 3]).len();
    let mut ata = vec![vec![0f64; n]; n];
    let mut aty = vec![vec![0f64; n]; 3];
    for (t, i) in rows {
        let a = feat(*i);
        for r in 0..n {
            for c in 0..n {
                ata[r][c] += a[r] * a[c];
            }
            for k in 0..3 {
                aty[k][r] += a[r] * f64::from(t[k]);
            }
        }
    }
    let mut w = vec![vec![0f64; n]; 3];
    for k in 0..3 {
        let mut m: Vec<Vec<f64>> = (0..n)
            .map(|r| {
                let mut row = ata[r].clone();
                row.push(aty[k][r]);
                row
            })
            .collect();
        for c in 0..n {
            let piv = (c..n)
                .max_by(|&a, &b| m[a][c].abs().total_cmp(&m[b][c].abs()))
                .unwrap();
            m.swap(c, piv);
            for r in 0..n {
                if r != c {
                    let fct = m[r][c] / m[c][c];
                    for cc in c..=n {
                        let v = m[c][cc];
                        m[r][cc] -= fct * v;
                    }
                }
            }
        }
        for c in 0..n {
            w[k][c] = m[c][n] / m[c][c];
        }
    }
    w
}

fn mean_de(rows: &[([f32; 3], [f32; 3])], map: &dyn Fn([f32; 3]) -> [f32; 3]) -> f64 {
    let mut s = 0f64;
    let mut n = 0f64;
    for (t, i) in rows.iter().step_by(3) {
        s += f64::from(de2000(lab(*t), lab(map(*i))));
        n += 1.0;
    }
    s / n
}

fn fit(sf_path: &Path, ed_path: &Path) -> Res<()> {
    let sf = read_grey(sf_path)?;
    let ed = read_grey(ed_path)?;
    let (p, corr) = align(&sf, &ed)?;
    println!("alignment {p:?} correlation {corr:.4}");
    let rows = pairs(&sf, &ed, p);
    println!("{} pixel pairs", rows.len());
    let ident = |i: [f32; 3]| i;
    println!(
        "as it is:                                      mean dE {:.2}",
        mean_de(&rows, &ident)
    );

    // 1. One curve per channel (encoded values, 32 bins by editor value).
    const NB: usize = 32;
    let mut curve = [[(0f64, 0f64); NB]; 3]; // (sum SF encoded, count)
    let mut edmean = [[0f64; NB]; 3];
    for (t, i) in &rows {
        for k in 0..3 {
            let e = linear_to_srgb(i[k]);
            let b = ((e * NB as f32) as usize).min(NB - 1);
            curve[k][b].0 += f64::from(linear_to_srgb(t[k]));
            curve[k][b].1 += 1.0;
            edmean[k][b] += f64::from(e);
        }
    }
    println!("\nPer-channel tone curve, editor value -> SilverFast value (0..255):");
    println!("  editor |   R: SF  (SF-ed) |   G: SF  (SF-ed) |   B: SF  (SF-ed) | pixels");
    for b in 0..NB {
        if curve[0][b].1 < 200.0 {
            continue;
        }
        let mut line = format!("  {:>5.0}  ", edmean[0][b] / curve[0][b].1 * 255.0);
        for k in 0..3 {
            let (s, c) = curve[k][b];
            let ed_v = edmean[k][b] / c * 255.0;
            line += &format!("| {:>6.1} ({:>+5.1})   ", s / c * 255.0, s / c * 255.0 - ed_v);
        }
        println!("{line}| {}", curve[0][b].1);
    }
    let curve_map = |i: [f32; 3]| {
        let mut o = [0f32; 3];
        for k in 0..3 {
            let e = linear_to_srgb(i[k]) * NB as f32 - 0.5;
            let b0 = (e.floor().max(0.0) as usize).min(NB - 1);
            let b1 = (b0 + 1).min(NB - 1);
            let val = |b: usize| {
                let (s, c) = curve[k][b];
                if c < 1.0 { None } else { Some(s / c) }
            };
            let v = match (val(b0), val(b1)) {
                (Some(a), Some(b)) => a + (b - a) * f64::from((e - b0 as f32).clamp(0.0, 1.0)),
                (Some(a), None) | (None, Some(a)) => a,
                _ => f64::from(linear_to_srgb(i[k])),
            };
            o[k] = srgb_to_linear(v as f32);
        }
        o
    };
    println!(
        "\nafter per-channel curves only:                 mean dE {:.2}",
        mean_de(&rows, &curve_map)
    );

    // 2. A 3x3 matrix in linear light (no offset), and with an offset.
    let w3 = lsq(&rows, &|i| vec![f64::from(i[0]), f64::from(i[1]), f64::from(i[2])]);
    let m3 = |i: [f32; 3]| {
        let mut o = [0f32; 3];
        for k in 0..3 {
            o[k] = (w3[k][0] * f64::from(i[0])
                + w3[k][1] * f64::from(i[1])
                + w3[k][2] * f64::from(i[2])) as f32;
        }
        o
    };
    println!(
        "after a 3x3 matrix in linear light:            mean dE {:.2}",
        mean_de(&rows, &m3)
    );
    for k in 0..3 {
        println!(
            "  SF_{} = {:.3} R + {:.3} G + {:.3} B (editor)",
            ["R", "G", "B"][k],
            w3[k][0],
            w3[k][1],
            w3[k][2]
        );
    }
    let w4 = lsq(&rows, &|i| vec![f64::from(i[0]), f64::from(i[1]), f64::from(i[2]), 1.0]);
    let m4 = |i: [f32; 3]| {
        let mut o = [0f32; 3];
        for k in 0..3 {
            o[k] = (w4[k][0] * f64::from(i[0])
                + w4[k][1] * f64::from(i[1])
                + w4[k][2] * f64::from(i[2])
                + w4[k][3]) as f32;
        }
        o
    };
    println!(
        "after a 3x3 matrix plus offset (linear):       mean dE {:.2}",
        mean_de(&rows, &m4)
    );
    println!("  offsets {:+.4} {:+.4} {:+.4}", w4[0][3], w4[1][3], w4[2][3]);

    // 2b. Each channel alone: gain and offset in linear light (no mixing).
    let mut gp = [(0f64, 0f64); 3];
    for k in 0..3 {
        let (mut n, mut sx, mut sy, mut sxx, mut sxy) = (0f64, 0f64, 0f64, 0f64, 0f64);
        for (t, i) in &rows {
            let (x, y) = (f64::from(i[k]), f64::from(t[k]));
            n += 1.0;
            sx += x;
            sy += y;
            sxx += x * x;
            sxy += x * y;
        }
        let g = (n * sxy - sx * sy) / (n * sxx - sx * sx);
        gp[k] = (g, (sy - g * sx) / n);
    }
    let md = |i: [f32; 3]| {
        let mut o = [0f32; 3];
        for k in 0..3 {
            o[k] = (gp[k].0 * f64::from(i[k]) + gp[k].1) as f32;
        }
        o
    };
    println!(
        "after a gain and offset per channel (linear):  mean dE {:.2}",
        mean_de(&rows, &md)
    );
    for k in 0..3 {
        println!(
            "  {}: SF = {:.3} x editor {:+.4}   (gain as density {:+.3})",
            ["R", "G", "B"][k],
            gp[k].0,
            gp[k].1,
            -gp[k].0.log10()
        );
    }

    // 3. The same in encoded (gamma) values.
    let enc_rows: Vec<([f32; 3], [f32; 3])> = rows
        .iter()
        .map(|(t, i)| {
            (
                [linear_to_srgb(t[0]), linear_to_srgb(t[1]), linear_to_srgb(t[2])],
                [linear_to_srgb(i[0]), linear_to_srgb(i[1]), linear_to_srgb(i[2])],
            )
        })
        .collect();
    let we = lsq(&enc_rows, &|i| vec![f64::from(i[0]), f64::from(i[1]), f64::from(i[2]), 1.0]);
    let me = |i: [f32; 3]| {
        let e = [linear_to_srgb(i[0]), linear_to_srgb(i[1]), linear_to_srgb(i[2])];
        let mut o = [0f32; 3];
        for k in 0..3 {
            let v = we[k][0] * f64::from(e[0])
                + we[k][1] * f64::from(e[1])
                + we[k][2] * f64::from(e[2])
                + we[k][3];
            o[k] = srgb_to_linear(v.clamp(0.0, 1.0) as f32);
        }
        o
    };
    println!(
        "after a 3x3 matrix plus offset (encoded):      mean dE {:.2}",
        mean_de(&rows, &me)
    );
    for k in 0..3 {
        println!(
            "  SF_{} = {:.3} R + {:.3} G + {:.3} B {:+.3}",
            ["R", "G", "B"][k],
            we[k][0],
            we[k][1],
            we[k][2],
            we[k][3]
        );
    }
    Ok(())
}

// ----------------------------------------------------------------- sheet

/// The exposures tried (Auto's own is 0). Auto's other settings are unchanged.
const SWEEP: [f32; 5] = [0.0, 0.7, 1.0, 1.1, 1.2];
/// Linear output at or above this counts as "at white" (16-bit full scale
/// is 1.0; allows for the 8-bit and rounding noise of a read-back).
const WHITE: f32 = 0.999;

fn pix(p: &Plane, i: usize) -> [f32; 3] {
    if p.rgb.is_empty() {
        [p.y[i]; 3]
    } else {
        [p.rgb[i * 3], p.rgb[i * 3 + 1], p.rgb[i * 3 + 2]]
    }
}

fn sample_px(p: &Plane, x: f32, y: f32) -> Option<[f32; 3]> {
    if !p.rgb.is_empty() {
        return sample_rgb(p, x, y);
    }
    let g = Grid { l: &p.y, w: p.w, h: p.h };
    sample(&g, x, y).map(|v| [v; 3])
}

fn nearest(p: &Plane, x: f32, y: f32) -> Option<[f32; 3]> {
    let (xi, yi) = (x.floor(), y.floor());
    if xi < 0.0 || yi < 0.0 || xi >= p.w as f32 || yi >= p.h as f32 {
        return None;
    }
    Some(pix(p, yi as usize * p.w + xi as usize))
}

fn at_white(c: [f32; 3]) -> (bool, bool) {
    (
        c.iter().any(|&v| v >= WHITE),
        c.iter().all(|&v| v >= WHITE),
    )
}

/// Native-resolution counts of output at white, on a grid of every 8th
/// pixel in each direction with the outer 2% left out: (any channel, all).
fn saturation(p: &Plane) -> (f64, f64, usize) {
    let (mx, my) = (p.w / 50, p.h / 50);
    let (mut any, mut all, mut n) = (0usize, 0usize, 0usize);
    let mut y = my;
    while y < p.h - my {
        let mut x = mx;
        while x < p.w - mx {
            let (a, b) = at_white(pix(p, y * p.w + x));
            any += usize::from(a);
            all += usize::from(b);
            n += 1;
            x += 8;
        }
        y += 8;
    }
    (100.0 * any as f64 / n as f64, 100.0 * all as f64 / n as f64, n)
}

fn enc8(c: [f32; 3]) -> [u8; 3] {
    [0, 1, 2].map(|k| (linear_to_srgb(c[k]) * 255.0).round() as u8)
}

/// Panels laid out 3 across: SilverFast, then one per exposure. A SilverFast
/// region `(x0, y0, w, h)` (its own full-size pixels) shown at 1/`f`; the
/// editor is read through the same fixed placement. `marked` paints output
/// at white (any channel, in the native pixel) magenta.
#[allow(clippy::too_many_arguments)]
fn panels(
    path: &Path,
    sf: &Plane,
    eds: &[Plane],
    p: Place,
    (x0, y0, w, h): (usize, usize, usize, usize),
    f: usize,
    marked: bool,
) -> Res<()> {
    let (pw, ph) = (w / f, h / f);
    let gap = 6;
    let cols = 3;
    let n = 1 + eds.len();
    let rows = n.div_ceil(cols);
    let (tw, th) = (cols * pw + (cols - 1) * gap, rows * ph + (rows - 1) * gap);
    let mut img = vec![90u8; tw * th * 3];
    let (sf_r, ed_r): (Option<Plane>, Vec<Option<Plane>>) = if f == 1 {
        (None, eds.iter().map(|_| None).collect())
    } else {
        (Some(reduce(sf, f)), eds.iter().map(|e| Some(reduce(e, f))).collect())
    };
    for k in 0..n {
        let (col, row) = (k % cols, k / cols);
        let (ox0, oy0) = (col * (pw + gap), row * (ph + gap));
        for oy in 0..ph {
            for ox in 0..pw {
                let fx = (x0 + ox * f) as f32 + f as f32 / 2.0;
                let fy = (y0 + oy * f) as f32 + f as f32 / 2.0;
                let (colour, white) = if k == 0 {
                    let c = match &sf_r {
                        Some(r) => nearest(r, fx / f as f32, fy / f as f32),
                        None => nearest(sf, fx, fy),
                    };
                    let nat = nearest(sf, fx, fy).map(|c| at_white(c).0);
                    (c, nat)
                } else {
                    let (ex, ey) = (p.s * fx + p.dx, p.s * fy + p.dy);
                    let c = match &ed_r[k - 1] {
                        Some(r) => sample_px(r, ex / f as f32, ey / f as f32),
                        None => sample_px(&eds[k - 1], ex, ey),
                    };
                    (c, nearest(&eds[k - 1], ex, ey).map(|c| at_white(c).0))
                };
                let rgb = match (colour, white) {
                    (Some(_), Some(true)) if marked => [255, 0, 255],
                    (Some(c), _) => enc8(c),
                    _ => [40, 40, 40],
                };
                let q = ((oy0 + oy) * tw + ox0 + ox) * 3;
                img[q..q + 3].copy_from_slice(&rgb);
            }
        }
    }
    write_png(path, tw, th, 2, &img)
}

fn sheet(sf_path: &Path, scan: &Path, out: &Path) -> Res<()> {
    std::fs::create_dir_all(out)?;
    let sf = read_grey(sf_path)?;
    let mut eds = Vec::new();
    for e in SWEEP {
        let d = out.join(format!("exposure{e:+.1}"));
        export_editor_at(scan, &d, Some(e))?;
        eds.push(read_grey(&d.join("editor.tif"))?);
    }
    // One placement, found on Auto's own picture and kept for the sweep, and
    // one mask (SilverFast's interior), so every row scores the same area.
    let (p, corr) = align(&sf, &eds[0])?;
    let f = 4;
    let s4 = reduce(&sf, f);
    let (mx, my) = (s4.w / 50, s4.h / 50);
    let mut r = String::new();
    writeln!(r, "SilverFast: {} ({}x{})", sf_path.display(), sf.w, sf.h)?;
    writeln!(r, "Raw scan:   {}", scan.display())?;
    writeln!(
        r,
        "Placement (fixed for every row, found on Auto at exposure 0): s {:.4}, dx {:.1}, dy {:.1}, lightness correlation {:.4}",
        p.s, p.dx, p.dy, corr
    )?;
    writeln!(
        r,
        "Colour difference at 1/4 size over the same SilverFast interior (outer 2% left out), CIE dE 2000 in Lab (D65), both read as sRGB (grey as Gray Gamma 2.2).\n\
         Saturation: output at white (linear >= {WHITE}), native pixels, every 8th pixel each way, outer 2% of that picture left out; 'any' = at least one channel, 'all' = every channel."
    )?;
    let (sa, sl, sn) = saturation(&sf);
    writeln!(r, "SilverFast itself: any {sa:.3}%  all {sl:.3}%  ({sn} samples)\n")?;
    writeln!(r, "Exposure   mean dE   95th dE   mean dL*   sat any   sat all   samples")?;
    for (i, e) in SWEEP.iter().enumerate() {
        let e4 = reduce(&eds[i], f);
        let (mut des, mut dl) = (Vec::new(), 0f64);
        for y in my..s4.h - my {
            for x in mx..s4.w - mx {
                let fx = (x as f32 + 0.5) * f as f32;
                let fy = (y as f32 + 0.5) * f as f32;
                let (ex, ey) = ((p.s * fx + p.dx) / f as f32, (p.s * fy + p.dy) / f as f32);
                let Some(c) = sample_px(&e4, ex, ey) else {
                    continue;
                };
                let (a, b) = (lab(pix(&s4, y * s4.w + x)), lab(c));
                des.push(de2000(a, b));
                dl += f64::from(b[0] - a[0]);
            }
        }
        if des.is_empty() {
            return Err("no overlap".into());
        }
        let mean = des.iter().map(|&d| f64::from(d)).sum::<f64>() / des.len() as f64;
        des.sort_by(f32::total_cmp);
        let (any, all, n) = saturation(&eds[i]);
        writeln!(
            r,
            "{e:>+7.1}   {mean:>8.2}  {:>8.2}  {:>+9.2}  {any:>7.3}%  {all:>7.3}%  {n}",
            percentile(&des, 0.95),
            dl / des.len() as f64
        )?;
    }
    println!("{r}");
    // Where to look closely: the SilverFast region whose picture at +1.1
    // has the most output at white, and the region SilverFast shows brightest.
    let (cell, win) = (50usize, 6usize);
    let (cx, cy) = (sf.w / cell, sf.h / cell);
    let hot = SWEEP.iter().position(|&e| (e - 1.1).abs() < 1e-3).unwrap_or(0);
    let mut sat = vec![0u32; cx * cy];
    let mut bright = vec![0f32; cx * cy];
    for j in 0..cy {
        for i in 0..cx {
            let (mut s, mut b) = (0u32, 0f32);
            for v in (0..cell).step_by(5) {
                for u in (0..cell).step_by(5) {
                    let (fx, fy) = ((i * cell + u) as f32, (j * cell + v) as f32);
                    if let Some(c) = nearest(&eds[hot], p.s * fx + p.dx, p.s * fy + p.dy) {
                        s += u32::from(at_white(c).0);
                    }
                    b += sf.y[(j * cell + v) * sf.w + i * cell + u];
                }
            }
            sat[j * cx + i] = s;
            bright[j * cx + i] = b;
        }
    }
    let best = |score: &dyn Fn(usize) -> f64| {
        let mut b = (f64::MIN, 0usize, 0usize);
        for j in 2..cy.saturating_sub(win + 2) {
            for i in 2..cx.saturating_sub(win + 2) {
                let t: f64 = (0..win)
                    .flat_map(|v| (0..win).map(move |u| (j + v) * cx + i + u))
                    .map(score)
                    .sum();
                if t > b.0 {
                    b = (t, i, j);
                }
            }
        }
        b
    };
    let w = win * cell;
    let (_, hi, hj) = best(&|k| f64::from(sat[k]));
    let (_, bi, bj) = best(&|k| f64::from(bright[k]));
    panels(&out.join("overview.png"), &sf, &eds, p, (0, 0, sf.w / 6 * 6, sf.h / 6 * 6), 6, false)?;
    panels(&out.join("overview-marked.png"), &sf, &eds, p, (0, 0, sf.w / 6 * 6, sf.h / 6 * 6), 6, true)?;
    for (name, (i, j)) in [("clipped", (hi, hj)), ("brightest", (bi, bj))] {
        let region = (i * cell, j * cell, w, w);
        panels(&out.join(format!("crop-{name}.png")), &sf, &eds, p, region, 1, false)?;
        panels(&out.join(format!("crop-{name}-marked.png")), &sf, &eds, p, region, 1, true)?;
        writeln!(r, "crop-{name}: SilverFast pixels x {}..{}, y {}..{}", region.0, region.0 + w, region.1, region.1 + w)?;
    }
    writeln!(
        r,
        "\nPictures (sRGB-tagged PNG): panels run left to right, top to bottom: SilverFast, then Auto at exposure {:?}. \
         Magenta = output at white in at least one channel. overview = whole frame at 1/6; crops = native pixels.",
        SWEEP
    )?;
    std::fs::write(out.join("sheet.txt"), &r)?;
    println!("wrote sheet.txt and the pictures in {}", out.display());
    Ok(())
}
