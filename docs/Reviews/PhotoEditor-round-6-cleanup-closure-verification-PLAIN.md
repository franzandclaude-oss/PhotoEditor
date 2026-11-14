# PhotoEditor — latest Stage 1 closure check

**14 November 2026 · snapshot aee3470**

## Executive Summary

**Not ready for sign-off yet. Readiness remains 7/10.**

The previous export race is fixed, and all **517 existing tests pass** on this Mac. The earlier colour-profile and performance-readout fixes remain closed.

The remaining issue is now in cleanup after export.

## Blockers / Critical Risks

**Cleanup can still delete an original if a file is renamed at the wrong instant.**

I reproduced two cases: deleting the old-export backup, and removing a file after copying it in the fallback used for some USB-drive filesystems.

These tests deliberately force the timing between a file check and deletion. They use generated files in a separate test copy; your photographs were not used in the reproductions.

The new final-file installation is safer. The later deletion steps need the same care.

## Moderate Improvements

**Next useful step:** Billy should remove the unsafe cleanup behaviour. A conservative Stage 1 option is to keep previous exports as backups and refuse the unsupported-filesystem fallback for now. Keeping full support needs a cleanup method that cannot delete a different file arriving at the same name.

Then run the two supplied timing tests and the existing export checks on both computers.

The agreed Stage 2 diagnostic work can stay there.

## What Looks Good

The previous failing race test now passes. All existing checks, including the real-scan checks, are green. The fix has addressed the installation step; the sign-off hold is on cleanup ownership.
