"""Writes golden_lzw_pred2_u16.tif next to this script.

The Rust fixtures in pe-testkit compress with the same LZW library the reader
uses, so they cannot catch a mistake both sides share. This file is written by
different software (tifffile + imagecodecs) and committed, so the reader is
also checked against an independent encoder.

The image is 16x8, RGB, 16-bit, little-endian, one strip, LZW with the
horizontal predictor. Pixels follow pe_testkit::pattern:

    value(x, y, c) = ((x * 7 + y * 13 + c * 101) % 251) * 257

Run (only needed if the file must be regenerated):

    python3 -m venv /tmp/golden-venv
    /tmp/golden-venv/bin/pip install numpy tifffile imagecodecs
    /tmp/golden-venv/bin/python crates/pe-io/tests/data/make_golden.py
"""

from pathlib import Path

import numpy as np
import tifffile

WIDTH, HEIGHT, CHANNELS = 16, 8, 3

y, x, c = np.indices((HEIGHT, WIDTH, CHANNELS))
pixels = (((x * 7 + y * 13 + c * 101) % 251) * 257).astype("<u2")

out = Path(__file__).with_name("golden_lzw_pred2_u16.tif")
tifffile.imwrite(
    out,
    pixels,
    byteorder="<",
    photometric="rgb",
    planarconfig="contig",
    compression="lzw",
    predictor=True,
    rowsperstrip=HEIGHT,
    metadata=None,
    software="tifffile",
)
print(f"wrote {out} ({out.stat().st_size} bytes)")
