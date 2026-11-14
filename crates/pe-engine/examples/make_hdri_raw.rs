//! Writes a synthetic SilverFast HDRi RAW scan (16-bit RGB, a thumbnail and
//! an infrared page), for benchmarking a size there is no real sample of.
//!
//! ```text
//! cargo run --release -p pe-engine --example make_hdri_raw -- <out.tif> [width height]
//! ```
//!
//! The default, 5400 × 6800, is a 120 frame: about 300 MB.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: make_hdri_raw <out.tif> [width height]";
    let (out, width, height) = match args.as_slice() {
        [out] => (out, 5400, 6800),
        [out, w, h] => match (w.parse(), h.parse()) {
            (Ok(w), Ok(h)) if w > 0 && h > 0 => (out, w, h),
            _ => {
                eprintln!("{usage}");
                return ExitCode::FAILURE;
            }
        },
        _ => {
            eprintln!("{usage}");
            return ExitCode::FAILURE;
        }
    };
    let bytes = pe_testkit::hdri_raw(width, height);
    if let Err(err) = std::fs::write(out, &bytes) {
        eprintln!("{out}: {err}");
        return ExitCode::FAILURE;
    }
    println!(
        "wrote {out}: {width}×{height}, {:.1} MB",
        bytes.len() as f64 / 1e6
    );
    ExitCode::SUCCESS
}
