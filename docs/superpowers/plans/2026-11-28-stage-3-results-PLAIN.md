# Stage 3 results in plain English

The full numbers are in `2026-11-28-stage-3-results.md`. Job 1's results are explained in the handover's plain version.

## Job 9: how fast a raw negative keeps up (the Mac, 30 November)

**What was measured.** Billy timed five raw negatives: your 35 mm scan, your 120 scan, and three made-up ones (a 120 frame, a three-frame 120 strip, and a six-frame 35 mm strip with sprocket holes). For each one, a test program opened it the way the app does, let Auto turn it into a positive, and then dragged three settings for five seconds each: brightness (exposure, from −3 to +3), contrast, and the red channel's black point. It does that with no other edits; with Levels, Curves and colour edits set as well; with the before/after split view open; and as if on the Mac's faster 120 Hz screen. The Mac was on battery for all of it.

**What it found.**

- **Opening:** a raw negative shows as a sharp positive in 0.1 to 0.4 seconds on the Mac. The target, on the laptop, is under 6 seconds. (These opens had the file already in the computer's memory; the laptop step also times a first open after a restart.)
- **Memory:** under 0.8 GB even for the long strips. The limit is 2.5 GB.
- **Dragging, no other edits:** every drag keeps up with the screen's limit. On a normal 60 Hz screen that limit is 30 updates a second for a single frame (the window sends at most 8 picture tiles per refresh, and a frame at full-window size is 12 to 16 tiles, so each update needs two refreshes). The strips are fewer tiles at that size, so they reach about 58. On the Mac's 120 Hz screen the frames reach 43 to 60.
- **Dragging with tone edits set:** the drawing then takes longer (the tone edits are the slow part, as measured in job 1). So the app shows the drag at the next sharpness down while you move, then sharp when you stop, as in stage 2. It keeps 29 to 38 updates a second; your 35 mm scan is just under 30 (28.6 to 29).
- **Split view** makes no difference: the "before" side stays still while you drag.
- **Getting the conversion ready for each new setting** takes about a thousandth of a second.

**What changed in the app:** nothing. The time is in the drawing limit and in stage 2's tone edits, not in the conversion. The question about what "30 a second" should mean is in the handover's plain version.

**Still to do for job 9:** the same numbers on the laptop (PC step 35), then your milestone check on both computers.

## Job 9 on the laptop (PC step 35, 30 November)

**What was measured.** The same drags as on the Mac, on the laptop plugged in, with your 35 mm scan and the three made-up ones. Your 120 scan isn't on the laptop, so it was left out. The laptop's screen is 60 Hz, so there were no 120 Hz runs.

**One check failed.** Out of 1,264 tests, one has a 30-second time limit that the laptop can't meet. The laptop is busy the whole time, not frozen, and a faster build passes in about 21 seconds. Billy on the Mac will look at it.

**What it found.**

- **Every drag beats the target of 15 updates a second.** The slowest is your 35 mm scan with tone edits set, at about 19 a second (the Mac managed 29).
- **With no other edits,** the laptop draws a little too slowly to stay sharp while you drag. So the app shows the next sharpness down while you move, which lets it update more often (about 57 to 59 a second, against the Mac's 30).
- **The long strips with tone edits set** stay sharp but update 30 times a second, against the Mac's 59.
- **Opening** (file already in memory): a sharp positive in 0.2 to 0.6 seconds. Straight after a restart, with the file read from the disk, it took 0.8 seconds. The target is under 6.
- **Memory:** under 0.8 GB for the strips. The limit is 2.5 GB.
- **Getting the conversion ready for each new setting** takes about 4 thousandths of a second, four times the Mac's. Three times out of 36 drags it went just over the 10 thousandths allowed.
