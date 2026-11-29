//! The one way pixels go from cached tiles to finished values (stage 3,
//! Task 5): the negative conversion when there is one, then stage 2's tone
//! stage when there is one. The screen's tiles, exports, the stored preview,
//! the histogram and the eyedroppers' samples all go through a [`Develop`],
//! so they cannot drift apart.
//!
//! What the cache holds depends on the scan: working-space values for most
//! scans, the scanner's own values for a raw negative (see
//! [`crate::SCANNER_LINEAR`]). A `Develop` takes either, as `cached`, and
//! gives working-space values.

use crate::convert::adobe_to_working;
use crate::doc::EditDoc;
use crate::tone::encode::encode_f64;
use crate::{ConversionPlan, ConversionTrace, ToneStage, ToneTrace};
use std::sync::Arc;

/// Pixels converted together before the tone stage takes them: a multiple
/// of the tone stage's own block, so chunking never changes a value (the
/// stage works on each pixel alone).
const CHUNK_PIXELS: usize = 256;

/// Conversion, then tone, ready to apply. Built from a document by
/// [`Renderer::develop`](crate::Renderer::develop) (which keeps the
/// parts) or by [`Develop::build`] (which keeps nothing).
///
/// A scan that is not a raw negative has neither a conversion nor a
/// matrix: its `Develop` is its tone stage and nothing else, so its output
/// is what stage 2 made, bit for bit.
#[derive(Clone, Debug)]
pub struct Develop {
    conversion: Option<Arc<ConversionPlan>>,
    /// A raw negative with the conversion off or not yet set: the scanner
    /// values through the Adobe RGB to working matrix, in f64, rounded
    /// once. No tables.
    matrix_only: Option<[[f64; 3]; 3]>,
    tone: Option<Arc<ToneStage>>,
    in_channels: u8,
    /// Built for a raw negative: it takes the cache's scanner values, not
    /// working-space ones.
    reads_scanner: bool,
}

impl Develop {
    /// Needs no `Renderer`: [`render_preview`](crate::render_preview), a
    /// free function, is given one. `in_channels` is the scan's: 1 or 3.
    pub fn new(
        conversion: Option<Arc<ConversionPlan>>,
        matrix_only: Option<[[f64; 3]; 3]>,
        tone: Option<Arc<ToneStage>>,
        in_channels: u8,
    ) -> Self {
        // A conversion goes to the working space by its own matrix.
        let matrix_only = if conversion.is_some() {
            None
        } else {
            matrix_only
        };
        Develop {
            conversion,
            matrix_only,
            tone,
            in_channels,
            reads_scanner: false,
        }
    }

    /// Marks this develop as made for a raw negative, whose cached values
    /// are the scanner's own.
    #[must_use]
    pub fn with_scanner_input(mut self, reads_scanner: bool) -> Self {
        self.reads_scanner = reads_scanner;
        self
    }

    /// Whether this develop was made for a raw negative (its input is the
    /// scanner's own values, not working-space ones). `render_preview`
    /// checks it against its document.
    pub fn reads_scanner(&self) -> bool {
        self.reads_scanner
    }

    /// The develop for `doc` on a scan of `channels` channels, with every
    /// part built here and kept nowhere: for the stored preview. A
    /// `Renderer` keeps and shares its parts; use
    /// [`Renderer::develop`](crate::Renderer::develop) for anything that
    /// draws more than once.
    pub fn build(doc: &EditDoc, channels: u8) -> Self {
        let conversion = doc
            .conversion
            .as_ref()
            .filter(|_| doc.is_raw_negative())
            .and_then(|conv| ConversionPlan::new(conv, channels));
        let tone = ToneStage::new(&doc.tone, channels);
        Develop::new(
            conversion.clone(),
            Self::matrix_for(doc, channels, conversion.is_some()),
            tone,
            channels,
        )
        .with_scanner_input(doc.is_raw_negative())
    }

    /// The matrix a raw negative takes when no conversion plan does (the
    /// conversion is off, or not set); `None` for everything else, and for
    /// grey, where one linear value needs none.
    pub(crate) fn matrix_for(doc: &EditDoc, channels: u8, has_plan: bool) -> Option<[[f64; 3]; 3]> {
        (doc.is_raw_negative() && !has_plan && channels == 3)
            .then(adobe_to_working)
            .flatten()
    }

    /// Channels per pixel going in (the scan's).
    pub fn in_channels(&self) -> u8 {
        self.in_channels
    }

    /// Channels per pixel coming out: the tone's, or the scan's.
    pub fn out_channels(&self) -> u8 {
        self.tone
            .as_ref()
            .map_or(self.in_channels, |tone| tone.out_channels())
    }

    /// Whether [`Develop::apply`] gives its input back unchanged: no
    /// conversion, no matrix and no tone.
    pub fn is_identity(&self) -> bool {
        self.conversion.is_none() && self.matrix_only.is_none() && self.tone.is_none()
    }

    /// Whether the cached values go through a conversion or the matrix.
    pub fn is_converting(&self) -> bool {
        self.conversion.is_some() || self.matrix_only.is_some()
    }

    /// Whether a tone stage follows.
    pub fn has_tone(&self) -> bool {
        self.tone.is_some()
    }

    /// Whether the cached values go through a negative conversion.
    pub fn has_conversion(&self) -> bool {
        self.conversion.is_some()
    }

    /// The conversion plan, when there is one.
    pub fn plan(&self) -> Option<&Arc<ConversionPlan>> {
        self.conversion.as_ref()
    }

    /// The tone stage, when there is one.
    pub fn tone(&self) -> Option<&Arc<ToneStage>> {
        self.tone.as_ref()
    }

    /// The conversion (or the matrix) alone: cached values to working
    /// values, rounded once. Without either, a copy. `cached` and `working`
    /// hold the same number of whole pixels (checked in debug builds).
    pub fn convert(&self, cached: &[f32], working: &mut [f32]) {
        if let Some(plan) = &self.conversion {
            plan.apply(cached, working);
        } else if let Some(m) = &self.matrix_only {
            debug_assert_eq!(cached.len(), working.len(), "lengths differ");
            let (pixels, _) = cached.as_chunks::<3>();
            let (outs, _) = working.as_chunks_mut::<3>();
            for (px, out) in pixels.iter().zip(outs) {
                let v = [f64::from(px[0]), f64::from(px[1]), f64::from(px[2])];
                for (o, row) in out.iter_mut().zip(m) {
                    *o = (row[0] * v[0] + row[1] * v[1] + row[2] * v[2]) as f32;
                }
            }
        } else {
            debug_assert_eq!(cached.len(), working.len(), "lengths differ");
            let n = cached.len().min(working.len());
            working[..n].copy_from_slice(&cached[..n]);
        }
    }

    /// Cached values to finished linear values: [`Develop::convert`], then
    /// the tone. `out` has the pixels of `cached`, of
    /// [`Develop::out_channels`] values each.
    pub fn apply(&self, cached: &[f32], out: &mut [f32]) {
        let Some(tone) = &self.tone else {
            return self.convert(cached, out);
        };
        if !self.is_converting() {
            return tone.apply(cached, out);
        }
        let n = usize::from(self.in_channels.max(1));
        let outc = usize::from(tone.out_channels());
        let mut scratch = [0.0f32; 3 * CHUNK_PIXELS];
        for (src, dst) in cached
            .chunks(CHUNK_PIXELS * n)
            .zip(out.chunks_mut(CHUNK_PIXELS * outc))
        {
            let working = &mut scratch[..src.len()];
            self.convert(src, working);
            tone.apply(working, dst);
        }
    }

    /// The tone alone, on values already converted (by
    /// [`Develop::convert`]): `develop.apply(c, o)` is `convert` then this,
    /// bit for bit. For the histogram, which needs the converted values
    /// as well.
    pub fn apply_converted(&self, working: &[f32], out: &mut [f32]) {
        match &self.tone {
            Some(tone) => tone.apply(working, out),
            None => {
                debug_assert_eq!(working.len(), out.len(), "lengths differ");
                let n = working.len().min(out.len());
                out[..n].copy_from_slice(&working[..n]);
            }
        }
    }

    /// [`Develop::apply`], and also the picture going into Curves (see
    /// [`ToneStage::apply_with_curves_input`]), in the scan's own channels.
    /// Without a tone, both are the converted values.
    pub fn apply_with_curves_input(
        &self,
        cached: &[f32],
        out: &mut [f32],
        curves_input: &mut [f32],
    ) {
        let Some(tone) = &self.tone else {
            self.convert(cached, out);
            let n = out.len().min(curves_input.len());
            curves_input[..n].copy_from_slice(&out[..n]);
            return;
        };
        if !self.is_converting() {
            return tone.apply_with_curves_input(cached, out, curves_input);
        }
        let n = usize::from(self.in_channels.max(1));
        let outc = usize::from(tone.out_channels());
        let mut scratch = [0.0f32; 3 * CHUNK_PIXELS];
        for ((src, dst), mid) in cached
            .chunks(CHUNK_PIXELS * n)
            .zip(out.chunks_mut(CHUNK_PIXELS * outc))
            .zip(curves_input.chunks_mut(CHUNK_PIXELS * n))
        {
            let working = &mut scratch[..src.len()];
            self.convert(src, working);
            tone.apply_with_curves_input(working, dst, mid);
        }
    }

    /// [`Develop::apply_converted`] with the picture going into Curves:
    /// the tone alone, on values already converted.
    pub fn apply_converted_with_curves_input(
        &self,
        working: &[f32],
        out: &mut [f32],
        curves_input: &mut [f32],
    ) {
        match &self.tone {
            Some(tone) => tone.apply_with_curves_input(working, out, curves_input),
            None => {
                let n = working.len().min(out.len());
                out[..n].copy_from_slice(&working[..n]);
                let n = working.len().min(curves_input.len());
                curves_input[..n].copy_from_slice(&working[..n]);
            }
        }
    }

    /// The tone eyedroppers' product: one pixel's perceptual values at
    /// Levels' input, at Curves' input and at the end, from the **mean of
    /// converted pixels** (`working_mean`, one pixel). Without a tone
    /// stage, what is seen is the pixel encoded.
    pub fn trace(&self, working_mean: &[f32]) -> ToneTrace {
        if let Some(tone) = &self.tone {
            return tone.trace(working_mean);
        }
        let grey = working_mean.len() == 1;
        let mut value = [0.0f32; 3];
        let mut exact = [0.0f64; 3];
        for (c, slot) in value.iter_mut().enumerate() {
            let v = working_mean
                .get(if grey { 0 } else { c })
                .copied()
                .unwrap_or(0.0);
            exact[c] = encode_f64(f64::from(v));
            *slot = exact[c] as f32;
        }
        ToneTrace {
            levels_in: value,
            levels_in_exact: exact,
            curves_in: value,
            curves_in_exact: exact,
            out: value,
        }
    }

    /// The conversion's working of `scanner_mean` (the mean of scanner
    /// values, one pixel), for the base, black and white eyedroppers.
    /// `None` when there is no conversion.
    pub fn trace_scanner(&self, scanner_mean: &[f32]) -> Option<ConversionTrace> {
        self.conversion
            .as_ref()
            .map(|plan| plan.trace(scanner_mean))
    }
}

// A develop is shared between threads.
const _: fn() = || {
    fn shared<T: Send + Sync>() {}
    shared::<Develop>();
};
