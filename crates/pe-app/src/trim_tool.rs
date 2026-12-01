//! The trim on the image, by hand (stage 3, Task 12): the maths of the
//! handles. What is drawn and pressed is the viewer's; what is held while
//! the tool is in use is the window's.
//!
//! The handles work in what is seen: a turned photo is trimmed as it
//! looks, and the trim is stored unturned, in level 0 pixels of the scan.

use pe_engine::{Geometry, MIN_TRIM_SIDE, Trim};

/// An edge or a corner of the trim, as the photo is seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Handle {
    /// Which edges it moves: `(x edge, y edge)`, each `-1` for the near
    /// one (left, top), `1` for the far one, `0` for none.
    fn edges(self) -> (i8, i8) {
        match self {
            Handle::Left => (-1, 0),
            Handle::Right => (1, 0),
            Handle::Top => (0, -1),
            Handle::Bottom => (0, 1),
            Handle::TopLeft => (-1, -1),
            Handle::TopRight => (1, -1),
            Handle::BottomLeft => (-1, 1),
            Handle::BottomRight => (1, 1),
        }
    }
}

/// A trim as seen: `[x0, y0, x1, y1]` in whole pixels of the turned whole
/// scan, `x1` and `y1` one past the last pixel.
pub type Seen = [i64; 4];

/// Whether the tool is offered on a scan of this size: no side under the
/// smallest trim.
pub fn offered(scan: (u32, u32)) -> bool {
    scan.0 >= MIN_TRIM_SIDE && scan.1 >= MIN_TRIM_SIDE
}

/// The trim the tool starts with: the saved one, or the scan's edges.
pub fn starting(saved: Option<Trim>, scan: (u32, u32)) -> Trim {
    Trim::make_valid(saved, scan.0, scan.1).unwrap_or(Trim {
        x0: 0,
        y0: 0,
        x1: scan.0,
        y1: scan.1,
    })
}

/// What a held trim is saved as: none when it is the whole scan.
pub fn to_save(held: Trim, scan: (u32, u32)) -> Option<Trim> {
    let whole = held.x0 == 0 && held.y0 == 0 && held.x1 == scan.0 && held.y1 == scan.1;
    match whole {
        true => None,
        false => Trim::make_valid(Some(held), scan.0, scan.1),
    }
}

/// The trim as seen under `geometry`'s turns (its own trim is not looked
/// at).
pub fn seen(geometry: &Geometry, trim: Trim, scan: (u32, u32)) -> Seen {
    let a = geometry.output_of(trim.x0, trim.y0, scan.0, scan.1);
    let b = geometry.output_of(
        trim.x1.saturating_sub(1),
        trim.y1.saturating_sub(1),
        scan.0,
        scan.1,
    );
    [
        a.0.min(b.0) as i64,
        a.1.min(b.1) as i64,
        a.0.max(b.0) as i64 + 1,
        a.1.max(b.1) as i64 + 1,
    ]
}

/// The unturned trim of a trim as seen: the inverse of [`seen`].
pub fn unturned(geometry: &Geometry, seen: Seen, scan: (u32, u32)) -> Trim {
    let (w, h) = geometry.output_size(scan.0, scan.1);
    let at = |x: i64, y: i64| {
        geometry.source_of(
            x.clamp(0, w as i64 - 1) as u32,
            y.clamp(0, h as i64 - 1) as u32,
            scan.0,
            scan.1,
        )
    };
    let a = at(seen[0], seen[1]);
    let b = at(seen[2] - 1, seen[3] - 1);
    Trim {
        x0: a.0.min(b.0),
        y0: a.1.min(b.1),
        x1: a.0.max(b.0) + 1,
        y1: a.1.max(b.1) + 1,
    }
}

/// `handle` taken to `to`, a place in whole pixels of the seen scan of
/// `size`: each edge it moves goes there, and stays inside the scan and at
/// least [`MIN_TRIM_SIDE`] from the edge opposite.
pub fn moved(seen: Seen, handle: Handle, to: [i64; 2], size: (u32, u32)) -> Seen {
    let min = MIN_TRIM_SIDE as i64;
    let [mut x0, mut y0, mut x1, mut y1] = seen;
    let (ex, ey) = handle.edges();
    match ex {
        -1 => x0 = to[0].clamp(0, (x1 - min).max(0)),
        1 => x1 = to[0].clamp((x0 + min).min(size.0 as i64), size.0 as i64),
        _ => {}
    }
    match ey {
        -1 => y0 = to[1].clamp(0, (y1 - min).max(0)),
        1 => y1 = to[1].clamp((y0 + min).min(size.1 as i64), size.1 as i64),
        _ => {}
    }
    [x0, y0, x1, y1]
}

/// Where each moving edge of `handle` is now, in seen pixels, for working
/// out how far inside the handle a press was: `(x, y)`, the unmoved axis
/// giving 0.
pub fn edge_at(seen: Seen, handle: Handle) -> [i64; 2] {
    let (ex, ey) = handle.edges();
    [
        match ex {
            -1 => seen[0],
            1 => seen[2],
            _ => 0,
        },
        match ey {
            -1 => seen[1],
            1 => seen[3],
            _ => 0,
        },
    ]
}

/// The handle under a press at `at`, on screen, of the trim drawn as
/// `screen` (`[x0, y0, x1, y1]`), within `reach` of an edge: a corner
/// first, then an edge; none when the press is further than that from every
/// edge. An edge is taken along its length, and a little beyond.
pub fn hit(screen: [f32; 4], at: [f32; 2], reach: f32) -> Option<Handle> {
    let [x0, y0, x1, y1] = screen;
    let near = |v: f32, edge: f32| (v - edge).abs() <= reach;
    // Where the trim is narrower than two reaches both edges are near: the
    // nearer one is taken.
    let pick = |v: f32, lo: f32, hi: f32| match (near(v, lo), near(v, hi)) {
        (true, true) => (
            (v - lo).abs() <= (v - hi).abs(),
            (v - lo).abs() > (v - hi).abs(),
        ),
        both => both,
    };
    let ((l, r), (t, b)) = (pick(at[0], x0, x1), pick(at[1], y0, y1));
    let within_x = at[0] >= x0 - reach && at[0] <= x1 + reach;
    let within_y = at[1] >= y0 - reach && at[1] <= y1 + reach;
    match (l, r, t, b) {
        (true, _, true, _) => Some(Handle::TopLeft),
        (_, true, true, _) => Some(Handle::TopRight),
        (true, _, _, true) => Some(Handle::BottomLeft),
        (_, true, _, true) => Some(Handle::BottomRight),
        (true, ..) if within_y => Some(Handle::Left),
        (_, true, ..) if within_y => Some(Handle::Right),
        (_, _, true, _) if within_x => Some(Handle::Top),
        (.., true) if within_x => Some(Handle::Bottom),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCAN: (u32, u32) = (160, 128);

    fn turned(turns: u8) -> Geometry {
        let mut g = Geometry::default();
        for _ in 0..turns {
            g = g.rotate_cw();
        }
        g
    }

    #[test]
    fn it_is_offered_from_the_smallest_side_up() {
        assert!(offered((64, 64)));
        assert!(!offered((63, 500)));
        assert!(!offered((500, 40)));
    }

    #[test]
    fn it_starts_at_the_scans_edges_and_saves_none_for_them() {
        let whole = starting(None, SCAN);
        assert_eq!(
            whole,
            Trim {
                x0: 0,
                y0: 0,
                x1: 160,
                y1: 128
            }
        );
        assert_eq!(to_save(whole, SCAN), None);
        let saved = Trim {
            x0: 10,
            y0: 20,
            x1: 100,
            y1: 110,
        };
        assert_eq!(starting(Some(saved), SCAN), saved);
        assert_eq!(to_save(saved, SCAN), Some(saved));
    }

    #[test]
    fn what_is_seen_turns_back_at_every_turn() {
        let trim = Trim {
            x0: 10,
            y0: 20,
            x1: 100,
            y1: 110,
        };
        for turns in 0..4 {
            let g = turned(turns);
            let s = seen(&g, trim, SCAN);
            assert_eq!(unturned(&g, s, SCAN), trim, "turn {turns}");
        }
        // A quarter turn: the seen width is the trim's height.
        let s = seen(&turned(1), trim, SCAN);
        assert_eq!((s[2] - s[0], s[3] - s[1]), (90, 90));
        let s = seen(&turned(1), Trim { x1: 70, ..trim }, SCAN);
        assert_eq!((s[2] - s[0], s[3] - s[1]), (90, 60));
    }

    #[test]
    fn moving_a_handle_stays_inside_and_at_least_64() {
        let start = [20, 10, 120, 100];
        // Far outside, each way.
        assert_eq!(
            moved(start, Handle::Left, [-500, 0], SCAN),
            [0, 10, 120, 100]
        );
        assert_eq!(
            moved(start, Handle::Right, [900, 0], SCAN),
            [20, 10, 160, 100]
        );
        assert_eq!(moved(start, Handle::Top, [0, -50], SCAN), [20, 0, 120, 100]);
        assert_eq!(
            moved(start, Handle::Bottom, [0, 900], SCAN),
            [20, 10, 120, 128]
        );
        // Squeezed past the far edge: stops 64 short of it.
        assert_eq!(
            moved(start, Handle::Left, [500, 0], SCAN),
            [56, 10, 120, 100]
        );
        assert_eq!(
            moved(start, Handle::Right, [-500, 0], SCAN),
            [20, 10, 84, 100]
        );
        assert_eq!(
            moved(start, Handle::Top, [0, 500], SCAN),
            [20, 36, 120, 100]
        );
        assert_eq!(
            moved(start, Handle::Bottom, [0, -500], SCAN),
            [20, 10, 120, 74]
        );
        // A corner moves both.
        assert_eq!(
            moved(start, Handle::TopLeft, [-9, 500], SCAN),
            [0, 36, 120, 100]
        );
        assert_eq!(
            moved(start, Handle::BottomRight, [999, 999], SCAN),
            [20, 10, 160, 128]
        );
        // A scan only just big enough: the trim can only be the scan.
        let tiny = (64, 64);
        assert_eq!(
            moved([0, 0, 64, 64], Handle::Right, [10, 0], tiny),
            [0, 0, 64, 64]
        );
        assert_eq!(
            moved([0, 0, 64, 64], Handle::Left, [50, 0], tiny),
            [0, 0, 64, 64]
        );
    }

    #[test]
    fn a_trim_touching_an_edge_or_the_whole_scan_turns_back_at_every_turn() {
        for (x0, y0, x1, y1) in [
            (0, 20, 100, 110),
            (10, 0, 100, 110),
            (10, 20, 160, 110),
            (10, 20, 100, 128),
            (0, 0, 160, 128),
            (0, 0, 64, 64),
            (96, 64, 160, 128),
        ] {
            let trim = Trim { x0, y0, x1, y1 };
            for turns in 0..4 {
                let g = turned(turns);
                let s = seen(&g, trim, SCAN);
                let (w, h) = g.output_size(SCAN.0, SCAN.1);
                assert!(s[0] >= 0 && s[1] >= 0 && s[2] <= w as i64 && s[3] <= h as i64);
                assert_eq!(unturned(&g, s, SCAN), trim, "{trim:?} at turn {turns}");
            }
        }
    }

    #[test]
    fn a_narrow_trim_gives_the_nearer_handle() {
        // 10 points wide: both side edges are within reach of the middle.
        let screen = [100.0, 100.0, 110.0, 250.0];
        assert_eq!(hit(screen, [102.0, 170.0], 8.0), Some(Handle::Left));
        assert_eq!(hit(screen, [108.0, 170.0], 8.0), Some(Handle::Right));
        assert_eq!(hit(screen, [101.0, 101.0], 8.0), Some(Handle::TopLeft));
        assert_eq!(hit(screen, [109.0, 101.0], 8.0), Some(Handle::TopRight));
        let flat = [100.0, 100.0, 300.0, 110.0];
        assert_eq!(hit(flat, [200.0, 102.0], 8.0), Some(Handle::Top));
        assert_eq!(hit(flat, [200.0, 108.0], 8.0), Some(Handle::Bottom));
    }

    #[test]
    fn a_press_finds_a_corner_before_an_edge_and_nothing_far_away() {
        let screen = [100.0, 100.0, 300.0, 250.0];
        assert_eq!(hit(screen, [102.0, 98.0], 8.0), Some(Handle::TopLeft));
        assert_eq!(hit(screen, [298.0, 252.0], 8.0), Some(Handle::BottomRight));
        assert_eq!(hit(screen, [100.0, 170.0], 8.0), Some(Handle::Left));
        assert_eq!(hit(screen, [304.0, 170.0], 8.0), Some(Handle::Right));
        assert_eq!(hit(screen, [200.0, 103.0], 8.0), Some(Handle::Top));
        assert_eq!(hit(screen, [200.0, 247.0], 8.0), Some(Handle::Bottom));
        assert_eq!(hit(screen, [200.0, 170.0], 8.0), None, "the middle");
        assert_eq!(hit(screen, [20.0, 170.0], 8.0), None, "far outside");
        assert_eq!(
            hit(screen, [100.0, 400.0], 8.0),
            None,
            "past the edge's end"
        );
    }
}
