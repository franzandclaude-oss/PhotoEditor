# Stage 3 handover in plain English

The plain-English companion to `2026-11-28-stage-3-handover.md`. Started 28 November 2026.

## Read this first: edits saved by this version

**From the second job on, anything this version saves can only be opened as read-only by the main version, and by the laptop, until the laptop is switched to this version too.** So until then, practise on copies of your scans, never the real ones. The same goes for the Google Drive round trip. Billy will remind you before it matters.

## Where things stand

- **Stage 2 is joined into the main version** (28 November), along with hiding the edits files.
- **The stage 3 plan is ready.** The outside reviewer rechecked it and gave 9 out of 10: building can start.
- **Job 1 is finished** (28 November): the Mac speed follow-up. Billy measured it and you chose to stop there; nothing in the app changed. Job 2 is done too (below).
- **Last test counts:** the Mac passes 1,092 tests (none fail; 10 are skipped on purpose). The laptop last passed 1,075 (4 skipped), just before the hidden-files change joined the main version. It hasn't rerun since, and should give the same.

- **Job 2 is finished** (28 November): the edits file has a new layout (called format 4), with room for the new film ticks, the negative conversion settings and the trim. Old edits files open and keep everything you set; they're saved in the new layout from then on. Two Opus checks: the first found no faults in the code, only some tests to tighten; the second approved it, with two small fixes that are now done:
  - a file made by a future version of the app is always opened read-only, never mistaken for a damaged file (decision 202);
  - the Mac and the laptop do their sums very slightly differently in the last decimal place, so one limit is now read with a tiny allowance, too small to matter, so a file never looks damaged after the Drive round trip (decision 203).
- **From now on, anything this version saves opens read-only on the laptop** until the laptop switches to this version. Use copies of scans for any hand checks.
- **Job 3 is finished** (28 November): Film Setup now has three tick boxes side by side: **Souped** (it used to say "Souped film"), **Redscale** and **Cross-processed**. You can tick more than one. The folder remembers them, as it already remembered Souped. The top bar shows one message naming whichever are ticked, for example "Souped and redscaled: colour kept as shot, no automatic correction". One Opus check approved it. The Mac passes 1,130 tests (none fail; 10 skipped).
- **Job 4 is finished** (29 November): the maths that turns the negative into a positive. Nothing to see yet, because it isn't connected to the screen until job 5. The Opus check worked out the eight test answers again on its own, and all eight match. It also asked for the tests to be tightened, which is done. One small change from the plan: the plan said a dust speck, after the picture is made smaller, would leave no faint dark ring at all. In fact the resizing method always leaves a very faint one right next to a speck, as it already does in stage 2. So the test now allows that faint ring, and still checks nothing changes further away. The Mac passes 1,142 tests (none fail; 11 skipped on purpose).
- **Job 5 is finished** (29 November): the conversion is now connected to the screen, exports, the saved preview pictures, the histogram and the eyedroppers, all through one path, so they can't disagree. You still won't see a positive yet: the settings are only filled in by Auto (jobs 7 and 8). Before anything changed, both computers took a fingerprint of everything the old version draws; the new version draws ordinary scans exactly the same, on both. Two Opus checks found no faults in the code; they asked for more and stricter tests, which are done. New: if you mark a scan "Raw negative" yourself and the scanner didn't mark it as raw, the top bar warns "This scan isn't marked as a linear raw scan: the conversion treats it as one, so colours may be off" (decision 201). The Mac passes 1,171 tests (none fail; 11 skipped on purpose).
- **Job 6 is finished** (29 November): the trim (cutting off the film border) now works inside the app's engine: the screen, exports, saved preview pictures, the histogram and the eyedroppers all use only the part you keep, whichever way the photo is turned. You can't set a trim yet; the handles on the picture come in job 12. If a scan is replaced by a rescan of a different size and you keep your edits, any trim is fitted to the new scan, so saving always works. One Opus check approved it; its five small suggestions are fixed, or noted for job 12. The Mac passes 1,192 tests (none fail; 11 skipped on purpose).
- **Job 7 is finished** (30 November): **Auto** now works out the film colour (from the clear film edge) and the darkest and brightest points of the picture. You won't see it in the app until job 8 adds the button. On your new 120 scan it reads the film colour from the edge, within 2 % of your own measurement, and never mistakes the empty holder or the scanner light for film. It takes about a fiftieth of a second. Three Opus checks: the first two asked for changes (scanner light could still be taken for film in unusual cases, and a good edge was thrown away on overexposed frames), so the rule for judging the film edge was rebuilt; the third found two last cases and brought its own fix, which went in and was checked against its tests. Six decisions, 204 to 209, in short:
  - a very dense area such as a bright sky counts as picture, not holder, unless a holder was actually found (204);
  - a film edge is only trusted when something backs it up: the edge seen on two sides, the holder beside it, sprocket holes, or full-brightness light elsewhere (205, 207);
  - where the edges differ, the film colour comes from the clearest one, as you measured it (206, 208);
  - **one limit, written down for the outside reviewer (209):** film with no clear edge anywhere (exposed across the sprocket holes, or trimmed) can't be told apart from an empty holder, so the scanner light may be taken for the film colour there. With colour film the converted picture hardly changes.
  - your older 35 mm scan now says "border not confirmed" (only a thin edge on one side); the picture looks the same.
- **Your way of scanning** (you told Billy 30 November): you crop tight, with no border. Then Auto has to guess the film colour. The plan's answer is the roll setting (jobs 8 and 10): scan one frame per roll with some edge showing, let Auto read it, press *Use for this roll*, and every tight-cropped frame from that roll uses it. **Your answer (30 November):** no problem: you can keep the borders, and they'll most likely be on every frame because you duplicate the frame crop. So Auto should read the film edge on nearly every frame, and the roll setting is there as a fallback.
- **Job 8 is finished** (30 November): opening a raw negative now runs **Auto** by itself, in the background, and the picture turns from the orange negative into a positive. While Auto works (a fraction of a second), edits wait. Auto's result is saved in the photo's hidden edits file, so it only runs once per photo. If Auto can only guess the film colour, a small badge says so; if it can't measure at all, a badge says that. Changing a scan to "Raw negative" and back is one Undo. The folder can also remember a **roll setting** (the film colour of one roll), ready for the button in job 10. One Opus check asked for three fixes, all done:
  - after a failed reload of the scan, an edit could land on the unconverted negative and then Undo kept running Auto again; now nothing but Undo, Redo or the scan type can change it until it's converted (210);
  - a photo whose edits file belonged to another scan couldn't be left after Auto had run; now it can, as with any other photo (211);
  - exporting while Auto worked saved the orange negative; now export waits too (212).
  The Mac passes 1,280 tests (none fail; 14 skipped on purpose). **Remember:** opening a raw negative with this version writes its edits file, so keep using copies of your scans.
- **Test counts after job 2:** the Mac passes 1,121 tests (none fail; 10 skipped on purpose). The laptop passes 1,103 (none fail; 4 skipped), which is its old 1,075 plus the 28 new tests.
- **Test counts after job 7:** the Mac passes 1,241 tests (none fail; 14 skipped on purpose). The laptop reruns at the job 9 milestone.

## Your decisions of 28 November, in one place

- **All the choices in the plan: yes, as recommended** (18 of them; the plan lists each, and the answer documents say what each reviewer thought).
- **Auto does the colour only. You trim the border by hand**, as you do in SilverFast today.
- **Long scans count:** a strip of three 6 x 6 frames, and a six-frame 35 mm strip. They are included in the speed and memory checks.

## One change from the plan

The plan said to measure the Mac's speed with Apple's Instruments tool. That needs the full Xcode, which isn't on the Mac. Billy uses the Mac's built-in `sample` tool instead. It does the same job (it looks, many times a second, at what the computer is busy doing). Nothing else about the job changes.

## What's still open

- ~~The Mac speed job~~ **Done** (decision 199). The Mac does 28.6 changes a second against 30. Each change already shows within two screen refreshes; it misses 30 only because a few changes run very slightly late. The planned shortcut would have saved too little to reach 30, and the other idea (a different row size) made no difference. You chose to stop and move on; 28.6 stays accepted, as in stage 2.
- **Redscale and Cross-processed tick boxes** (jobs 2 and 3).
- ~~**A small fault:** starting the app with a bare file name never shows the thumbnail strip.~~ **Fixed in job 8.**
- **Two things kept for later:** the old Levels comparison files from Photoshop were never saved into the project; and the faster-sums idea that was taken out of stage 2 stays out.
- **Your scans for the later jobs** (15, 16, 17): the same frame as an 8-bit SilverFast scan and as an HDRi RAW, a black-and-white 16-bit RAW, a "souped" RAW, a cross-processed scan, **a three-frame 120 RAW strip**, and two or three other scenes. Copy them to both computers by hand. Everything before job 15 uses made-up negatives and your one 35 mm raw sample.
- **The automatic tests on GitHub** still run only when you ask, and only on Windows.

## What to do on the PC

**Nothing for jobs 1 and 2.** Both are Mac-only so far. The laptop stays on the main version and keeps working as before.

**Now (PC step 33): switch the laptop to the stage 3 version.** Close the app, then ask Billy on the laptop to "do PC step 33 in the stage 3 handover". It fetches the new version, switches to it, and runs the four checks. It should report no failures. From then on the laptop saves edits in the new layout too, so keep practising on copies of scans.

**Done on the laptop (28 November).** It's on the stage 3 version and all four checks pass: 1,103 tests passed, none failed, 4 skipped. The reference pictures are unchanged. From now on the laptop saves edits in the new layout, so use copies of scans for hand checks. More steps get added here as the jobs need them, mostly at the milestones: the end of job 9, then the end of the stage.

**Now (PC step 34, for job 5): record the laptop's "before" snapshot.** Job 5 changes how every picture is drawn. To prove nothing changes for ordinary scans, Billy takes a fingerprint of every output the old stage 2 version makes, on both computers, before the new code goes up. The Mac's is done. Close the app, then ask Billy on the laptop to "do PC step 34 in the stage 3 handover". It runs the old version in a separate folder for a few minutes, saves the fingerprints, pushes them, and tidies up. Nothing about your photos or the app changes.

**Done on the laptop (29 November).** The laptop's fingerprints are recorded and pushed: 309 lines, the same as the Mac's. Both ways of building gave the same fingerprints, and they also match the Mac's exactly. The separate folder is removed. Job 5's code can now go up.
