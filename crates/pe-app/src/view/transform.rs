//! Where the image is on screen: zoom and pan, which part of the image is
//! visible, and the screen rectangle of each tile. Pure maths with no egui
//! types (plan, Task 13a; built with Task 13b, decision 12).
//!
//! Coordinates: "image" pixels are those of level 0 in output orientation
//! (after any turn); "screen" pixels are physical pixels of the viewport,
//! with its top-left corner at the origin.

use pe_engine::{GUTTER, TILE};

/// Zoom and pan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewTransform {
    /// Physical screen pixels per image pixel.
    pub zoom: f32,
    /// Where the image's top-left corner is, in screen pixels.
    pub offset: [f32; 2],
}

/// How much of the viewport a fitted photo fills: a 5% margin each side,
/// as a proportion so it holds at any window size (asked for by Ste,
/// 14 November).
pub const FIT_FILL: f32 = 0.9;

impl ViewTransform {
    /// The whole image, centred, filling [`FIT_FILL`] of the viewport in
    /// its limiting direction, so every edge of the frame shows with a
    /// margin round it.
    pub fn fit(image: [u32; 2], viewport: [f32; 2]) -> Self {
        let (iw, ih) = (image[0].max(1) as f32, image[1].max(1) as f32);
        let zoom = FIT_FILL * (viewport[0] / iw).min(viewport[1] / ih);
        Self::centred(zoom, image, viewport)
    }

    /// One image pixel per screen pixel, centred.
    pub fn actual_pixels(image: [u32; 2], viewport: [f32; 2]) -> Self {
        Self::centred(1.0, image, viewport)
    }

    fn centred(zoom: f32, image: [u32; 2], viewport: [f32; 2]) -> Self {
        ViewTransform {
            zoom,
            offset: [
                (viewport[0] - image[0] as f32 * zoom) / 2.0,
                (viewport[1] - image[1] as f32 * zoom) / 2.0,
            ],
        }
    }

    /// Multiplies the zoom by `factor`, keeping the image point under
    /// `cursor` where it is.
    pub fn zoom_about(&mut self, cursor: [f32; 2], factor: f32) {
        let zoom = self.zoom * factor;
        for (offset, cursor) in self.offset.iter_mut().zip(cursor) {
            let point = (cursor - *offset) / self.zoom;
            *offset = cursor - point * zoom;
        }
        self.zoom = zoom;
    }

    /// Moves the image by `delta` screen pixels.
    pub fn pan(&mut self, delta: [f32; 2]) {
        self.offset[0] += delta[0];
        self.offset[1] += delta[1];
    }

    /// The point of the image (level 0 pixels, output orientation, with
    /// whole numbers at pixel edges) under the screen position `screen`
    /// (physical pixels of the viewport): the inverse of the way an image
    /// point is put on screen. May be outside the image.
    pub fn image_at(&self, screen: [f32; 2]) -> [f32; 2] {
        [
            (screen[0] - self.offset[0]) / self.zoom,
            (screen[1] - self.offset[1]) / self.zoom,
        ]
    }

    /// The image pixels that are at least partly visible, as `[x0, y0, x1,
    /// y1)`, clamped to the image. Empty (`x0 == x1` or `y0 == y1`) when
    /// none are.
    pub fn visible_image_rect(&self, viewport: [f32; 2], image: [u32; 2]) -> [u32; 4] {
        let span = |i: usize| {
            let size = image[i] as f32;
            let from = ((0.0 - self.offset[i]) / self.zoom)
                .floor()
                .clamp(0.0, size);
            let to = ((viewport[i] - self.offset[i]) / self.zoom)
                .ceil()
                .clamp(0.0, size);
            (from as u32, (to as u32).max(from as u32))
        };
        let ((x0, x1), (y0, y1)) = (span(0), span(1));
        [x0, y0, x1, y1]
    }

    /// The screen position of an edge `at` level pixels from the level's
    /// first pixel, along axis `i`. `origin` is how far (in level 0 pixels)
    /// the level's first pixel starts from the picture's own corner: not 0
    /// when a trim falls between the level's pixels. The one expression
    /// every tile edge goes through.
    fn edge(&self, i: usize, level: u8, origin: i64, at: u32, snap: bool) -> f32 {
        let image_px = ((u64::from(at) << level) as i64 + origin) as f32;
        let edge = self.offset[i] + image_px * self.zoom;
        if snap { edge.round() } else { edge }
    }

    /// Screen rectangle `[left, top, right, bottom]` of the inner area of
    /// tile (`tx`, `ty`) of `level`, which is `tile_w` × `tile_h` level
    /// pixels. `origin` is the level's shift on each axis (see
    /// [`level_origin`](crate::view::viewer::level_origin)); `[0, 0]` for a
    /// level 0 or an untrimmed picture.
    ///
    /// Every edge is computed from its position in level pixels by one
    /// expression, `offset + (position × 2^level + origin) × zoom`, so an
    /// edge shared by two neighbouring tiles is bit-identical in both and
    /// the tiles neither gap nor overlap. `snap` rounds edges to whole
    /// physical pixels (used with nearest filtering at zoom ≥ 1); rounding
    /// equal values gives equal values, so shared edges stay shared.
    #[allow(clippy::too_many_arguments)]
    pub fn tile_screen_rect(
        &self,
        level: u8,
        origin: [i64; 2],
        tx: u32,
        ty: u32,
        tile_w: u32,
        tile_h: u32,
        snap: bool,
    ) -> [f32; 4] {
        let (x0, y0) = (tx * TILE, ty * TILE);
        [
            self.edge(0, level, origin[0], x0, snap),
            self.edge(1, level, origin[1], y0, snap),
            self.edge(0, level, origin[0], x0 + tile_w, snap),
            self.edge(1, level, origin[1], y0 + tile_h, snap),
        ]
    }

    /// Texture coordinates `[u0, v0, u1, v1]` of the inner area of a tile
    /// texture that carries a `GUTTER` border on every side (M2).
    pub fn tile_uv_rect(tile_w: u32, tile_h: u32) -> [f32; 4] {
        let (w, h) = ((tile_w + 2 * GUTTER) as f32, (tile_h + 2 * GUTTER) as f32);
        [
            GUTTER as f32 / w,
            GUTTER as f32 / h,
            (GUTTER + tile_w) as f32 / w,
            (GUTTER + tile_h) as f32 / h,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pe_engine::level_for;

    fn image_point(t: &ViewTransform, screen: [f32; 2]) -> [f32; 2] {
        [
            (screen[0] - t.offset[0]) / t.zoom,
            (screen[1] - t.offset[1]) / t.zoom,
        ]
    }

    #[test]
    fn image_at_inverts_the_transform() {
        for t in [
            ViewTransform::fit([4500, 3000], [1200.0, 900.0]),
            ViewTransform::actual_pixels([4500, 3000], [1200.0, 900.0]),
            ViewTransform {
                zoom: 7.5,
                offset: [-310.25, 44.5],
            },
        ] {
            // Forward: image point to screen, as the tile edges do.
            let to_screen =
                |p: [f32; 2]| [t.offset[0] + p[0] * t.zoom, t.offset[1] + p[1] * t.zoom];
            for p in [[0.0, 0.0], [10.5, 3.25], [4499.0, 2999.5], [-12.0, 3100.0]] {
                let back = t.image_at(to_screen(p));
                for i in 0..2 {
                    assert!(
                        (back[i] - p[i]).abs() < 1e-3 * p[i].abs().max(1.0),
                        "{p:?} came back as {back:?} (zoom {})",
                        t.zoom
                    );
                }
            }
            // The image's own corner is under the offset.
            assert_eq!(t.image_at(t.offset), [0.0, 0.0]);
        }
    }

    #[test]
    fn fit_centres_and_leaves_a_margin() {
        let t = ViewTransform::fit([4500, 3000], [1200.0, 900.0]);
        // 90% of the limiting width: 1080 × 720 on screen, centred, with
        // 60 at each side and 90 above and below.
        assert!((t.zoom - 0.24).abs() < 1e-4, "{}", t.zoom);
        assert!((t.offset[0] - 60.0).abs() < 1e-3, "{:?}", t.offset);
        assert!((t.offset[1] - 90.0).abs() < 1e-3, "{:?}", t.offset);

        let tall = ViewTransform::fit([1000, 4000], [1200.0, 900.0]);
        // 90% of the height: 810 high, 202.5 wide.
        assert!((tall.zoom - 0.2025).abs() < 1e-6, "{}", tall.zoom);
        assert!((tall.offset[0] - (1200.0 - 202.5) / 2.0).abs() < 1e-3);
        assert!((tall.offset[1] - 45.0).abs() < 1e-3);
    }

    #[test]
    fn actual_pixels_is_one_to_one_and_centred() {
        let t = ViewTransform::actual_pixels([4500, 3000], [1200.0, 900.0]);
        assert_eq!(t.zoom, 1.0);
        assert_eq!(t.offset, [(1200.0 - 4500.0) / 2.0, (900.0 - 3000.0) / 2.0]);
    }

    #[test]
    fn zoom_about_keeps_cursor_point() {
        let mut t = ViewTransform::fit([4500, 3000], [1200.0, 900.0]);
        for (cursor, factor) in [
            ([300.0, 200.0], 1.25),
            ([1100.0, 850.0], 3.0),
            ([10.5, 433.25], 0.5),
            ([600.0, 450.0], 7.0),
        ] {
            let before = image_point(&t, cursor);
            let zoom = t.zoom;
            t.zoom_about(cursor, factor);
            assert!((t.zoom - zoom * factor).abs() < 1e-6 * t.zoom);
            let after = image_point(&t, cursor);
            // Within half a screen pixel.
            for i in 0..2 {
                assert!(
                    ((after[i] - before[i]) * t.zoom).abs() < 0.5,
                    "{before:?} → {after:?}"
                );
            }
        }
    }

    #[test]
    fn pan_moves_the_image() {
        let mut t = ViewTransform::fit([4500, 3000], [1200.0, 900.0]);
        let before = t.offset;
        t.pan([30.0, -12.5]);
        assert_eq!(t.offset, [before[0] + 30.0, before[1] - 12.5]);
    }

    #[test]
    fn visible_rect_is_clamped() {
        let image = [4500, 3000];
        let viewport = [1200.0, 900.0];
        let fit = ViewTransform::fit(image, viewport);
        assert_eq!(fit.visible_image_rect(viewport, image), [0, 0, 4500, 3000]);

        // At 100%, centred: the middle 1200 × 900.
        let one = ViewTransform::actual_pixels(image, viewport);
        assert_eq!(
            one.visible_image_rect(viewport, image),
            [1650, 1050, 2850, 1950]
        );

        // A part pixel at an edge counts as visible.
        let part = ViewTransform {
            zoom: 2.0,
            offset: [-11.0, -11.0],
        };
        assert_eq!(part.visible_image_rect(viewport, image), [5, 5, 606, 456]);

        // Panned far off, each way: inside the image, and empty.
        for offset in [[-1e6, 0.0], [1e6, 0.0], [0.0, -1e6], [0.0, 1e6]] {
            let t = ViewTransform { zoom: 1.0, offset };
            let [x0, y0, x1, y1] = t.visible_image_rect(viewport, image);
            assert!(x0 <= x1 && y0 <= y1 && x1 <= 4500 && y1 <= 3000);
            assert!(x0 == x1 || y0 == y1, "{:?}", [x0, y0, x1, y1]);
        }
    }

    #[test]
    fn wide_strip_fit() {
        let t = ViewTransform::fit([23651, 3021], [1920.0, 900.0]);
        assert!((t.zoom - 0.0731).abs() < 1e-4, "{}", t.zoom);
        // 23651 → 11826 → 5913 → 2957 → 1479 → 740 → 370: seven levels.
        assert_eq!(level_for(t.zoom, 7), 3);
    }

    #[test]
    fn adjacent_tiles_share_an_edge() {
        for zoom in [0.37f32, 1.0, 2.5] {
            for snap in [false, true] {
                for level in [0u8, 2] {
                    let t = ViewTransform {
                        zoom,
                        offset: [13.37, -7.25],
                    };
                    let a = t.tile_screen_rect(level, [0, 0], 0, 0, TILE, TILE, snap);
                    let right = t.tile_screen_rect(level, [0, 0], 1, 0, TILE, TILE, snap);
                    let below = t.tile_screen_rect(level, [0, 0], 0, 1, TILE, TILE, snap);
                    assert_eq!(a[2].to_bits(), right[0].to_bits(), "{zoom} {snap} {level}");
                    assert_eq!(a[3].to_bits(), below[1].to_bits(), "{zoom} {snap} {level}");
                    // A partial tile at the edge ends where its pixels end.
                    let edge = t.tile_screen_rect(level, [0, 0], 1, 0, 76, TILE, snap);
                    let expected = 13.37 + ((TILE + 76) as f32 * 2f32.powi(level.into())) * zoom;
                    let expected = if snap { expected.round() } else { expected };
                    assert_eq!(edge[2], expected);
                    if snap {
                        assert!(a.iter().all(|e| e.fract() == 0.0), "{a:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn uv_rect_is_the_inner_area() {
        let [u0, v0, u1, v1] = ViewTransform::tile_uv_rect(512, 188);
        let (w, h) = ((512 + 2 * GUTTER) as f32, (188 + 2 * GUTTER) as f32);
        assert_eq!([u0, v0], [GUTTER as f32 / w, GUTTER as f32 / h]);
        assert_eq!(
            [u1, v1],
            [(GUTTER + 512) as f32 / w, (GUTTER + 188) as f32 / h]
        );
    }

    // ----------------------------------------------- tiles without seams (M2)

    /// A CPU model of the GPU's bilinear lookup with clamp-to-edge: texel
    /// centres are at `(i + 0.5) / w`.
    fn sample_bilinear(texels: &[f32], w: usize, h: usize, u: f32, v: f32) -> f32 {
        let x = u * w as f32 - 0.5;
        let y = v * h as f32 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let at = |i: f32, j: f32| {
            let i = (i.max(0.0) as usize).min(w - 1);
            let j = (j.max(0.0) as usize).min(h - 1);
            texels[j * w + i]
        };
        let top = at(x0, y0) * (1.0 - fx) + at(x0 + 1.0, y0) * fx;
        let bottom = at(x0, y0 + 1.0) * (1.0 - fx) + at(x0 + 1.0, y0 + 1.0) * fx;
        top * (1.0 - fy) + bottom * fy
    }

    /// One tile's texture: its own texels, with the one-texel border of
    /// the real neighbours (the edge texel repeated at the image's edge),
    /// or without any border.
    fn tile_texture(
        image: &[f32],
        (w, h): (usize, usize),
        (x0, y0, tw, th): (usize, usize, usize, usize),
        gutter: bool,
    ) -> (Vec<f32>, usize, usize) {
        let g = if gutter { GUTTER as usize } else { 0 };
        let (gw, gh) = (tw + 2 * g, th + 2 * g);
        let mut out = Vec::with_capacity(gw * gh);
        for j in 0..gh {
            for i in 0..gw {
                let x = (x0 + i).saturating_sub(g).min(w - 1);
                let y = (y0 + j).saturating_sub(g).min(h - 1);
                out.push(image[y * w + x]);
            }
        }
        (out, gw, gh)
    }

    /// The largest difference between drawing the level as one texture and
    /// drawing it as tiles, over every screen pixel centre inside the
    /// image; and the largest at the pixels next to a tile boundary.
    fn tiled_against_whole(scale: f32, gutter: bool) -> (f32, f32) {
        let (w, h) = (1100usize, 700usize);
        // Smooth, with a slope everywhere, standing for one pyramid level.
        let value = |x: usize, y: usize| {
            let (x, y) = (x as f32, y as f32);
            60.0 + 0.1 * x + 0.1 * y + 40.0 * (0.07 * x).sin() * (0.05 * y).cos()
        };
        let image: Vec<f32> = (0..h)
            .flat_map(|y| (0..w).map(move |x| value(x, y)))
            .collect();
        let t = ViewTransform {
            zoom: scale,
            offset: [13.37, 7.25],
        };
        let tile = TILE as usize;
        let (cols, rows) = (w.div_ceil(tile), h.div_ceil(tile));
        let mut tiles = Vec::new();
        for ty in 0..rows {
            for tx in 0..cols {
                let (x0, y0) = (tx * tile, ty * tile);
                let (tw, th) = (tile.min(w - x0), tile.min(h - y0));
                let rect = t.tile_screen_rect(
                    0,
                    [0, 0],
                    tx as u32,
                    ty as u32,
                    tw as u32,
                    th as u32,
                    false,
                );
                let uv = if gutter {
                    ViewTransform::tile_uv_rect(tw as u32, th as u32)
                } else {
                    [0.0, 0.0, 1.0, 1.0]
                };
                let texture = tile_texture(&image, (w, h), (x0, y0, tw, th), gutter);
                tiles.push((rect, uv, texture));
            }
        }
        let boundary_x: Vec<f32> = (1..cols).map(|tx| tiles[tx].0[0]).collect();
        let boundary_y: Vec<f32> = (1..rows).map(|ty| tiles[ty * cols].0[1]).collect();

        let (right, bottom) = (13.37 + w as f32 * scale, 7.25 + h as f32 * scale);
        let (mut worst, mut worst_at_boundary) = (0.0f32, 0.0f32);
        for py in 0..(bottom.ceil() as usize) {
            for px in 0..(right.ceil() as usize) {
                let (sx, sy) = (px as f32 + 0.5, py as f32 + 0.5);
                if sx < t.offset[0] || sy < t.offset[1] || sx >= right || sy >= bottom {
                    continue;
                }
                // (a) The whole level as one texture.
                let u = (sx - t.offset[0]) / scale / w as f32;
                let v = (sy - t.offset[1]) / scale / h as f32;
                let whole = sample_bilinear(&image, w, h, u, v);
                // (b) The tile whose quad covers this pixel centre, with its
                // texture coordinates interpolated across the quad.
                let (rect, uv, (texels, gw, gh)) = tiles
                    .iter()
                    .find(|(r, _, _)| sx >= r[0] && sx < r[2] && sy >= r[1] && sy < r[3])
                    .expect("every pixel centre inside the image is in exactly one tile");
                let fx = (sx - rect[0]) / (rect[2] - rect[0]);
                let fy = (sy - rect[1]) / (rect[3] - rect[1]);
                let tu = uv[0] + fx * (uv[2] - uv[0]);
                let tv = uv[1] + fy * (uv[3] - uv[1]);
                let tiled = sample_bilinear(texels, *gw, *gh, tu, tv);
                let diff = (whole - tiled).abs();
                worst = worst.max(diff);
                let near = |edges: &[f32], s: f32| edges.iter().any(|e| (s - e).abs() < 1.0);
                if near(&boundary_x, sx) || near(&boundary_y, sy) {
                    worst_at_boundary = worst_at_boundary.max(diff);
                }
            }
        }
        (worst, worst_at_boundary)
    }

    #[test]
    fn tiled_sampling_equals_continuous_sampling() {
        // Values are in 8-bit steps: 1e-3 of one step.
        for scale in [0.51f32, 0.61, 0.83] {
            let (worst, at_boundary) = tiled_against_whole(scale, true);
            assert!(worst <= 1e-3, "scale {scale}: worst {worst}");
            assert!(
                at_boundary <= 1e-3,
                "scale {scale}: at a boundary {at_boundary}"
            );
            // Without the border the same comparison finds the seam.
            let (_, seam) = tiled_against_whole(scale, false);
            assert!(
                seam > 0.05,
                "scale {scale}: the check cannot see a seam ({seam})"
            );
        }
    }
}
