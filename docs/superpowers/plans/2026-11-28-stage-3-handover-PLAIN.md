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
- **Job 9 is mostly done on the Mac** (30 November): Billy measured how fast the picture keeps up while a conversion setting is dragged, on your two raw scans and three made-up ones (a 120 frame, a three-frame 120 strip and a six-frame 35 mm strip). There's no panel yet, so a test program does the dragging, the same way a panel will. In short:
  - **Opening a raw negative to a sharp positive takes under half a second on the Mac** (the laptop's target is 6 seconds).
  - **Memory stays under 0.8 GB even for the long strips** (the limit is 2.5 GB).
  - **With no other edits, dragging keeps up at the screen's limit:** 30 updates a second on a normal 60 Hz screen, and 43 to 60 on the Mac's faster 120 Hz screen.
  - **With Levels, Curves and colour edits set as well**, the app shows the drag at a slightly lower sharpness while you move (as in stage 2) and keeps about 29 to 38 updates a second. Your 35 mm scan is just under 30 (28.6 to 29). That cost is stage 2's tone edits, which you accepted at 28.6 (decision 199); the conversion itself is quick.
  - Nothing in the app needed changing. One Opus check asked for changes to the test program, which are done and checked again.
  - **Done (30 November):** the laptop's numbers, the one slow laptop test (made fairer, decision 214, now passes) and your milestone check on both computers. **Still to do:** the outside review of this part (you send the pack).
- **Test counts after job 9's test program:** the Mac passes 1,282 tests (none fail; 14 skipped on purpose).
- **Test counts after job 2:** the Mac passes 1,121 tests (none fail; 10 skipped on purpose). The laptop passes 1,103 (none fail; 4 skipped), which is its old 1,075 plus the 28 new tests.
- **Test counts after job 7:** the Mac passes 1,241 tests (none fail; 14 skipped on purpose). The laptop reruns at the job 9 milestone.

## A question for you (job 9)

**What "30 a second on the Mac" should mean.** **Your answer (30 November): put it to the outside reviewer in the milestone review pack; you'll discuss it with them.** The window sends at most 8 picture tiles to the screen per refresh, a stage 2 rule that keeps the window smooth. A typical photo at full-window size is 12 to 16 tiles, so each update takes two refreshes: **on a 60 Hz screen that caps any drag at exactly 30 a second**, however fast the drawing is. The conversion reaches that cap every time.
**Billy recommends:** count "30" as "at the screen's cap". Keep the small shortfall with tone edits set (28.6 to 29 on your 35 mm scan) as already accepted in stage 2. The alternative is to raise the 8-tile rule, which could make the window less smooth; it isn't in this plan.

## Your decisions of 28 November, in one place

- **All the choices in the plan: yes, as recommended** (18 of them; the plan lists each, and the answer documents say what each reviewer thought).
- **Auto does the colour only. You trim the border by hand**, as you do in SilverFast today.
- **Long scans count:** a strip of three 6 x 6 frames, and a six-frame 35 mm strip. They are included in the speed and memory checks.

## One more change, from the laptop's test (decision 214)

The one test that failed on the laptop was a check that the app can't freeze. It gave the whole run 30 seconds, which the Mac needs half of and the laptop can't meet. Now it fails only if **nothing at all gets drawn for 30 seconds**, so a real freeze still fails, and a slower computer gets the time it needs. Billy tried both on the Mac: a pretend freeze fails in 3 seconds, and a pretend slow computer passes. Only the test changed, not the app. The outside reviewer will be told. **Next on the laptop (PC step 36):** run that one test, then the whole set once.

**Milestone check on the Mac (30 November): all four pass.** Your 35 mm scan opens as a positive at once, the Souped note stays after reopening, the export matches the app, and Auto alone is a fair starting point. One thing to know: the app also says "No film border found", because your scan has only a thin line of border along the top, which Auto doesn't trust. That is by design, and goes to the reviewer. **Next on the laptop (PC step 37):** you do the same four checks there.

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

**Next (PC step 35, for job 9): the laptop's speed numbers.** Plug the laptop in, close the app, then ask Billy on the laptop to "do PC step 35 in the stage 3 handover". It runs the checks, makes the three test scans (about 1.3 GB, deleted afterwards), times dragging and opening on each, and writes the numbers down. Part of it needs a restart of the laptop, to time a first open from the disk. It takes about half an hour. Nothing about your photos changes.

**Stopped on the laptop (30 November).** All the checks pass except one test, out of 1,264. That test draws a lot of tiles on two threads and gives up after 30 seconds, as a guard against the app freezing. On the laptop it fails every time, but the app isn't freezing: the laptop is working the whole time and just needs longer than 30 seconds (a faster build of the same test passes in about 21). You chose to go on with the speed runs anyway; Billy on the Mac looks at the test.

**Done on the laptop (30 November).** The speed runs are finished, and the results' plain version explains them. Every drag beats the target, and the laptop opens a negative straight from the disk in under a second.

**Done on the laptop (29 November).** The laptop's fingerprints are recorded and pushed: 309 lines, the same as the Mac's. Both ways of building gave the same fingerprints, and they also match the Mac's exactly. The separate folder is removed. Job 5's code can now go up.

## Job 10: the Negative Conversion panel (built 30 November, checked 1 December)

**What it is:** a new panel under Film Setup that appears only when you open a raw negative scan (colour or black-and-white). It turns the negative into a positive and lets you adjust it.

**State:** built, checked by a second reviewer (three small problems found and fixed), pushed. 1,312 tests pass on the Mac, none fail. Not yet checked by you, and the laptop hasn't run it.

**Three things the check caught, now fixed:**
- Dragging a Shadows/Highlights colour slider to the end and back used to leave the picture slightly changed. Now it comes back exactly.
- If Auto couldn't measure a scan and you pressed *Use for this roll*, later scans would have been told they had a measured base. They now keep the "couldn't measure" warning.
- The panel said "Working out the conversion…" forever if the scan couldn't be prepared. It now says so.

**One call for the outside reviewer (not you):** when a scan's border looks like bare scanner light, the app now labels the base "estimated". That rule is narrower than first planned, because the wide version marked almost every scan "estimated". It's written up as decision 218.

### Your Mac hand check (use COPIES of scans: this version saves in a new layout)

Open a copy of a **raw negative colour scan** with the Mac build. Then:

1. **Panel is there.** A "Negative Conversion" panel sits under Film Setup, above Colour Balance. Open a normal (non-negative) photo: the panel is not there.
2. **Base shown.** The panel shows a colour swatch for the film base and says where it came from (for example "from the border").
3. **Sliders.** Drag Exposure and Contrast. The picture changes live. Press Cmd+Z once: the whole drag goes back in one step.
4. **Type a number.** Click the Exposure number, type 0.33, press Enter. It should show 0.35. Cmd+Z undoes it in one step.
5. **Colour balance.** Drag a Red Shadows slider to the far left, then back to exactly 0. The picture should look exactly as it did before you touched it.
6. **Auto and Detect.** Press Auto: it re-measures, keeps your Exposure/Contrast/balances, and is one Cmd+Z step. Press Detect: only the film base changes.
7. **Off.** Turn the panel's switch off: you see the raw negative (but anything you did in Saturation and the like still applies). On brings it back.
8. **Reset.** Press Reset: sliders go to neutral but the film base stays.
9. **Use for this roll.** Press it. The top bar says "Saved as this roll's setting". Open a second scan from the same folder: it starts with that setting.
10. **Black-and-white negative.** Open a grey negative copy: the panel appears, but there are no Red/Green/Blue balance rows.
11. **No profile picker.** In Film Setup, the profile picker is gone for raw negatives.

Tell Billy which steps pass and which don't. After that comes one short step for the laptop.

### Job 10 hand check result (1 December, Billy ran it on the Mac, on copies)

Steps 1 to 9 and 11 passed in the real app (the picture, undo steps, typed numbers, the colour-balance round trip, Off/On, Reset, Use for this roll, the missing profile picker). Step 10 (grey raw negative) was **not tried by eye**: Ste has no black-and-white raw negative yet. The automated test for it passes. **Owed:** look at a grey raw negative when Ste has one (the panel appears, no Red/Green/Blue balance rows).

Two small things seen: "Saved as this roll's setting" shows in the notices pop-up, not as its own top-bar message; and step 9's "next scan starts with the roll setting" couldn't be told apart, because both test scans were copies of the same file.

## Job 10: what I found on the PC (1 December)

I ran the hand check myself on the PC with a copy of your 35 mm raw scan. The tests also pass here (1,294 pass, none fail).

**Worked:** the panel shows in the right place; the sliders change the picture live and one Undo reverses a drag; typing 0.33 gives 0.35; the Red Shadows slider returns the picture to exactly how it was; the on/off switch works; Reset works; there is no profile picker.

**Not fully checked:**
- **Auto and Detect:** on this scan they change nothing (the film base is only a guess here), so I could not see them make an undo step.
- **Use for this roll:** the "Saved as this roll's setting" message appears in the notices menu, not on the bar itself. The next scan did not copy the exposure. That is how it is designed: ordinary film only passes on the film base, and a guessed base is never passed on. Only souped, redscale and cross-processed film pass on the whole setting. I have not tried it with a souped scan yet.
- **Black-and-white negative:** I have no grey raw negative on this PC, so I could not check that the colour rows disappear. Please copy one over when you can.

**A question for you:** pressing Reset turns this scan dark blue, because it also throws away what Auto worked out. Pressing Auto brings it back. Should Reset leave Auto's work alone?
**Next:** your answer on the Reset question above, then job 11, the eyedroppers. The laptop checks for job 10 are already done.

**Reset question answered (1 December):** Ste said leave it as it is. Reset stays as built (decision 219).

## Job 11: the three eyedroppers (1 December)

Job 11 is built and checked (code `3dcba74`, `6d8aa8e`; 1,334 tests pass, none fail). The Negative Conversion panel now has three buttons: **Pick base**, **Black** and **White**.

- **Pick base:** click the film border (the clear orange or black edge around the picture). Pressing it shows the **whole scan**, even if you had trimmed the border away, with your trim drawn as a dim outline. One click, then the normal view returns.
- **Black / White:** click something that should be pure black or pure white. Each stays on until you press Esc.
- If a point can't work, nothing changes and the top bar says why.

### Your Mac hand check (use COPIES of scans)

Open a copy of a **raw negative colour scan** with the Mac build.

1. **Buttons.** The panel shows Pick base, Black and White. Turn the panel's switch off: Black and White grey out.
2. **Pick base.** Press it. The view should zoom out to the whole scan, border included. Click the border. The film base swatch changes, its label says it was picked, and the normal view comes back. Cmd+Z undoes it.
3. **Not a border.** Press Pick base and click bright sky or a face. Nothing changes and the top bar says it isn't film border.
4. **Black.** Press Black and click a dark part of the picture. That spot goes to black. Press Esc: the cursor goes back to normal. Cmd+Z undoes it in one step.
5. **White.** The same with White on a bright part.
6. **Wrong way round.** After step 5, press Black and click something *lighter* than your white. The top bar should say to set the white point first, and nothing changes.
7. **While Auto works.** Press Auto and quickly try the buttons. They should do nothing until Auto finishes.
8. **Panel off.** Press Black, then turn the panel switch off. The cursor should go back to normal.

Tell Billy which steps pass. After that comes one short step for the laptop.

### Job 11 hand check so far (1 December, Mac, copy of the 35 mm raw scan; paused)

**Passed:** step 1 (Pick base, Black, White all there). Step 2: Pick base on the film border (the top edge) set the base ("Film base: picked"); Undo took it back. Step 3: clicking the left strip (it is picture, a single exposure of a double exposure) was refused with "That isn't film border: it is darker than the border of this scan". Step 4: Black on a dark tree darkened the shadows and the histogram moved; Black stayed armed.

**Not done:** the Esc check and one-step Cmd+Z for Black; steps 5 to 8. The "whole scan shows while picking" part of step 2 can't be seen on this scan (no trim yet, and the trim tool comes in Task 12).

**Mishap:** a keyboard Cmd+Z sent by Billy may have reached Capture One instead of PhotoEditor. Ste to check Capture One's Edit menu. Billy uses mouse clicks only until the app is confirmed in front.

### Job 11 hand check, finished (1 December, laptop, a copy of your 120 raw frame)

You did all eight steps and **all pass**. Billy built the app and opened it; the computer's safety check wouldn't let Billy click through it, so you did the clicking. Still owed: whether Auto or Detect adds an undo step on this scan (Billy forgot to confirm it), the laptop's test run for job 11, a black-and-white raw negative, and a souped raw copy. Your 120 raw frame is on the laptop, in `Desktop\Scans`.

**Laptop checks for job 11 (1 December): all pass.** Formatting, the code-quality check, licences and the reference pictures are fine, and 1,316 tests pass with none failing (the Mac has 1,334; the difference is tests that only run on the Mac). You also confirmed that Auto and Detect each add one undo step, which closes the last gap from job 10. **Job 11 is finished on both computers.** Still owed from job 10: a black-and-white raw negative and a souped raw copy to look at. Next is job 12, the trim handles on the picture.

### Job 11 on the Mac too (1 December, evening)

Billy also ran it on the Mac with mouse clicks only, on a copy of the 35 mm raw scan. **Pass:** the three buttons; Pick base on the border (then Undo); the not-a-border refusal; Black (one Undo puts it fully back); White; the wrong-way-round refusal ("That point isn't darker than the white point: set the white point first", picture unchanged); panel off puts the eyedropper down. Not checked on the Mac (you did them on the laptop): the Esc key, and the buttons idle while Auto works (Auto is too quick to catch). One thing to know: White on a dark spot is accepted when the black point is still at zero. That is right, the white point is still above the black.

## Job 12: the trim handles on the picture (built 1 December, not yet checked by you)

**What it does.** A *Trim…* button (in the Negative Conversion panel for raw negatives, in Film Setup for raw positives). Press it and the picture zooms out to the whole scan, the part outside the trim goes dim, and eight little squares appear on the edges and corners. Drag a square to move that edge. Enter or *Done* keeps the trim (one Undo step); Esc leaves it as it was; *No trim* puts the handles back to the scan's edges, so Enter then removes the trim. Space-drag or middle-drag still moves the picture around.

**How it was checked.** An independent check found one real gap (raw positives had no button); it is fixed, plus some tests made stricter. The Mac has 1,365 tests passing, none failing. Nothing has been tried by a real mouse yet.

**Next.** Your hand check on copies (steps coming), then a laptop test run, then job 13 (film stocks).


### Your Mac hand check for job 12 (use COPIES of scans)

Open a copy of a **raw negative colour scan** with the Mac build, with the Negative Conversion panel open.

1. **Start.** Press **Trim…**. The view zooms out to the whole scan, the outside of the trim is dim (with no trim yet, nothing is dim), and eight small squares sit on the edges and corners. The button looks pressed, and **No trim** and **Done** appear.
2. **Drag an edge.** Drag the left-edge square inward. The edge follows the mouse smoothly and the picture does not jump or re-zoom while you drag. Try a corner too.
3. **Limits.** Drag an edge all the way across the picture: it stops with a small gap (at least 64 pixels) and never goes outside the scan.
4. **Move the picture.** Hold Space and drag, or drag with the middle button: the whole picture moves, even over a square. Press Space in the middle of a handle drag: the handle lets go, and nothing jumps when you release Space.
5. **Keep it (Enter).** Press Enter. The tool closes, the normal view returns trimmed, and Cmd+Z takes the trim away in **one** step.
6. **Esc.** Press Trim…, drag an edge, press Esc. Nothing changes: the old trim is still there.
7. **Done button.** Press Trim…, drag, press **Done**. It keeps the trim, one Cmd+Z undoes it.
8. **No trim.** With a trim set, press Trim…, press **No trim** (handles go back to the scan's edges, tool stays open), then Enter. The trim is gone; one Cmd+Z brings it back. (Pressing No trim then Esc leaves the old trim.)
9. **Things that close it without keeping.** Press Trim…, drag, then try each of these in turn: Cmd+Z; switching to another photo; pressing Black or another tool; turning the panel switch off. Each should close the tool and keep the previous trim.
10. **Split view.** Open the split view (before/after), then press Trim…: the split closes, and holding `\` does nothing while trimming.
11. **Arrow keys.** While trimming, the left and right arrow keys must not change photo.
12. **Turned photo.** Turn the photo a quarter turn, press Trim…, drag a corner. The corner you grab is the one you see, and after Enter the trim matches what you drew.
13. **Raw positive.** Open a copy of a raw positive: **Film Setup** has Trim… and it works the same way. On an ordinary (developed) photo there is no Trim… button.
14. **Pick base after a trim.** After setting a trim, press Pick base: the whole scan shows and the border (even if trimmed away) can be clicked.

Tell Billy which steps pass. After that comes one short step for the laptop.

### Two new black-and-white raw scans (1 December, laptop)

You scanned two black-and-white raw negatives into `samples\Raw`: a normal frame and a souped one. (That folder isn't in git, so you copy them to the Mac yourself.) Billy opened copies while you kept your hands off. Both open fast (0.24 s and 0.10 s) and turn into a good-looking positive; the souped one is a dim scan that Auto stretched into a usable picture, and it says "No film border found: the film base was estimated", which is the right message for it. This gives the souped raw copy and the grey raw negative the job 10 hand check was waiting for. **Not done yet:** judging Auto's tones against SilverFast, the trim, a grey export, and the panel's controls by hand.

**Why you couldn't see Negative Conversion:** the app on the laptop had been built before the panel was added. Billy rebuilt it (40 seconds) and the panel appeared after Film Setup. From now on, rebuild before every hand check.

**One thing to look at:** on the rebuilt app, the souped copy showed an orange bar ("That isn't film border: it is darker than the border of this scan") and Undo was already switched on, though nobody clicked. Probably a left-over edits file from the first run, but not confirmed.

**Parked for the end of the build:** the app opens with a console window; one added line fixes it (see the handover). The version is still 0.1.0 and the app doesn't show it.
### Job 12 hand check run by Billy (1 December, Mac, release build at `f44f36f`, mouse and keys driven by Billy, copy of the 120 raw frame)

**Pass:** 1 (Trim… shows the whole scan, handles, No trim and Done); 2 (edge and corner drags follow smoothly, no jump); 3 (an edge dragged across stops just short of the other side, about the 64-pixel gap); 4 (middle-drag and Space-drag pan over a handle without moving it); 5 (Enter keeps the trim, one Cmd+Z removes it and nothing more); 6 (Esc keeps the old state); 7 (Done keeps it, one Cmd+Z undoes it); 8 (No trim resets the handles and stays open; Enter then removes the trim, one Cmd+Z brings it back; No trim then Esc leaves the old trim); 9 (Cmd+Z, switching photo and pressing another tool all close the tool without keeping the drag); 11 (left arrow twice did not change photo); 12 (turned a quarter: the existing trim showed on the turned side, the corner dragged was the corner seen, Enter kept what was drawn); 13 (a raw positive has Trim… in Film Setup and it works with Done and one undo; a developed photo has none and its trim is cleared).

**Does not pass:** step 9, last item. Turning the Negative Conversion panel's switch off leaves the trim tool open (handles and *Trim…* still showing) while Black and White grey out. Not fixed yet; waiting for Ste's call.

**Partly done:** 10 (with the split view on, pressing Trim… showed one picture; Billy did not see the split open first, and did not hold `\`); 14 (Pick base showed the whole scan with the trim as an outline and ended after one click; a click on a non-border was refused with the right message; Billy could not hit the very thin border strip with the mouse, so the "border outside the trim" click is covered only by the automated test). Not done: Space pressed in the middle of a handle drag (automated test only). The copy of the scan was left as a raw positive after the test.

### Job 12 hand check, all 14 steps, on the laptop (1 December, Billy drove the mouse at your go-ahead, copies of the Soup scan and the other new grey scan)

**Pass:** steps 1 to 8, 10, 11, 12, 13 and 14. In short: the handles drag smoothly, stop at the minimum gap and at the scan's edge, Space-drag moves the picture (even from a handle, and pressing Space in the middle of a handle drag lets go cleanly), Enter, Done and Esc do what they say with one Undo step, No trim works both ways, the split view closes when you press Trim…, the arrow keys don't change photo, and a turned photo's trim matches what you draw. For 13, a normal photo has no Trim…, and a photo marked Raw positive by hand gets Trim… in Film Setup and it works the same way (you had no raw positive to try). For 14, with the left border trimmed off `bw.tif`, Pick base showed the whole scan and a click on the trimmed-off border set the base ("Film base: picked").

**Two things that differ from the steps (your call):**
1. **Ctrl+Z while trimming** closes the trim tool and also undoes the trim you had set before, so the scan goes back to untrimmed. The step said it should keep the previous trim. The design only says an Undo never keeps a half-made trim, so this may be what you want.
2. **The Negative Conversion tick box:** switching it off leaves the trim tool open (handles still showing). The Mac found the same. Collapsing the panel header does close it.

**Not conclusive:** on the Soup scan the film border is only about 3 pixels thick on screen, and three Pick base clicks gave a refusal, a silent end with nothing set, and nothing at all. It is probably just too thin to hit at this zoom, but the silent end with no message is worth a look.

**Also:** the trim tool was already open when Billy took over (you had probably clicked it). Billy had to rebuild the app twice during the day so it had the panel and then the trim.

### Job 12: two fixes after the hand checks (1 December)

You said yes to both. **1.** Turning the Negative Conversion tick box off now closes the trim handles (nothing is kept). **2.** The Pick base, Black and White eyedroppers now always say something when they can't do their job: "That changes nothing" (you clicked the same border twice), "That click wasn't on the picture", "Couldn't read that point", and so on. This is the likely cause of the silent end on the thin-border Soup scan, but I could not reproduce it exactly, so please try it again there. The Mac has 1,369 tests passing, none failing. Next: the laptop test run on this version.

### What to do on the laptop now (PC step 40, job 12)

Close the app, then ask Billy on the laptop to "do PC step 40 in the stage 3 handover". It fetches the latest version, runs the five checks (formatting, code quality, licences, reference pictures, all tests) and reports. The Mac has 1,369 tests passing; expect about 1,351 on the laptop (a few tests only run on the Mac), none failing. One thing for you to try after: on the copy of the Soup scan, press Pick base and click the thin border a few times. Each click should now say something (or set the base), never do nothing.

### Laptop checks for job 12, and your Soup retry (1 December)

**All checks pass.** Formatting, the code-quality check, licences and the reference pictures are fine, and **1,351 tests pass with none failing** (the Mac has 1,369; the difference is Mac-only tests, and Billy had worked out 1,351 beforehand).

**Your Soup retry:** with Pick base armed, Billy clicked the thin border five times. **Every click now says something** ("That isn't film border: it is darker than the border of this scan"); none ends in silence any more. None of them could set the base: that border is only about 3 pixels thick on screen, too thin for the pick to read as border at this zoom. A thicker border (like `bw.tif`'s) works. Clicks above the picture say "That click wasn't on the picture" and leave Pick base ready.

**Job 12 is finished on both computers**, apart from your decision on Ctrl+Z while trimming: it closes the trim tool and also undoes the trim you had before. Say if you want that changed. Next is job 13 (film stocks).

## Job 13: film stocks, film base and Copy from previous (built 1 December)

Job 13 is built and checked (code `4ffaba5`, `c2f1268`; 1,385 tests pass, none fail). Two new things can be saved in a preset (Settings menu, **Save settings…**):
- **Negative conversion** (a "film stock"): the black and white points, colour balances, exposure and contrast. No film base, no trim.
- **Film base**: a roll's measured film base and where it came from.

Both are only offered on raw negatives, and are skipped (with a message on the top bar) on a photo with a different number of colour channels (colour versus black-and-white). **They start unticked in the Save window**, so a preset saved on one roll doesn't quietly overwrite the next roll's measured base; tick them on purpose. Applying a preset never changes the roll setting; only **Use for this roll** does. **Copy from previous photo…** now also copies the whole conversion between two raw negatives (never the trim), with a tick labelled "Negative conversion (with film base)".

Old presets still work, and a preset with only tone settings is still saved in the old format, so the laptop (still on the earlier version for settings) can read it. A preset with a conversion or film base is in the new format and the earlier version refuses it as too new. Billy saw both of these happen with the real earlier code.

### Your Mac hand check for job 13 (use COPIES of scans)

Open copies of two **raw negative colour scans** (the 120 frame and the 35 mm frame are fine), with the Negative Conversion panel open on both.

1. **Save a film stock.** On the first photo, move Exposure and Contrast a little. Settings, **Save settings…**. Check Negative conversion and Film base are **unticked** to start. Tick **Negative conversion** only, name it "Test stock", Save.
2. **Apply the stock.** Go to the second photo, Settings, **Apply settings…**, pick "Test stock". Exposure and Contrast take the values; the **film base does not change** (the swatch and its label stay as they were). One Cmd+Z undoes it.
3. **Save a film base.** On the first photo (base from the border), Settings, **Save settings…**, tick only **Film base**, name "Test base", Save.
4. **Apply the base.** On the second photo, apply "Test base". The swatch changes and the label says it came from a preset. One Cmd+Z undoes it. The roll setting (Use for this roll) is unchanged by both applies.
5. **Estimated stays estimated.** If you have a photo whose base shows "estimated", save its film base, apply it to another photo: the label should still say estimated.
6. **Wrong kind.** With a black-and-white raw negative open (the Soup or BlackandWhite scans), apply "Test base" (a colour base): it is skipped and the top bar says why. Try applying either preset to an ordinary positive photo: the top bar says it isn't a raw negative.
7. **Copy from previous.** Edit the conversion on photo 1 (move Exposure). Open photo 2 (a raw negative of the same kind), Settings, **Copy from previous photo…**. The window offers "Negative conversion (with film base)". Copy: photo 2 gets photo 1's conversion, and **keeps its own trim**. One Cmd+Z undoes it.
8. **Auto alone doesn't count.** Open a fresh raw negative you have not touched (Auto sets its colour on its own), then go to another photo and try Copy from previous: it should say no other photo has been edited yet (or not offer that photo).

Tell Billy which steps pass. After that comes one short step for the laptop.

### Billy's Mac hand-check results for job 13 (2 December, on copies of scans)

Billy drove the mouse; Ste watched nothing and touched nothing. Two colour raw negatives (copies of the same 35 mm scan), one grey raw negative (Soup copies), one raw positive.

1. Save a film stock: **pass**. Both new ticks start unticked; ticked Negative conversion, saved "Test stock".
2. Apply the stock: **pass**. Exposure 1.60 and Contrast 41 arrived, film base label unchanged, one Cmd+Z undid it.
3. Save a film base: **pass**.
4. Apply the base: **pass**. Label changed to "from a preset", Exposure untouched, one Cmd+Z undid it. (Both photos were copies of one scan, so the swatch colour could not visibly differ. The roll setting was not checked by eye.)
5. Estimated stays estimated: **pass, weak**. Saved the estimated base from one grey negative and applied it to another: label stayed "estimated". Both already had the same base, so nothing changed (Undo stayed greyed). Unit tests cover the real case.
6. Wrong kind: **pass**. Colour base on a grey negative: skipped with "it fits only a raw negative of the same kind (colour or black-and-white)". On the raw positive: skipped with "this photo isn't a raw negative".
7. Copy from previous: **pass**. The window offered "Negative conversion (with film base)"; copying moved Exposure 0.70 and Contrast 41 across; one Cmd+Z undid it. "Previous photo" means the photo you looked at just before. **Keeps its own trim** was not tried (no trimmed photo set up); unit tests cover it.
8. Auto alone doesn't count: **pass**. After looking at an untouched photo, Copy from previous was greyed with "No other photo has been edited yet."

No faults found. The laptop step is PC step 41, already done (1367/0/8).

## Job 14 (before/after, the new shortcut) - built, checked, pushed

Billy built and checked this. While you hold `\`, or use the split view, the "before" side now keeps the negative conversion (it used to be the raw negative colours only if the conversion was off). While you drag a conversion slider the before side stays still and catches up when you let go. New shortcut: **Cmd+Shift+N** (Ctrl+Shift+N on Windows) opens the Negative Conversion panel; press again to fold it. It works on colour and black-and-white raw negatives and does nothing on other photos. The top-bar badges already existed; I only added a test that they fit.

### Your Mac hand check for job 14 (use COPIES of scans)

Open a copy of a raw negative colour scan.

1. **Hold `\`.** With Negative Conversion on and Exposure moved, hold `\`: the before side shows the picture with tone tools off but still as a positive (not the orange negative). Let go: back to normal.
2. **Split view.** Turn on Before | After. Left and right both look like a picture; the left has none of your tone edits.
3. **Drag Exposure in split view.** The left side stays still while you drag, then matches the new conversion a moment after you let go.
4. **Switch the conversion off** (the tick next to Negative Conversion). The before side shows the orange negative.
5. **Cmd+Shift+N** with the panel open and out of sight (scroll the side bar down): it jumps to it. Press again: it folds. Open a black-and-white raw negative: it works there too. Open an ordinary positive scan: nothing happens.
6. **Badges.** Open the black-and-white raw negative (base estimated) and look at the top bar: it shows one notice badge that fits on one line; widen and narrow the window and it should never wrap.

Tell Billy which steps pass. PC step 42 is for the laptop.

### Billy's Mac hand-check results for job 14 (2 December, on copies of scans)

Billy drove the mouse, on a copy of a colour raw negative, a grey one and a raw positive.

1. **Hold `\`: could not be done.** Billy's tool cannot hold a key down in a way the app notices (tried two key codes). Done instead with the split view: step 2.
2. Split view: **pass.** Both sides are pictures; the left shows no Levels edit but keeps the exposure (exposure is part of the conversion, so Before keeps it by design).
3. Drag Exposure in split view: **pass.** Mid-drag the left side stayed as it was while the right followed; a moment after letting go the left matched the new exposure.
4. Conversion switched off: **pass.** The left shows the orange negative, and the panel greys out.
5. **Cmd+Shift+N: pass.** On the colour negative with the panel open it scrolled to it; pressed again it folded. On the grey negative it brought the panel up. On the raw positive nothing happened.
6. Badges: **partly.** The grey negative showed one "⚠ 1 notice" badge on one row. The window was not narrowed and widened by hand (the unit test covers 640 to 2000 wide).

Please try holding `\` yourself at some point (step 1): it is the one thing Billy could not do. No faults found.

Task 9 is closed as well: Billy measured the split view with the held before side on all five scans, and it costs nothing (results file, 2 December).

## The black-and-white comparison with SilverFast, first run (2 December)

I built the comparison tool (it lives in `spikes/silverfast-benchmark`) and ran it on your palm trees pair: the raw scan converted by the editor's Auto, against SilverFast's own conversion of the same frame.

**What it shows:** the two pictures line up perfectly, so this is about brightness, not position. **The editor's Auto is darker than SilverFast everywhere**: about a stop darker through the middle and upper tones, and the brightest leaves don't quite reach white. The darkest shadows are close. I have not changed anything, and it is one frame. Whether SilverFast's lighter look is the one you want is your call.

**To look yourself:** the picture is `compare.png` (SilverFast on the left, the editor in the middle, the difference on the right: grey means the same, darker means the editor is darker).

**For the Mac (job for Billy, nothing for you to copy):** the two pictures (`PostiveCompare (Negative).tif` and `64_Bit_HDRi_RAW BlackandWhite.tif`) are now in git on this branch, so Billy's pull brings them into `samples/Raw` (the new black-and-white one replaces the old, bigger one). Then Billy builds, builds the tool and runs it. The numbers should match this PC's; if they don't, that is worth knowing.


## The colour comparison with SilverFast, first run (2 December)

I taught the comparison tool about colour and ran it on your two new files: `ColourCompareRaw` converted by the editor's Auto, against `ColourCompareSilver`, SilverFast's own conversion. They are the same frame at the same size, so they line up perfectly.

**What it shows:** the brightness is close (the editor is only a touch darker; the black-and-white one was a whole stop out). **The colour is what differs.** The editor's picture is **cooler and flatter**: skin and highlights come out grey-blue where SilverFast gives warm orange. The shadows are the closest. The overall colour difference score is 9.1 (it was 7.9 on the black-and-white pair); for scale, below about 2 you can't see a difference and around 10 it is plainly visible side by side.

**A possible reason (not tested):** this frame has no film border, so the editor had to guess the film's base colour instead of measuring it. The other suspects are how the editor balances the three colours, and the colour-space step at the end. I have not changed anything.

**To look yourself:** the picture is `compare.png` in the `bench-colour` folder of my scratch area (SilverFast left, editor middle, difference right); ask me to show it again.

**For the Mac (job for Billy, nothing for you to copy):** both pictures are in git. The big raw one is zipped (`ColourCompareRaw.zip`, 90 MB) because GitHub refuses single files over 100 MB; Billy unzips it, rebuilds the tool and runs it. The numbers should match this PC's. If they don't, that is worth knowing.

**Your part:** whether SilverFast's warmer skin is the look you want, or the editor's cooler one, is your call.

**Update (2 December): the colour result needs care.** You are right that the frame has a border on three sides, and the editor did not find it (the app agrees with my tool). The border is very thin and its colour differs from side to side. When I gave the tool the base colour you picked by hand, the colour difference got slightly **worse** (10.6 instead of 9.1), so the cooler skin does not come from the base colour. I have changed nothing in the editor. Next: find out why it misses the border, and test the colour balance separately. Waiting for your go-ahead and the wider-border scans.

**Update 2 (2 December):** I tried changing contrast, exposure, linking the colour channels, your hand-picked base, and looser border rules. None brings the editor closer to SilverFast's warm skin, and none makes it find the border. The editor's own setting was the closest of all of them. So SilverFast simply renders this frame warmer and more colourful. Which look is right is still your call, and the wider-border scans will tell us more.

## The colour comparison with the full border (2 December)

I ran your two full-frame scans (as much border as the holders allow). **The result is the same as before:** the editor still does not find a border to measure the film base from, and its colour is still cooler and flatter than SilverFast's (colour difference 10.2; was 9.1). So the border is not the reason. The four borders also differ from each other in colour (the right one is noticeably bluer than the bottom), so even by eye there is no single obvious base. The Mac has a new job (step 47) and the two pictures are in git (the big raw one zipped). The question that is yours: is SilverFast's warmer skin the look you want?

## The colour fit (2 December)

I measured *how* SilverFast's colour differs from the editor's. **Mostly it is the balance of the three colours, not the colour strength.** Compared with the editor, SilverFast keeps **a lot more red** (about 1.4 times), **a little less green**, and **less than half the blue**, and it lifts the shadows a touch. Doing just that to the editor's picture, with no other change, brings the colour difference down from 10.2 to 7.1. Put plainly: the editor makes the brightest part of each colour channel come out white, and that pulls the warm skin towards neutral and blue; SilverFast does not do that, so its skin stays warm. That is my reading of the numbers, not yet proved by changing the editor. Nothing has been changed. If you want the warmer look, the thing to adjust is how the editor sets its white points, and it would need testing on your other scans first.

## The second colour frame (2 December)

This frame has a clear film border, and the editor **found it and measured the base from it**. The result is different from the first colour frame: **the colours are right** (the colour cast is within 1.5 of SilverFast on average), but **the editor's picture is about one stop darker** than SilverFast's, just as it was on the black-and-white frame. Raising the editor's exposure by one stop, and nothing else, takes the colour difference from 10.7 down to 4.5.

Putting the three frames together: **the repeatable thing is that the editor comes out darker than SilverFast** (about a stop). The warm-versus-cool skin on the first colour frame did not repeat, and may come from that frame's guessed base colour and its lack of bright areas. Nothing has been changed. Whether to brighten the editor's starting picture is your call: look at the SilverFast and editor pictures side by side and say which you prefer. The Mac has a new job (step 48); the big raw file is in two halves because GitHub refuses files over 100 MB.

**Your judgement (2 December):** you prefer SilverFast's brighter picture. I have written that down; nothing in the editor has changed yet.

**Exposure test (2 December):** adding about one stop (1.1 to 1.2) to the editor's starting picture brings it very close to SilverFast on the black-and-white frame (colour difference 1.3, nearly identical) and close on the second colour frame (4.0, from 10.7). The first colour frame is left out, as you said. I have not changed the editor: it is a design choice how to build the extra stop in, and I want your say first.

**Reviewer's answer on making Auto brighter (3 December):** the outside reviewer says try the simple fix (start about 1.1 stops brighter) only as an experiment, and look at the bright parts of the pictures first. I did that on the Mac. Result: a brighter start does match SilverFast's middle tones, but it turns far more of the bright areas pure white (on the yellow flower, the petals lose their texture; SilverFast keeps it), and the first colour frame gets worse. So a simple lift is probably not the final answer; a gentler bright end (a new curve) looks more promising. **Your job:** open the pictures in `Desktop/Claude/mac-sheet-colour2` (and `-grey`, `-colour1`): `overview.png` and `crop-clipped.png` (magenta versions show where white is reached) and tell me which exposure looks best. The editor has not been changed. Full reviewer reply: `docs/Reviews/PhotoEditor-stage-3-auto-brightness-response-PLAIN.md`.
