//! The editor's Auto against SilverFast's own conversion (stage 3, Task 16).
//!
//! - `silverfast-benchmark export <raw scan> <out dir>`: opens the raw
//!   negative, asks Auto for the conversion (`AutoMode::Start`, nothing else
//!   touched), and writes `editor.tif`: the whole frame, original size,
//!   16-bit, uncompressed, in Gray Gamma 2.2 (grey scans only for now).
//! - `silverfast-benchmark compare <silverfast.tif> <editor.tif> <out dir>`:
//!   lines the two up (the SilverFast file is cropped and may be another size:
//!   the best match of scale and offset, found on reduced copies and refined
//!   at full size, **reported**), then, for the overlap, reports the colour
//!   difference (CIE ΔE 2000: mean, 95th and 99th percentile, worst), the
//!   mean signed lightness difference, a table by tone, and writes
//!   `compare.txt` and `compare.png` (SilverFast | editor | where they differ).
//! - `silverfast-benchmark run <silverfast.tif> <raw scan> <out dir>`: both.
//!
//! Grey only for now: both sides are read as Gray Gamma 2.2 (what
//! SilverFast's `GammaMakernotes="2.2"` says, and what the export writes),
//! taken to CIE L* against a D50 white. For neutral colours ΔE 2000 reduces
//! to the lightness difference over its weighting `S_L`, which is computed
//! exactly; no profile conversion is involved, so no Little CMS. A colour
//! version needs one (both to Lab, D50).

use std::error::Error;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufReader, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use pe_engine::{
    AutoMode, Destination, DestinationNow, EditDoc, ExportFormat, ExportSize, ExportSpec,
    Linearizer, OutputProfile, Progress, Renderer, ScanMemory, SourceFile, TileCache, cache_budget,
    classify, destination_now, export, load_scan, scan_bytes_needed,
};
use pe_io::Channels;
use tiff::decoder::{Decoder, DecodingResult};

type Res<T> = Result<T, Box<dyn Error>>;

fn main() -> Res<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["export", scan, out] => export_editor(Path::new(scan), Path::new(out)),
        ["compare", sf, ed, out] => compare(Path::new(sf), Path::new(ed), Path::new(out)),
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
                 silverfast-benchmark run <silverfast.tif> <raw scan> <out dir>"
            );
            std::process::exit(2);
        }
    }
}

// ---------------------------------------------------------------- export

fn export_editor(scan_path: &Path, outdir: &Path) -> Res<()> {
    std::fs::create_dir_all(outdir)?;
    let outdir = outdir.canonicalize()?;
    let mut src = SourceFile::open(scan_path)?;
    let opened = src.stamp()?;
    let header = src.header()?;
    if header.image.channels != Channels::Gray {
        return Err("colour scans are not handled yet (grey only)".into());
    }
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
    let auto = renderer.auto_conversion(&bare, AutoMode::Start, None, true, None)?;
    println!(
        "Auto: base {:?} from {:?}; black {:?}, white {:?}; exposure {}, contrast {}",
        auto.conversion.base,
        auto.conversion.base_from,
        auto.conversion.shadows,
        auto.conversion.highlights,
        auto.conversion.exposure,
        auto.conversion.contrast,
    );
    let doc = EditDoc {
        conversion: Some(auto.conversion),
        ..bare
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
        profile: OutputProfile::GrayGamma22,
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

// --------------------------------------------------------------- compare

struct Plane {
    w: usize,
    h: usize,
    /// Linear light Y, 0..1, row-major.
    y: Vec<f32>,
}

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
    if enc.len() != w * h {
        return Err(format!("{}: not a one-channel file", path.display()).into());
    }
    Ok(Plane {
        w,
        h,
        y: enc.iter().map(|&v| v.powf(2.2)).collect(),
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
        };
    }
    let (w, h) = (p.w / f, p.h / f);
    let mut y = vec![0f32; w * h];
    for oy in 0..h {
        for ox in 0..w {
            let mut s = 0f32;
            for j in 0..f {
                let row = (oy * f + j) * p.w + ox * f;
                for i in 0..f {
                    s += p.y[row + i];
                }
            }
            y[oy * w + ox] = s / (f * f) as f32;
        }
    }
    Plane { w, h, y }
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
    let mut raw = Vec::with_capacity((w + 1) * h);
    for y in 0..h {
        raw.push(0);
        raw.extend_from_slice(&pixels[y * w..(y + 1) * w]);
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
    ihdr.extend_from_slice(&[8, 0, 0, 0, 0]);
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    File::create(path)?.write_all(&out)?;
    Ok(())
}
