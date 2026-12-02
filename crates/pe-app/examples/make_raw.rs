//! Writes a generated 64 Bit HDRi RAW negative for `redraw_bench --raw`
//! (stage 3, Task 9). The same kind always makes the same bytes (a fixed
//! seed). An `out` that already exists is refused. The file is written a row
//! at a time, so memory use stays small however big the scan is.
//!
//! ```text
//! cargo run --release -p pe-app --example make_raw -- <kind> <out.tif> [--ir]
//! ```
//!
//! With `--ir` the file also carries a full-size 16-bit infrared page, as a
//! real 64 Bit HDRi RAW does (about 181.5 MB more for `frame120`). Without
//! it the file is RGB only and its results are labelled as such.
//!
//! Kinds:
//! - `frame120`: one 120 frame with a border, 5,500 × 6,800 (about 225 MB).
//! - `strip120`: a three-frame 120 strip, 5,500 × 16,500, border on the long
//!   edges (about 545 MB).
//! - `strip35`: a six-frame 35 mm strip with sprocket holes in an open
//!   holder, 29,000 × 3,000 (about 520 MB).
//! - `small`: a 1,200 × 1,800 frame, for a quick try.

use pe_testkit::{Holder, NegSpec, negative_to_writer};
use std::io::{BufWriter, Write};
use std::process::ExitCode;

/// A film base of orange-brown colour negative.
const BASE: [f32; 3] = [0.6, 0.4, 0.2];

fn spec(kind: &str) -> Option<NegSpec> {
    let spec = match kind {
        "small" => NegSpec {
            border: [24; 4],
            ..NegSpec::new(1_200, 1_800, BASE)
        },
        "frame120" => NegSpec {
            border: [140; 4],
            ..NegSpec::new(5_500, 6_800, BASE)
        },
        // The strip runs up the picture, so its long edges are left and
        // right.
        "strip120" => NegSpec {
            border: [140, 0, 140, 0],
            frames: 3,
            overlap: 160,
            ..NegSpec::new(5_500, 16_500, BASE)
        },
        "strip35" => NegSpec {
            holder: Holder::Open(24),
            border: [0, 300, 0, 300],
            sprockets: true,
            frames: 6,
            overlap: 120,
            ..NegSpec::new(29_000, 3_000, BASE)
        },
        _ => return None,
    };
    Some(spec)
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let ir = args.iter().any(|a| a == "--ir");
    args.retain(|a| a != "--ir");
    let [kind, out] = args.as_slice() else {
        eprintln!("usage: make_raw <frame120|strip120|strip35|small> <out.tif> [--ir]");
        return ExitCode::FAILURE;
    };
    let Some(mut spec) = spec(kind) else {
        eprintln!("unknown kind {kind:?}: frame120, strip120, strip35 or small");
        return ExitCode::FAILURE;
    };
    spec.ir = ir;
    println!(
        "{kind}{}: {} × {}, {} frame(s), {:.0} MB",
        if ir {
            " (with infrared page)"
        } else {
            " (RGB only)"
        },
        spec.width,
        spec.height,
        spec.frames,
        spec.file_len() as f64 / 1e6
    );
    // `create_new`: a file that is already there is never emptied.
    let file = match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(out)
    {
        Ok(file) => file,
        Err(e) => {
            eprintln!("{out}: {e} (an existing file is not overwritten)");
            return ExitCode::FAILURE;
        }
    };
    let mut writer = BufWriter::with_capacity(1 << 20, file);
    match negative_to_writer(&spec, &mut writer).and_then(|()| writer.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{out}: {e}");
            ExitCode::FAILURE
        }
    }
}
