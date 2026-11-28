//! The edits that hold the negative conversion and the trim keep them valid.

#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use pe_app::session::Action;
use pe_engine::{Conversion, EditDoc, Trim};

#[test]
fn an_edit_makes_the_conversion_and_trim_valid() {
    let mut w = World::new();
    let scan = w.scan("neg.tif", 700, 500);
    w.open(&scan);
    // A base of 0 and a trim far past the scan: what a bug elsewhere, or a
    // hand-typed number, could hand in.
    w.act(Action::Edit(Box::new(|doc: &mut EditDoc| {
        doc.conversion = Some(Conversion {
            base: [0.0, f32::NAN, 5.0],
            highlights: [1.0e9; 3],
            exposure: 1.0e30,
            ..Conversion::default()
        });
        doc.geometry.trim = Some(Trim {
            x0: 600,
            y0: 0,
            x1: 100_000,
            y1: 90_000,
        });
    })));
    let doc = w.state().doc().clone();
    let conversion = doc.conversion.clone().unwrap();
    conversion.validate().unwrap();
    let trim = doc.geometry.trim.unwrap();
    trim.validate(700, 500).unwrap();
    assert_eq!((trim.x1, trim.y1), (700, 500));

    // A document every save accepts: it reaches the disk and reads back.
    w.save();
    let stored = stored(&scan);
    assert_eq!(stored.current_doc().conversion, Some(conversion));
    assert_eq!(stored.current_doc().geometry.trim, Some(trim));
    stored.validate().unwrap();
}

#[test]
fn a_trim_cannot_be_set_on_a_scan_too_small_for_one() {
    let mut w = World::new();
    let scan = w.scan("small.tif", 60, 500);
    w.open(&scan);
    w.act(Action::Edit(Box::new(|doc: &mut EditDoc| {
        doc.geometry.trim = Some(Trim {
            x0: 0,
            y0: 0,
            x1: 60,
            y1: 500,
        });
    })));
    assert_eq!(w.state().doc().geometry.trim, None);
}
