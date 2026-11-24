//! The editor's Curves against Photoshop's (stage 2, Task 20 step 4; call C6).
//!
//! `photoshop-curves export <scan> <outdir>` writes, into `outdir`:
//! - `check.icc`: ProPhoto RGB's primaries and white with the sRGB curve.
//!   A file in it holds exactly the perceptual values the editor's Curves
//!   works on, so Photoshop's Curves sees the same numbers.
//! - `base.tif`: the scan exported by the engine untouched (original size,
//!   16-bit, uncompressed, in `check.icc`).
//! - `editor_<case>.tif`: the same with each case's curves.
//! - `ps_apply.jsx`: a Photoshop script that opens `base.tif`, applies each
//!   case's points and saves `ps_<case>_<way>.tif`.
//!
//! `photoshop-curves compare <a.tif> <b.tif>` prints the mean, the 99th
//! percentile and the worst difference, in 8-bit steps, over all channels.

use std::error::Error;
use std::fmt::Write as _;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use lcms2::{CIExyY, CIExyYTRIPLE, Profile, ToneCurve};
use pe_color::IccProfile;
use pe_engine::{
    Destination, DestinationNow, EditDoc, ExportFormat, ExportSize, ExportSpec, InputProfileChoice,
    Linearizer, OutputProfile, Progress, Renderer, ScanMemory, SourceFile, TileCache, Tone,
    cache_budget, classify, destination_now, export, load_scan, scan_bytes_needed,
};

type Res<T> = Result<T, Box<dyn Error>>;
type Pts = Vec<(u8, u8)>;

/// One check: points for master, red, green, blue, in 0..=255 as typed into
/// Photoshop's Input and Output boxes.
struct Case {
    name: &'static str,
    master: Pts,
    red: Pts,
    green: Pts,
    blue: Pts,
}

fn cases() -> Vec<Case> {
    let id = || vec![(0, 0), (255, 255)];
    vec![
        // Colours and master together: tests the order (call C6) and moved
        // end points.
        Case {
            name: "a",
            master: vec![(0, 0), (64, 50), (180, 205), (255, 255)],
            red: vec![(0, 0), (128, 150), (255, 255)],
            green: id(),
            blue: vec![(0, 15), (120, 110), (255, 240)],
        },
        // A steep master curve whose spline overshoots: tests the shape
        // between points and the clamp at 0 and 255.
        Case {
            name: "b",
            master: vec![(0, 0), (60, 30), (128, 200), (200, 230), (255, 255)],
            red: id(),
            green: id(),
            blue: id(),
        },
    ]
}

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["export", scan, outdir] => export_all(Path::new(scan), Path::new(outdir)),
        ["compare", a, b] => compare(Path::new(a), Path::new(b)),
        _ => Err("usage: photoshop-curves export <scan> <outdir> | compare <a.tif> <b.tif>".into()),
    }
}

fn check_profile() -> Res<Vec<u8>> {
    let d50 = CIExyY {
        x: 0.3457,
        y: 0.3585,
        Y: 1.0,
    };
    let xy = |x, y| CIExyY { x, y, Y: 1.0 };
    let prophoto = CIExyYTRIPLE {
        Red: xy(0.7347, 0.2653),
        Green: xy(0.1596, 0.8404),
        Blue: xy(0.0366, 0.0001),
    };
    // IEC 61966-2.1, as make_profiles states it (lcms2 type 4 is ICC type 3).
    let srgb =
        ToneCurve::new_parametric(4, &[2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045])?;
    let mut p = Profile::new_rgb(&d50, &prophoto, &[&srgb, &srgb, &srgb])?;
    p.set_default_profile_id();
    Ok(p.icc()?)
}

fn to_curve(pts: &Pts) -> pe_engine::Curve {
    let mut c = pe_engine::Curve::identity();
    c.points = pts
        .iter()
        .map(|&(x, y)| [f32::from(x) / 255.0, f32::from(y) / 255.0])
        .collect();
    c
}

fn export_all(scan_path: &Path, outdir: &Path) -> Res<()> {
    std::fs::create_dir_all(outdir)?;
    let outdir = outdir.canonicalize()?;
    let icc = check_profile()?;
    std::fs::write(outdir.join("check.icc"), &icc)?;

    let mut src = SourceFile::open(scan_path)?;
    let opened = src.stamp()?;
    let header = src.header()?;
    let profile = header
        .meta
        .icc
        .as_deref()
        .and_then(|b| IccProfile::from_bytes(b).ok());
    let (lin, built_for) = match &profile {
        Some(p) => (Linearizer::from_profile(p), p.hash()),
        None => (Linearizer::identity(), 0),
    };
    let memory = ScanMemory::new(4 << 30);
    let needed = scan_bytes_needed(&header).ok_or("too large")?;
    let grant = memory.reserve(needed).ok_or("over budget")?;
    let cancel = AtomicBool::new(false);
    let progress = Progress {
        report: &|_| {},
        cancel: &cancel,
    };
    let scan = load_scan(&mut src, opened, &lin, built_for, grant, &progress)?;
    let level0 = scan.level0_only();
    let renderer = Renderer::new(
        level0.clone(),
        Arc::new(TileCache::new(cache_budget(8 << 30))),
    );
    let spec = ExportSpec {
        format: ExportFormat::Tiff {
            sixteen_bit: true,
            lzw: false,
        },
        size: ExportSize::Original,
        profile: OutputProfile::Custom {
            name: "ProPhoto primaries, sRGB curve (check)".into(),
            icc_base64: STANDARD.encode(&icc),
        },
    };
    let film = classify(&header.meta, header.image.channels, None);
    let write = |tone: Tone, dest: PathBuf| -> Res<()> {
        let doc = EditDoc {
            film: film.clone(),
            input_profile: InputProfileChoice::Auto,
            tone,
            ..EditDoc::default()
        };
        let expected = match destination_now(&dest, &level0) {
            DestinationNow::Present(stamp) => Destination::Confirmed(stamp),
            _ => Destination::Absent,
        };
        export(
            &renderer, &level0, &doc, &spec, None, &dest, expected, &memory, &progress,
        )?;
        println!("wrote {}", dest.display());
        Ok(())
    };

    write(Tone::default(), outdir.join("base.tif"))?;
    for c in cases() {
        let mut tone = Tone::default();
        tone.curves.master = to_curve(&c.master);
        tone.curves.red = to_curve(&c.red);
        tone.curves.green = to_curve(&c.green);
        tone.curves.blue = to_curve(&c.blue);
        write(tone, outdir.join(format!("editor_{}.tif", c.name)))?;
    }
    std::fs::write(outdir.join("ps_apply.jsx"), jsx(&outdir)?)?;
    println!("wrote {}", outdir.join("ps_apply.jsx").display());
    Ok(())
}

fn js_pts(p: &Pts) -> String {
    let inner: Vec<String> = p.iter().map(|(x, y)| format!("[{x},{y}]")).collect();
    format!("[{}]", inner.join(","))
}

/// The Photoshop script. Each case once as one Curves step (what its dialog
/// does); case a also as two steps each way round, to show the order.
fn jsx(outdir: &Path) -> Res<String> {
    // On Windows, canonicalize gives a `\\?\C:\...` path, which Photoshop
    // cannot open; drop that prefix before writing the script.
    let dir = outdir.display().to_string();
    let dir = dir.strip_prefix(r"\\?\").unwrap_or(&dir).replace('\\', "/");
    let mut s = String::new();
    writeln!(
        s,
        r#"app.displayDialogs = DialogModes.NO;
var DIR = "{dir}";
function curves(chs) {{
  var d = new ActionDescriptor(); var l = new ActionList();
  for (var i = 0; i < chs.length; i++) {{
    var c = new ActionDescriptor(); var r = new ActionReference();
    r.putEnumerated(charIDToTypeID("Chnl"), charIDToTypeID("Chnl"), charIDToTypeID(chs[i][0]));
    c.putReference(charIDToTypeID("Chnl"), r);
    var pl = new ActionList();
    for (var j = 0; j < chs[i][1].length; j++) {{
      var p = new ActionDescriptor();
      p.putDouble(charIDToTypeID("Hrzn"), chs[i][1][j][0]);
      p.putDouble(charIDToTypeID("Vrtc"), chs[i][1][j][1]);
      pl.putObject(charIDToTypeID("Pnt "), p);
    }}
    c.putList(charIDToTypeID("Crv "), pl);
    l.putObject(charIDToTypeID("CrvA"), c);
  }}
  d.putList(charIDToTypeID("Adjs"), l);
  executeAction(charIDToTypeID("Crvs"), d, DialogModes.NO);
}}
function run(name, steps) {{
  var doc = app.open(new File(DIR + "/base.tif"));
  for (var k = 0; k < steps.length; k++) curves(steps[k]);
  var o = new TiffSaveOptions();
  o.imageCompression = TIFFEncoding.NONE; o.embedColorProfile = true;
  o.byteOrder = ByteOrder.IBM; o.layers = false; o.alphaChannels = false;
  doc.saveAs(new File(DIR + "/ps_" + name + ".tif"), o, true, Extension.LOWERCASE);
  doc.close(SaveOptions.DONOTSAVECHANGES);
}}"#
    )?;
    for c in cases() {
        let m = format!("[\"Cmps\",{}]", js_pts(&c.master));
        let cols = format!(
            "[\"Rd  \",{}],[\"Grn \",{}],[\"Bl  \",{}]",
            js_pts(&c.red),
            js_pts(&c.green),
            js_pts(&c.blue)
        );
        writeln!(s, "run(\"{}_one\", [[{m},{cols}]]);", c.name)?;
        if c.name == "a" {
            writeln!(s, "run(\"a_colours_then_master\", [[{cols}],[{m}]]);")?;
            writeln!(s, "run(\"a_master_then_colours\", [[{m}],[{cols}]]);")?;
        }
    }
    writeln!(s, "\"done\";")?;
    Ok(s)
}

fn read16(path: &Path) -> Res<(u32, u32, Vec<u16>)> {
    let mut d = tiff::decoder::Decoder::new(File::open(path)?)?;
    let (w, h) = d.dimensions()?;
    match d.read_image()? {
        tiff::decoder::DecodingResult::U16(v) => Ok((w, h, v)),
        _ => Err(format!("{} is not 16-bit", path.display()).into()),
    }
}

fn compare(a: &Path, b: &Path) -> Res<()> {
    let (wa, ha, va) = read16(a)?;
    let (wb, hb, vb) = read16(b)?;
    if (wa, ha, va.len()) != (wb, hb, vb.len()) {
        return Err(format!(
            "sizes differ: {wa}x{ha} ({}) against {wb}x{hb} ({})",
            va.len(),
            vb.len()
        )
        .into());
    }
    // In 8-bit steps; histogram in hundredths of a step.
    let mut hist = vec![0u64; 25_601];
    let mut sum = 0.0f64;
    let mut worst = 0.0f64;
    for (x, y) in va.iter().zip(&vb) {
        let d = (f64::from(*x) - f64::from(*y)).abs() * 255.0 / 65535.0;
        sum += d;
        worst = worst.max(d);
        hist[((d * 100.0).round() as usize).min(25_600)] += 1;
    }
    let n = va.len() as u64;
    let target = (n as f64 * 0.99).ceil() as u64;
    let mut seen = 0;
    let mut p99 = 0.0;
    for (i, c) in hist.iter().enumerate() {
        seen += c;
        if seen >= target {
            p99 = i as f64 / 100.0;
            break;
        }
    }
    println!(
        "{} vs {}: mean {:.3}, 99% within {:.2}, worst {:.2} (8-bit steps, {} values)",
        a.file_name().unwrap_or_default().to_string_lossy(),
        b.file_name().unwrap_or_default().to_string_lossy(),
        sum / n as f64,
        p99,
        worst,
        n
    );
    Ok(())
}
