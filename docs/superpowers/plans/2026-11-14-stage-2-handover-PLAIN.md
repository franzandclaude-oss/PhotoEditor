# Stage 2 handover in plain English

The plain-English companion to `2026-11-14-stage-2-handover.md`. Started 15 November 2026.

## PC test watcher

**Removed on 17 November, as you asked.** The PC no longer tests the Mac's work by itself every 15 minutes. From now on Billy runs the PC's checks while you're there, as in "What to do on the PC" below. Its old logs are kept on the PC in case they're wanted.

## What has been done: the first job of stage 2

When you accepted stage 1, the independent reviewer asked for three things about exporting to be put right first. Billy has done all three, on the Mac.

1. **Replacing a file you didn't see.** Before, when you chose *Replace*, the app checked the file only when the export actually began. If exports were queued, the file could have changed in the meantime, and the app would replace whatever was there by then. Now the app remembers exactly which file you agreed to replace (or that the name was free). If something is different when the export's turn comes, nothing is written, and the top bar asks: "{name} changed since you chose to replace it. Replace it now?" (or, if the name was free when you chose it and a file has turned up since, "A file called {name} appeared before the export started. Replace it?"). *Replace* looks again and goes ahead; *Cancel* drops that export. Your edits are exported as they were when you pressed *Export*, even if you've changed the photo since. If you open another photo before answering, the question goes and the top bar says that file wasn't exported, so the app isn't left holding the old photo in memory.
2. **A copy that fails part-way.** This only happens on the Mac; Windows always moves the file into place and never needs to copy. On a Mac, a USB stick formatted for Windows can't move files safely, so the app copies the export into place instead. If that copy fails (the stick is full, say), a file is left behind with the export's name. Before, the message just said "Couldn't save". Now it says exactly what happened: "Couldn't finish saving {name}: an empty file was left with that name. Delete it, or export under a new name." The app still never deletes a file by name, so it can never delete the wrong one.
3. **The kept `.replaced` copies.** Every *Replace* keeps the old file beside the new one, with `.replaced` added to its name. After 1,000 of them for the same name, there's no room for more. Now the app says so before it starts, in plain words: "There are already 1,000 kept copies of {name} (files ending .replaced). Delete some, or export under a new name." It never writes over a kept copy.

Also, the export window no longer touches the disk while you use it: making the folder and looking at what's already there now happen in the background, so the window can't stall on a slow or sleeping drive.

**The independent reviewer's own check for item 2** was done on a small pretend USB stick (a 16 MB disk image, formatted like a Windows stick and almost full). The copy ran out of room, the file it left was empty, the original was untouched, and the message was the one above. The pretend stick was then thrown away.

The work has had its first two reviews: it matches the plan, and the fixes asked for in the code review are made.

## The second job: saying when the picture can't be shown properly

This was the fourth thing the independent reviewer asked for. Billy has done it on the Mac.

1. **Your screen's colour profile.** Every screen has a colour profile that tells the app how it shows colour. If the app can't use yours (the file is damaged or missing, or it's a black-and-white profile), it shows colours as standard sRGB instead. It already did that, but silently. Now the top bar says so: "Your screen's colour profile can't be used. Showing colours as standard sRGB." The message goes as soon as a usable profile is set, even if that profile is itself standard sRGB. A screen with no profile at all shows nothing, as before.
2. **A part of the picture that won't draw.** The app draws the photo in squares. If one square fails, before it would quietly try again on every screen refresh, for ever. Now it tries once, and the top bar says "Part of the picture couldn't be drawn:" followed by the reason. It tries again only when something changes (you edit, zoom past 100% or back, open the photo again, or the screen's profile changes), and the message goes once it works.

Both reviews of this job have been through it, and Billy has made the changes they asked for: the app now remembers what kind of problem stopped a square (for example, too little memory, which might work if tried again later), the top bar's messages are worked out in one place that is tested, and the Windows part finds a profile even when its file is in a folder with a very long name. All 553 automatic tests pass on the Mac. Nothing about how pictures look has changed.

## The third job: room for tone settings in your edits files

This is the first piece of the tone work itself. Nothing new shows on screen yet; it is the groundwork the Levels, Curves and colour panels will stand on.

1. **Your edits files can now hold tone settings.** Every version of a photo now has a place for Levels, Curves, colour balance, saturation, black-and-white and toning. They start at "change nothing", so a photo looks exactly as before.
2. **Your existing edits files are safe.** Billy made an edits file with the stage 1 app itself (two versions, a turn, a profile picked from a file), and checked that this build opens it with every version, turn and profile exactly as they were, gives it the "change nothing" tone settings, and saves it in the new form (called format 3). The old copy kept beside it (the `.bak` file) still opens, and after the next save it is in the new form too.
3. **What the old app does with a new file.** Billy also tried it the other way round: the stage 1 app, given an edits file saved by this build, says "These edits were made by a newer version of PhotoEditor. Update the app to open them.", opens the photo without saving anything, and leaves the file exactly as it was. So nothing is lost, but **once you edit a photo with this build, use this build (or later) on both computers.**
4. **Settings can never be nonsense.** Every tone setting has its limits (for example, the Levels black point always stays at least 2 steps below the white point, and a curve has at most 16 points, as agreed). Anything that would break them is quietly brought back within them before it is kept, and an edits file that breaks them is treated as damaged rather than trusted. A file with a curve of millions of points is turned away at the 17th: the points are never built.

**What Task 4 did.** It added the way the tone tools will see brightness (the same curve screens use), so that Levels and Curves behave the way people expect. Nothing shows on screen yet.

**What Task 5 did.** It added the sums behind the colour tools: warmer/cooler and green/magenta balance (keeping overall brightness), the Levels sliders, and the curve line that passes smoothly through the points you place. Nothing shows on screen yet.

**What Task 6 did.** It added the sums behind the Saturation panel and the black-and-white and toning panel. Saturation and vibrance change how colourful a photo is without changing how bright anything is, and vibrance goes gently on skin. The black-and-white mix works like real coloured filters: the red filter makes a blue sky about a stop and a half darker, as agreed. Toning tints a black-and-white photo most in the mid-tones and leaves pure black and pure white alone, and Sepia, Selenium and Cyanotype come out at the colours their names promise. Nothing shows on screen yet.

After the reviews, Billy prepared these sums to run quickly over a whole picture, and checked that the quick versions give exactly the same answers as the careful ones. Nothing about how pictures look has changed.

**What Task 7 did.** It joined all those sums into one step, the "tone stage", that every view of the photo will go through: the screen, exports, the stored preview, the histogram and the eyedroppers. So they can never disagree. It is built once each time you change a setting, takes a few millionths of a second to build, and holds under 3 KB. A setting left at "change nothing" is skipped, so an untouched photo is left exactly as it was.

The independent review found that the first plan's shortcut for Levels and Curves (a ready-made table of answers) could be badly wrong in one corner: a strong Levels gamma, just above the black point. Billy worked the answers out exactly for every pixel instead, and checked them against a slow, separately written version of the same sums. The worst difference found anywhere is far smaller than the smallest step a 16-bit file can store. The reviewers' own awkward examples now come out right (with an earlier version of the plan, one of them came out about 33 steps too dark in 8-bit terms). Billy also deliberately broke the step in two ways to check the tests would notice; they did.

Both reviews passed it. After them, Billy made it a little quicker (3 to 13 per cent on most settings, and about a third for Levels alone on a black-and-white film scan) without changing a single answer: he checked that every result is identical, to the last digit, to the version the reviewers passed. He also added a test that feeds it nonsense values (infinities, "not a number") to show it never crashes on them.

Nothing on screen changes yet: the next job connects it to the pictures. All 635 automatic tests pass on the Mac.

**What Task 8 did.** The tone settings now reach the pictures: the photo on screen, exports, and the small preview the strip shows. There are no panels yet to move them (they come later), so you won't see a difference in the app; the tests set them directly.

- **First, a record of how everything looked.** Before changing anything, Billy took a fingerprint of every picture stage 1 makes from the three test documents (the screen at every zoom level on two kinds of screen, both kinds of TIFF export, and the strip's preview), and saved those fingerprints. After the change, a photo with no tone settings gives exactly the same fingerprints, to the last byte. So nothing you already do changes. The PC makes slightly different (but equally correct) pictures from the Mac at the last digit, so it needs its own fingerprints, taken from the same "before" version: that is the first PC step below.
- **The screen and the export agree exactly.** With tone set, a pixel on screen and the same pixel in an 8-bit sRGB export are identical.
- **Black-and-white and toning.** A colour photo turned black-and-white becomes a true one-channel picture: it can be exported as a greyscale file (Gray Gamma 2.2), and in a colour file every pixel is perfectly neutral. A black-and-white film scan that you tone becomes colour everywhere: on screen, in the preview, in JPEGs, and in TIFFs, where "The scan's own" profile gives Adobe RGB, as you agreed.
- **What happens with "The scan's own" profile, and with a greyscale one.** A colour photo you've turned black-and-white, exported with "The scan's own" profile, stays an ordinary colour file in the scan's own profile, with every pixel perfectly neutral; it is saved as greyscale (Gray Gamma 2.2) only when you pick that from the list. This is your choice of 15 November. And if you pick a greyscale profile for a toned photo, the app says, as you agreed (call C15): "A toned photo needs a colour profile. Choose sRGB, Adobe RGB or another colour one." A colour photo that isn't black-and-white still gets the old message.
- **The reference pictures are safer.** The check pictures the tests compare against can now only be rewritten by naming each one; the old "rewrite them all" switch does nothing. Two new ones, with tone set, were written once on the Mac. The three from stage 1 are untouched.
- **Your 21 sample scans** now each export a second time with a fixed tone, and are still left exactly as they were.

After the first review, Billy also added checks that tone always comes before resizing (in exports and in the strip's preview) and that the screen copes when a photo switches between colour and black-and-white. After the second review, the export window also tidies itself: if you had picked greyscale and then turn black-and-white off while the window is open, it goes back to "The scan's own" rather than showing an error (a saved setting that asks for greyscale on a colour photo is left as it is, and the window says why it can't be used, as before), and for a toned black-and-white film scan "The scan's own" now says it will be Adobe RGB. All 657 automatic tests pass on the Mac.

## The ninth job: keeping the picture moving while a slider moves (first half)

There are no sliders yet; this job gets the screen ready for them, and measures how fast it is, before any panel is built.

**The problem it fixes.** A slider sends about 60 small changes a second. Before, every change told the app to throw away the picture it was halfway through drawing and start again. If drawing took longer than a sixtieth of a second, the picture never caught up: it stayed as it was until you let go.

**What happens now.** Once the app starts drawing a version of the picture, it always finishes it and puts it on screen. Changes that arrive meanwhile wait, and only the newest one is kept. As soon as the picture is on screen, the app starts on the newest change. So the picture keeps moving while you drag, a step behind your hand rather than frozen.

- If drawing is slow (more than about a seventh of a second), the app draws the next changes at half the detail, so they come quicker; full detail comes back as soon as you stop for a moment.
- If one square of the picture can't be drawn, it no longer holds things up: the rest is shown, the next change tries that square again, and the top bar keeps saying a part couldn't be drawn until it works.
- Opening another photo, switching version, or changing the screen still starts straight away, as before.
- With `--debug`, two new lines count the changes that reached the screen in the last second, and, separately, those that reached it with a square missing (never counted as drawn).

**How fast it is on the Mac.** Billy wrote a test drive that does exactly what a slider will do (60 changes a second for 5 seconds, on the real drawing path) and counts how many reach the screen. The target is 30 a second on the Mac (15 on the laptop).

| Scan | With balance, Levels, a curve and saturation | With Levels alone |
|---|---|---|
| 35mm colour (`Lots.tif`) | 6.4 a second | 12 a second |
| 120 colour (`BAD.tif`) | 6.4 a second | 9.8 a second |
| the long black-and-white strip | 19.8 a second | 20 a second |

**So the Mac misses its target**, by a long way with several tools on. The target stays as it is; the numbers are reported as they are. Most of the time goes on the tone sums themselves (about 60% with several tools on), and the rest on converting the picture for the screen, which was already the slow part in stage 1. Exporting `BAD.tif` with tone set takes 5.9 seconds on the Mac (2.4 without tone).

**After the reviews.** Both reviews passed it, and the second asked for some fixes, now made. Two of them could have frozen the picture in the real app: when many squares finished at once, the last few could wait to be shown until something else happened; and a tiny change in the window's own layout (the top bar making room for a message) could make the app start the picture again and again without finishing. Both are fixed and tested. Billy also measured at the Mac window's real size (2560 × 1350 screen pixels on the Retina screen): the same numbers, because the app draws the same squares. The window itself still has to be looked at by eye, on both computers, before the sliders are built: the Mac's screen was asleep.

**After the second look.** The reviewer approved the fixes and asked for two small ones, now made: a tiny sideways move of the picture no longer counts as showing different squares, and zooming right out during a slow drag no longer counts a picture as drawn when nothing was drawn. The PC had also found three of the new automatic tests failing now and then when the computer was busy. Billy made the same thing happen on the Mac by keeping all its processors busy, found the cause (on a busy computer the tests' timing changed what they were checking, not the app), and made the tests steady: they then passed every time under the same load. All 678 automatic tests pass on the Mac; the PC should now see 674 pass.

Two small things you and the PC noticed by hand are written down to look at later: the export window's "would overwrite your original" line stays after you change the name, until you press *Export* again; and a scan copied into the open folder didn't show up in the thumbnail strip.

**What happens next.** The laptop runs the same test drive (below). With its numbers, Billy and you decide how to speed it up (the plan's next step: a faster way to convert for the screen, and showing half detail from the start of every drag). Nothing about how pictures look has changed: all 678 automatic tests pass on the Mac, and the check pictures are untouched.

## The ninth job, second half: making the drag faster

You chose to speed things up before any slider is built. Billy tried the three agreed ways, one at a time, measuring each on the Mac with the same test drive (60 changes a second for 5 seconds).

1. **A faster way to show colours on the screen.** Before, every square of the picture went through the general colour library to suit your screen. For ordinary screens (yours included) there is a much quicker way that gives the same picture to within one shade step in 255. Showing the picture without tone now takes about a quarter of the time. Exports and the small stored previews don't use it: they stay exact. Because the screen picture changed by up to one shade step, the "fingerprints" of the screen pictures in the automatic tests were taken again, once, in their own step. The PC must get exactly the same fingerprints; if it doesn't, Billy stops and reports.
2. **Cheaper tone sums.** Billy tried a quicker way to do one of the sums. On its own it was quicker, but inside the real tone work it made no difference, so it was not kept.
3. **Sharing each square among the processors.** Before, each square of the picture was drawn by one processor, so at the end of a redraw some processors sat idle. Now the rows of each square are shared among whichever processors are free. The picture is exactly the same.

**Your screen.** Billy read the Mac screen's own colour profile ("Color LCD"). It is the ordinary kind, so the faster way is used on it. The PC's standard Windows profile should be the same kind; the PC will check. With `--debug`, a new line says "fast display: on" (or why not).

**Updates a second on the Mac** (target 30):

| Scan | Several tools: before → now | Levels alone: before → now |
|---|---|---|
| 35mm colour (`Lots.tif`) | 6.4 → **19** | 12 → **14** |
| 120 colour (`BAD.tif`) | 6.4 → **10 to 18** | 10 → **17** |
| the long black-and-white strip | 20 → **59** | 19 → **60** |

(`BAD.tif` with several tools jumps between about 10 and 18 from one run to the next: each full-detail redraw takes just under the time at which the app switches to half detail.)

**Still short of 30**, except the strip. Billy also tried the plan's last idea, half detail from the very start of every drag: with Levels alone that gives 45 to 48 a second, but with several tools still only 20 and 26. It was measured, not kept, because it changes how every drag looks. What is left to pay for is mostly the tone sums themselves.

**After the review.** The reviewer found that the faster way to show colours could, on some unusual screen profiles (ones with a clipped white, a flat stretch in their curves, or curves made of two pieces that don't meet), be up to two shade steps out instead of at most one. Billy now works out the worst case for each profile before using it, and keeps to the exact way for any profile that could go over; ordinary screens, yours and every standard one on the Mac, still get the faster way. He also made one sum more precise, which changed the screen fingerprints by a tiny amount once more (taken again; this time in the same step as that sum, not on its own as the plan asks, which the reviewer noted and accepted; the PC must match them). Other background work (checking the scan, making thumbnails and so on) now has its own processors, so the picture no longer waits behind it while you drag (a big background job can still slow a drag a little, as it shares the machine). The speed is the same as above.

**Over to you.** As agreed, Billy has stopped here: you decide what happens next before any slider is built. Billy also made the three small fixes the last review asked for (one about counting half-detail redraws correctly when you zoom during a drag, two in the tests). All 698 automatic tests now pass on the Mac.

## Your choice: sharp while it keeps up

On 17 November you chose "softer only when needed", and to go on to the histogram, the Levels panel and the eyedroppers with the speed targets written down as they are, not lowered. Billy has built it on the Mac.

While you drag a slider, the picture now stays sharp as long as it keeps up. Only on scans too big to keep up does it go a little softer while you drag, and only after two slow redraws in a row, so one odd slow moment (the computer busy with something else for an instant) doesn't soften the rest of your drag. The moment you pause, it is sharp again, and the next drag starts sharp.

**Updates a second on the Mac now** (target 30):

| Scan | Several tools | Levels alone |
|---|---|---|
| 35mm colour (`Lots.tif`) | 18, a little softer while dragging | **51**, a little softer while dragging |
| 120 colour (`BAD.tif`) | 25, a little softer while dragging | **56 to 58**, a little softer while dragging |
| the long black-and-white strip | **60**, sharp all the way | **60**, sharp all the way |

So with Levels alone, and on the strip, the Mac now beats its target comfortably. With several tools on, the colour scans are still short of 30; as you agreed, that is written down, not hidden.

A check of Billy's work asked for a few small things, now done. The one you might notice, once there are sliders: if you switch to another photo, or another version, in the middle of a drag, it now starts sharp too, rather than carrying the last photo's softness over. Nothing about how your finished pictures look has changed, and all 705 automatic tests pass on the Mac.

## The tenth job: the histogram

The histogram is the little graph above the Levels sliders that shows how much of the picture is dark, middling or bright, for each colour and overall. Billy has built the part that works it out; **nothing new shows on screen yet**: the Levels panel, the next job, will draw it.

- It shows the **finished picture**, with all your tone settings, on the same scale as the Levels sliders.
- It is worked out in the background **once the picture has finished redrawing**, so it never slows the picture down. Zooming in or out doesn't make it start again; changing a setting does, and so does resizing the window by enough to change the picture size it is worked out from.
- It also counts how much of the picture is **clipped**: pure black or pure white, where detail is lost. The same rule will light up those places on the photo when the eyedroppers come (job twelve), so the two always agree.
- Only one is worked out at a time. While you drag a slider, the ones that are already out of date are thrown away; the one for where you stop is kept. An answer for another photo or version is never shown on the wrong one.
- On the Mac it takes about a second or a second and a half for the big colour scans, and dragging is as quick as before. All 720 automatic tests pass on the Mac, and none of the check pictures changed.
- A check of Billy's work found nothing serious and asked for a few small fixes, now done. The one that matters: if you change a setting and then undo it before the picture has caught up, the histogram for the undone picture is now worked out again, instead of being forgotten.
- When the Levels panel is built, Billy will check by hand on the Mac that the histogram appears when a photo opens, isn't worked out again when you zoom, and changes when you finish dragging a Levels slider.

## The eleventh job: dragging, the side panel, Levels and the histogram on screen

This is the first time the new tone tools appear in the window. Billy has built them on the Mac. **Nothing has been clicked by hand yet**: he can look at the window but can't press keys or drag in it, so the checks below are for you.

- **A drag is one step.** When you drag a slider, the picture updates all the way along, but *Undo* goes back to before the whole drag in one go, not one tiny step at a time. If you press *Undo* while still holding the handle, the drag stops there, and the handle does nothing more until you let go. A drag that ends where it began leaves nothing to undo. Switching to another photo or version in the middle of a drag never changes the new one.
- **The side panel.** Down the right-hand side, top to bottom: the histogram (the little graph of dark to bright), **Levels** (open), and **Film setup** (now here, and closed until you open it). *Versions* stays in the top bar. The other tools (colour balance, curves, saturation, black-and-white) come in later jobs.
- **Levels.** Pick Master, Red, Green or Blue (a grey scan has Master only). Under the graph are three handles: black, grey (the middle) and white. The black and white handles stop a little short of each other, and the grey one stays between them whatever you do. Below that is a black-to-white strip with two handles for the output, and number boxes for every value (you can drag a number or type one). The tick switches the tool off and on; *Reset* puts it back to nothing.
- **The histogram.** While you drag, the graph stays but goes pale, because it is for the picture a moment ago; shortly after you let go the new one is drawn at full strength. It is never shown for another photo or version.
- **Fixed after the checks of Billy's work:** typing a number now changes the picture once, when you press Enter (it used to make an undo step for every digit); a plain click on a handle no longer moves it; if the computer ever misses you letting go of the mouse, the next click starts a fresh drag instead of joining the old one; and when two handles sit on top of each other, the one nearest the click wins (or the one that can move the way you drag). Two small things were noted and left: a drag that ends where it started can still make the picture redraw and the graph go pale for a moment, and two four-line pieces of code repeat each other.
- **Left for the twelfth job (done there, see below):** the three eyedropper buttons (Black, Grey, White), the *Clip* button on the graph, and showing clipped places while you drag a handle with the Alt key held. In the eleventh job they were drawn but greyed out. The plan says "corner buttons" for the graph; Billy drew one *Clip* button, and the twelfth job settled it: it stays one.
- **Seen so far:** Billy opened a colour photo and a grey one and looked at the window: the layout is as above, and the histogram appears after opening. The tests: 765 pass on the Mac (45 new), none fail, and none of the check pictures changed.
- **For you to try on the Mac:** (1) the panel order; (2) the histogram appears soon after the picture is sharp and doesn't redo itself when you zoom; (3) dragging the middle handle changes the picture while you drag, and the black and white handles stop before they meet; (4) the graph goes pale while you drag and is full strength again after you let go; (5) *Undo* once after a drag goes back before the whole drag, *Redo* brings it back; (6) holding a handle and pressing Undo stops the drag; (7) *Reset* and the tick work; (8) a grey scan has no channel buttons and a grey histogram; (9) clicking a handle without moving it changes nothing and leaves nothing to undo, and typing a number then pressing Enter is one change, not one per digit; (10) after you move the black or white handle, notice whether the graph still lines up under the handles. It won't, because the graph shows the picture after Levels (the plan says so). Tell Billy if that bothers you.

## The twelfth job: eyedroppers and showing clipped places

The three eyedropper buttons under the Levels graph now work, and so do the *Clip* button on the histogram and the Alt-drag trick. Billy built this on the Mac. **Nothing has been clicked by hand yet** (he can look at the window but can't press keys or click in it), so the checks below are for you.

- **Picking from the picture.** Press *Black*, *Grey* or *White*, then click the picture. The app looks at a small patch (5 by 5 dots) where you clicked, works out what colour it is at that point in the editing, and changes Levels:
  - **Black** sets the black points (red, green and blue) to what you clicked, so that spot becomes black. **White** does the same for white.
  - **Grey** adjusts the middle of each colour so that the spot you clicked loses its colour cast and keeps its brightness. If you click something nearly pure black or pure white, it can't tell what to do: it changes nothing and says "Pick a mid-tone for the grey point" under the buttons.
  - On a **grey scan** only *Black* and *White* are there, and they change the one overall setting.
  - Each click is **one step to undo**. A button stays pressed in while its eyedropper is in use.
- **Putting it down.** *Esc* puts the eyedropper down. So does pressing its button again, picking another one, *Undo* or *Redo*, switching to another photo or version, or switching the Levels tool off.
- **Never on the wrong thing.** The patch is read in the background. If the answer comes back after you've pressed *Esc*, undone, or moved to another photo or version, it is thrown away and changes nothing. If you click and the answer comes back a moment later, it still counts, exactly once. If you click twice quickly, only the answer to the second click counts, whichever answer comes back first. An answer is judged only at the end of each round of the app's checking, so a colour-profile change arriving in the same round also throws it away. Billy tested each of these by holding the background work back and then letting it go, and by taking each safety rule out in turn to see a test fail.
- **Showing clipped places.** *Clipped* means so bright it has become pure white, or so dark it has become pure black, so the detail is gone. The *Clip* button in the corner of the histogram shows them on the picture itself: **red** where highlights are clipped, **blue** where shadows are. It is one button for both (Billy chose one rather than two, the simpler of the two the plan allowed). It stays on until you press it again, also when you open another photo.
- **Alt-drag.** Hold the Alt key (Option on the Mac) and drag the black or white handle under the histogram: the red and blue marks show for as long as you drag. Let go of Alt, or of the mouse, or press *Undo* or *Esc*, and they go (*Esc* ends the drag there; what you had dragged so far stays, as one step to undo). The grey handle doesn't do it. This was left over from the eleventh job.
- **Nothing leaks.** The red and blue marks are drawn only on what you see on screen. They are not part of the picture's edits, not saved in the edits file, not in exports and not in the small saved preview. Billy checked that the same drag with and without Alt saves exactly the same edits, and that drawing marks and then drawing without them gives back the very same picture.
- **Seen so far:** Billy started the app on a colour photo but could not take a picture of the window (the screen would not give one), so he **has not seen the new buttons on screen**. Everything was checked by automatic tests only.
- **The tests:** 812 pass on the Mac (47 new), none fail, and none of the check pictures changed.
- **Billy's choices:** one *Clip* button, not two; a click that answers late after an *Undo* is dropped and the eyedropper is put down (not picked up again); the red wins where a spot is clipped at both ends; the grey point is worked out from the spot's own brightness. They are written in the handover's list (numbers 90 to 100).
- **For you to try on the Mac:** (1) the three eyedropper buttons and *Clip* are no longer greyed out; (2) *Black*: the button stays pressed, click the darkest part, the picture changes, one *Undo* puts it back and the button comes out; (3) *White* on the brightest part, the same; (4) *Grey* on something that should be neutral: the colour cast goes; on pure black or white it changes nothing and says "Pick a mid-tone for the grey point"; (5) *Esc* puts the eyedropper down, and so does pressing its button again; (6) hold Alt (Option) and drag the black or white handle: red and blue marks show while you drag, and go when you let go of Alt or of the mouse, or press *Esc* (what you dragged so far stays, as one *Undo* step); the grey handle never shows them; (7) the *Clip* button shows the marks until pressed again, also on the next photo; (8) a grey scan has only *Black* and *White*; (9) export with the marks showing: the saved file has no red or blue marks; (10) zoom right in and click: it picks the dot under the pointer. Tell Billy what looks wrong, and in particular whether the marks are easy enough to see.

## Made on the PC: the Levels graph lines up with its handles

You asked for the graph in the Levels panel to work like Photoshop's, and Billy built it on the PC on 17 November.

- **The Levels graph now shows the picture going into Levels**, before Levels changes it. When you move the black or white handle, the graph stays where it is, so each handle sits over the part of the picture it cuts off. *Master* shows overall brightness; *Red*, *Green* and *Blue* each colour on its own.
- **The graph at the top of the panel is unchanged**: it still shows the finished picture, like Photoshop's Histogram panel.
- **A bonus:** the Levels graph no longer goes pale or changes while you drag a Levels handle. It only updates when something before Levels changes (the colour balance, the film setup or the colour profile).
- **Billy's own call, as Photoshop does it:** if Red, Green or Blue have their own Levels set, *Master* still shows the picture before any Levels.
- **Checked:** all 812 automatic tests pass on the PC (4 of them new), pictures and exports are unchanged, and dragging is just as fast. The graphs take a little longer to make in the background (5 to 13%), which never holds the picture up. Seen working in the app on the laptop.
- **The Mac needs to bring itself up to date** before carrying on, as this changed some of the same files.

## The thirteenth job: the curve editor

Built on the Mac (18 November), not yet looked at by you. Under *Levels* in the side panel there is now a *Curves* panel: a square with a line across it, which is the curve. Behind the line is a faint picture of the brightness of the photo going into Curves (the same idea as the Levels graph, so it stays still while you move the curve). The choices Billy made:

- **Click empty space and a point appears on the line.** Drag it to bend the curve. Click a point to pick it. Drag a point right off the square and it's deleted (the two end points are never deleted, only moved).
- **At most 16 points.** A click that would make a 17th does nothing.
- **A point can't pass its neighbours.** It stops one step short (a step is 1 out of 255), so the curve can never be spoiled.
- **Keys:** arrows nudge the picked point by 1 step (Shift: 10 steps); *Delete* or *Backspace* removes it; **+** and **−** pick the next or the previous point. Two number boxes (*Input*, *Output*) show the picked point and can be typed into.
- **The arrow keys never change photo while the curve has the keyboard.** The curve keeps the keyboard while a point is picked, and gives it back when none is.
- **One drag is one Undo.** Undo also drops the point you had picked.
- **Colour scans** have *Master*, *Red*, *Green*, *Blue*. **Black-and-white scans** have *Master* only.
- **Left out on purpose:** the eyedropper buttons come with the next job, and the presets menu later. *Reset channel* puts one curve straight; the *Reset* at the top of the panel puts all four straight.
- The graph behind the curve is the picture going *into* Curves, the same way Photoshop does it. For *Master* it is the overall brightness of that picture.

**Speed note:** the picture shown behind the curve is now worked out in the same pass as the main histogram, so it adds only about 6% to the time a histogram takes (it was 39% when done separately).

**Tests:** all 24 new ones pass on the Mac (850 pass, none fail, 8 skipped). On the laptop he expects 843 to pass and 4 to be skipped (worked out, not yet seen). The check pictures haven't changed.

**Where it stands (19 November):** the laptop ran everything (850 pass, 4 skipped) and Billy did the eight hand-check steps there: seven passed, typing a number failed. That is fixed on the Mac and you checked step 5 on the Mac: it passes. Then you did the other seven steps on the Mac: **all eight pass on the Mac**. The laptop confirms the fix this evening (step 16 under "What to do on the PC").

**Task 13: your hand check on the Mac.** Open a colour scan.
1. Find *Curves* under *Levels*. Click on the line: a point appears. Click two or three more places and drag them about; the picture changes while you drag.
2. Click on the line and drag in one go: one *Undo* takes it all back, the new point included. A click, let go, then a separate drag: two *Undo*s.
3. Drag a middle point off the square: it disappears. Try the same with an end point: it stays (it just stops at the edge).
4. Pick a point and press the arrow keys (also with Shift held), then *Delete*. The photo must **not** change to the next one in the strip while you do this. Then click somewhere outside the curve (or press *Undo* so no point is picked) and the arrow keys change photo again.
5. Press **+** and **−**: the highlighted point moves along the line. Type a number in *Input* or *Output* and press Enter: the point moves.
6. Make a curve with many points: after 16, another click does nothing.
7. Change *Master / Red / Green / Blue*: each has its own curve. Move a *Levels* slider: the graph behind the curve changes; move a curve point: the graph doesn't.
8. Open a black-and-white scan: only *Master* is offered. Close and reopen the photo: your curves are still there.

## The fourteenth job: curves on the photo itself

Built on the Mac (19 November), not yet looked at by you. Three new things in the *Curves* panel, all about using the photo itself instead of the little square:

- **A marker.** While the *Curves* panel is open and you move the mouse over the photo, a thin yellow line stands in the square at the brightness of the spot under the mouse, and a dot sits where the curve sends that brightness. It follows the mouse; move off the photo and it goes. It shows the colour you have picked at the top (*Master*, *Red*, *Green* or *Blue*).
- **A button called *On image*.** Press it in, then press on the photo: a point appears on the curve for the brightness of that spot (or, if the curve already has a point very near that brightness, that point is picked instead). Keep the button down and drag up or down: the point goes up or down. Dragging all the way up the height of the photo on the screen goes from the bottom of the curve to the top. Let go and it is done. The whole press and drag is one *Undo*. **Esc** puts the button back up.
- **Three eyedroppers: *Black*, *Grey*, *White*.** Click one, then click a spot on the photo. *Black* and *White* move the two ends of each colour's curve so that the spot becomes pure black or pure white. *Grey* adds a point on each of the red, green and blue curves so that the spot becomes a neutral grey (the same brightness, no colour tint). Each click is one *Undo*. Black-and-white scans have only *Black* and *White*, and they work on the *Master* curve.

How it behaves, the choices Billy made:

- **If you let go of the mouse before the photo's answer arrives, nothing happens** (no point, no change). Same if you press **Esc** or pick another colour channel before the answer arrives. An eyedropper click is different: the answer still counts even if you let go, because a click is finished the moment you press.
- **A curve never gets more than 16 points.** If the curve is full, pressing on the photo picks the nearest point, and the grey eyedropper moves the nearest point instead of adding one.
- **The marker never piles up work.** While you move the mouse fast it only keeps the newest spot waiting, so the program stays quick.
- **The *Grey* of *Levels* is unchanged.** It still makes the three colours equal at the *Levels* step. Curves come after *Levels*, so if you have set a curve on one colour the final picture is whatever that curve makes of it. For a neutral final picture use the *Curves* grey eyedropper.
- The button of an eyedropper you are using now puts down only that eyedropper (before, it also put down anything else in use).

**Tests:** new ones for every rule above, including each of the "answer arrives late" cases. All 24 new ones pass on the Mac (884 pass, none fail, 8 skipped). On the laptop he expects 877 to pass and 4 to be skipped (worked out, not yet seen). The check pictures haven't changed.

**Task 14: your hand check on the Mac.** Open a colour scan, with *Curves* open.
1. Move the mouse over the photo: a yellow line and a dot appear in the Curves square and follow the mouse. Move off the photo: they go. Pick *Red*, move over the photo again: the line is now for red. Fold the *Curves* panel away (click the words **▾ Curves** in its title line; the arrow turns to ▸): the line goes. Click them again to bring it back.
2. Press **On image**, then press on a dark or middle spot of the photo and let go: a point appears on the curve and is picked (the *Input* and *Output* boxes show it). Press *Undo*: it is gone, in one step.
3. Press on the photo again and, holding the mouse button, drag up and down: the point follows (up is brighter), the picture changes while you drag, and the point never moves sideways. One *Undo* takes the whole drag back. Press on the same spot again: no new point, the same one is picked.
4. With a point just added from the photo, press an arrow key: the point nudges (the photo does not change to the next one).
5. While the button is down, press **Esc**: the drag stops and the button comes up. (Letting go of the mouse, or changing colour channel, before the photo's answer arrives adds no point; that can't be done by hand, it is too quick, and the automatic tests cover it.)
6. Click the *Black* eyedropper (the one in the *Curves* panel, next to *On image*), then click the darkest part of the photo: the left end of each colour's curve moves to that brightness and the dark spot goes black. *White*: the same at the bright end. Each is one *Undo*. **The *Master* curve does not move:** the eyedroppers change the *Red*, *Green* and *Blue* curves, so pick each of those to see its end move (each a little differently). The histogram at the top moves, because it shows the finished picture.
7. Reset the curves, click *Grey* and click a spot that should be neutral (a grey card, or a tinted wall): the tint goes. Click *Grey* again on another spot: a point is added or moved, never doubled.
8. Press *On image* so it is pressed in, then click *Black*: *On image* pops up and *Black* is pressed in. Click *On image* again: *Black* pops up. Switch the *Curves* tick off (or *Undo* until it goes off): *On image* pops up too. Open a black-and-white scan: only *Black* and *White* are offered.

**Checked on the Mac (20 November): all eight pass, step 4 after a fix.**
- **Step 4 failed at first:** with a point added from the photo, once the mouse button was let go, an arrow key went to the next photo (while the button was still held, the arrows did nudge the point). **The cause:** letting go counts as a finished click on the photo, and a click anywhere outside the Curves square takes the keyboard away from it; with nothing holding the keyboard, the arrows change photo. The automatic tests had only tried the arrows while the button was down. **Fixed** (20 November): when you let go of a press made with *On image*, the Curves square keeps the keyboard. A new automatic test lets go and then presses the arrows, as you did; it failed before the fix. **Checked again by hand: passes**, and a plain click on the photo without *On image* still lets the arrows change photo. All the automatic tests pass on the Mac (885 pass, none fail, 8 skipped).
- **Step 6:** you looked at *Master*, where nothing moves (by design, as in Photoshop); on *Red*, *Green* and *Blue* the ends moved.
- **Step 7:** Billy checked it from the saved edits: your *Grey* clicks put points on the red, green and blue curves that make the clicked spot equal in all three (plain grey), and no point was doubled.
- **Two ideas you might want later, not built:** the panel titles fold away but don't look clickable; and a faint outline of the red, green and blue curves on the *Master* view, so the eyedroppers' change shows there too.

## The fifteenth job: colour balance, saturation and vibrance

Built on the Mac (20 November). Two new panels on the right:

- **Colour balance:** *Temperature* (its track runs blue to yellow) and *Tint* (green to magenta), each with a number box beside it.
- **Saturation and vibrance:** two sliders, *Saturation* and *Vibrance*, each with a number box.

Each slider goes from −100 to +100, 0 changes nothing. Each panel has its own on/off tick and *Reset*. Both start folded away. Black-and-white scans don't show them at all.

How it behaves, the choices Billy made:

- **The order down the right side is now the plan's:** histogram, Levels, Film setup, Colour balance, Curves, Saturation and vibrance. Film setup moved up from the bottom.
- **A handle moves only when you drag the handle itself,** and it keeps the same distance from the mouse as you drag, like the Levels handles. Clicking on the track doesn't make it jump. That keeps a double-click clean.
- **A double-click on a slider puts that one slider back to 0,** in one *Undo*.
- **One drag is one *Undo*; a typed number is one *Undo*.** A number past 100 stops at 100.

**Checked by Billy's code checker first.** It found the first version let a press anywhere on the track move the handle (and snap it to the mouse); fixed, with tests. Four small things too, all fixed. All the automatic tests pass on the Mac (896 pass, none fail, 8 skipped). The check pictures haven't changed.

**Task 15: your hand check on the Mac.**
1. The order down the right side is as above.
2. Temperature's track runs blue to yellow; Tint's green to magenta.
3. Drag a handle: the photo changes as you drag. One *Undo* takes the whole drag back.
4. Press on the track away from the handle and drag: nothing moves.
5. Double-click a slider: only that slider goes back to 0; one *Undo* brings it back.
6. Type 150 in a number box: it stops at 100.
7. Switch each panel off and on: the photo changes back and forth. *Reset* puts both its sliders back to 0.
8. Open a black-and-white scan: neither new panel is there.

**Checked on the Mac (20 November): all eight pass.**

## The sixteenth job: black-and-white and toning

Built on the Mac (20 November). Two new panels on the right, after Saturation, both starting folded away:

- **Black-and-white** (colour scans only; a black-and-white scan doesn't show it). Its tick is the conversion itself. Three sliders, *Red*, *Green* and *Blue*, from −200 to +300 %, and under them the total. The total shows in a warning colour when it isn't 100 %, because then the photo gets lighter or darker. Five presets: Neutral, Red filter, Orange filter, Yellow filter and Green filter. A double-click on a slider puts it back to its Neutral value (21, 72 or 7).
- **Toning.** It works when the photo is black-and-white: a black-and-white scan, or a colour scan with Black-and-white on. Otherwise it's greyed out and says "Turn on black-and-white to tone" (you can still open and fold it). *Hue*, with a rainbow track and a small square showing the colour, and *Strength*. Tick *Split* for separate highlight and shadow colours and a *Balance* between them. Three presets: Sepia, Selenium and Cyanotype blue; a preset turns *Split* off.

How it behaves: one drag is one *Undo*; a typed number, a preset or a double-click is one *Undo*. A hue typed as 360 goes round to 0. If you switch Black-and-white off, the photo goes back to colour with no tint, and the toning settings are kept for when you switch it on again.

**Checked by Billy's code checker first.** Nothing serious. Two small things fixed: the colours on the hue track weren't quite under the handle (Sepia looked yellower than it is), and the greyed Toning panel couldn't be opened, with its message far from its title. All the automatic tests pass on the Mac (910 pass, none fail, 8 skipped). The check pictures haven't changed.

**Task 16: your hand check on the Mac.**
1. On a colour scan, Black-and-white and Toning are after Saturation, both folded away.
2. Toning is greyed and says "Turn on black-and-white to tone"; it still opens and folds by its title.
3. Switch Black-and-white on: the photo goes grey and Toning can be used.
4. *Red filter* on a blue sky: the sky goes clearly darker; the total still reads 100 %.
5. Drag Green: the total changes and shows the warning colour away from 100. Double-click Green: back to 72. One *Undo* brings the drag back.
6. Toning on, *Sepia*: warm brown; the square and the colour under the *Hue* handle look orange-brown. *Selenium* and *Cyanotype blue* too.
7. Tick *Split*: Highlights, Shadows and Balance appear; the shadows' hue changes only the shadows.
8. Black-and-white off: back to colour, no tint. A black-and-white scan: no Black-and-white panel, and Toning works straight away.

**Checked on the Mac (20 November): all eight pass.**

## The seventeenth job: before and after

Built on the Mac (20 November). Two ways to see the photo as it was before your tone changes (Levels, Curves, colour balance, saturation, black-and-white and toning all off; the film setup, colour profile and turns stay as they are):

- **Hold `\`.** The whole picture shows "before", with a *Before* label in the corner. Let go and your edit is back at once. It does nothing while you're typing in a number box.
- **Split view.** Shift+`\`, or the *Before | After* button in the top bar. Before on the left, after on the right, with a divider you can drag. Zoom and pan move both sides together. While you drag a slider only the right side is redrawn: the left is drawn once and kept.

How it behaves: the eyedroppers and clicking on the photo for Curves work only on the right-hand side. The before side never shows the clipping warning colours. After you've looked once, "before" is kept ready, so the next press of `\` shows it straight away. Each tool's own tick still gives before and after for that one tool.

**Checked by Billy's two code checkers, then once more after the fixes.** The first check (does it do what the plan says) found that the app could briefly use more memory for the picture than its allowance when the split opened, a grey flash each time `\` was pressed, and three smaller things; all fixed. The second (is the code sound) found a test that would have failed on a bigger or busy computer, and that `\` could get stuck on "before" if you let go of it while holding Shift; both fixed, with small tidy-ups. The re-check approved, and its two small points (a one-frame gap when the split opens with memory full, and `\` on keyboards where it needs AltGr) were fixed too. All the automatic tests pass on the Mac (940 pass, none fail, 8 skipped). The check pictures haven't changed.

**Task 17: your hand check on the Mac.** First switch on a couple of tools (Levels, Saturation) so before and after look different.
1. Hold `\`: the photo without your tone changes, and a *Before* label. Let go: your edit is back at once.
2. Press `\` a few more times: "before" appears at once each time, with no grey flash.
3. Shift+`\`: split, before on the left, after on the right, divider in the middle, labels at the top.
4. Drag the divider left and right: smooth, and it stops short of either edge.
5. Drag a slider in the split view: only the right side changes. Note roughly what "edits drawn" says.
6. Zoom and pan in the split view: both sides stay lined up as one picture.
7. The eyedropper or Curves on the left side: nothing happens. On the right: as usual.
8. Hold `\`, press Shift, let go of `\`, let go of Shift: you end on "after" (or the split), not stuck on "before".
Also: the *Before | After* button opens and closes the split.

**Checked on the Mac (20 November): all eight pass.**

## The eighteenth job: saved settings

Built on the Mac (21 November). Settings can now be saved under a name and used again, on any photo, on either computer.

- **The *Settings* button** at the top of the right-hand panels. *Save settings…* names a set and ticks which tools go in (colour balance, Levels, Curves, saturation and vibrance, black-and-white and toning). *Apply settings…* lists your saved sets; choosing one changes the photo in one step, so one *Undo* takes it back. *Copy from previous photo…* takes the ticked tools from the last other photo you edited.
- **In Curves:** *Presets* lists the saved sets that hold curves, and choosing one changes only the curves. *Save curves…* saves the curves on their own.
- **Where they live:** Documents → PhotoEditor → Presets, one small file each, so you can copy them between the Mac and the PC.
- **Never lost:** a name already in use is refused ("A preset called … already exists. Choose another name."), whatever the capitals; nothing is ever replaced and the app never deletes a preset. A damaged or strange file is listed greyed out with the reason, never used.
- **On a black-and-white scan:** only what fits is used: Levels, Curves (the overall curve only) and toning. A set with nothing that fits is greyed out.

**Checked by Billy's two code checkers, then once more after the fixes.** The first check (does it do what the plan says, and would the tests notice if it didn't) found nothing serious; its small points and four missing tests were dealt with. The second (is the code sound) found one real fault: after one save, a second save under a name already in use could close the window as if it had worked, without saying it was refused. Fixed, with smaller ones (the windows now close when you change photo, copied preset files are told apart, files from Notepad are read). The re-check approved. All the automatic tests pass on the Mac (983 pass, none fail, 8 skipped). The check pictures haven't changed.

**Task 18: your hand check on the Mac.**
1. Edit a colour scan with Levels and Curves, then *Settings ▾ → Save settings…*, all ticked, as "Test 1": the window closes.
2. *Save settings…* again as "test 1": refused with the "already exists" message, and the message goes when you type.
3. On another colour scan, *Apply settings… → Test 1*: the edits appear; one *Undo* takes them all back.
4. *Copy from previous photo…*: it names the first scan; with only Levels ticked, only Levels changes, one *Undo* back.
5. Curves *Presets ▾ → Save curves…* as "Curve A"; on another photo, choosing it changes only the curves.
6. On the black-and-white scan, *Test 1* applies Levels and Curves only; a colour-only set is greyed out.
7. With *Save settings…* open, the → key doesn't change photo; Esc closes it; changing photo in the strip closes it.
8. In Finder, Documents → PhotoEditor → Presets holds `Test 1.json` and `Curve A.json`: keep them for the PC.

**Checked on the Mac (21 November): all eight pass.**

Two things you noticed while checking, neither new: the photo jumps a little after each edit when the window isn't full size (most likely the *Saving…* word pushing *Export…* onto a second line of the top bar; the nineteenth job keeps the bar on one line, and will be checked with the window smaller), and `Edited.tif` is slow to show edits (the known speed shortfall, on the list for the end of the stage).

**Fixed on the PC (21 November): the photo jumping after each edit.** It was the *Saving…* word, as guessed. At some window sizes it pushed the end of the top bar onto a second line while each save ran, so the bar got taller, the photo shrank a step to fit and the side panels moved down; when the save finished it all went back. Now the bar always keeps the room for *Saving…* and leaves it blank when nothing is being saved, so the bar can't change height. A new automatic test makes an edit with the save held back and checks the photo's size at 46 window sizes; it failed before the fix and passes now. On the Mac, check it with the window not full size.

**Your decision for the nineteenth job: the "No colour profile in this file…" message goes** (21 November: it isn't needed). On the PC, with the window full size, a 120 black-and-white scan put that message at the very end of the top bar with almost no room left. Its words were wrapped a few letters to a line, the bar grew to most of the window's height, and the photo and side panels were pushed out of sight. Any message in the bar can do this until the nineteenth job keeps the bar on one line.

## The nineteenth job: shortcuts and a top bar on one line

Built on the Mac (22 November).

- **New shortcuts** (Photoshop's, where it has one): **Cmd+L** opens Levels, **Cmd+M** Curves, **Cmd+B** Colour balance, **Cmd+U** Saturation and vibrance, **Cmd+Alt+Shift+B** Black-and-white. Each unfolds its panel and scrolls the right-hand column to it. On a black-and-white scan the colour ones do nothing. On the PC it's Ctrl instead of Cmd. The full list of shortcuts is in the technical handover, under *Keyboard shortcuts*.
- **The top bar always stays on one line**, whatever the window size. A long file name is shortened with "…" (the whole name shows when you hover over it).
- **Messages fold into one badge**, such as "⚠ 2 notices". Hover to read them, or click for a list.
- **The "No colour profile in this file…" message is gone**, as you asked. The messages about raw scans stay.
- **Versions are one drop-down.** *New version…*, *Rename…* and *Delete…* are now at the bottom of the versions list, not separate buttons. A long version name is shortened with "…".
- **Export news is shorter.** While exporting: a small progress bar and *Cancel*. Afterwards: one small "Exported ▾" (or "Export failed ▾"); click it for the details, *Show in folder* and *Close*. If it asks "Replace it?", the question and its buttons stay in the bar.
- **The Save settings and Save curves windows** let you type the name straight away, without clicking the box first.

**Checked by Billy's code checker, then re-checked twice.** The first check found that at the normal window size the buttons on the left (Undo, Redo, the zoom figure) were being cut off, because the right-hand end of the bar had too much in it. That's why the version buttons went into the drop-down and the export news got shorter. The re-check found that a very long version name could still push things off; fixed. The last re-check approved. All the automatic tests pass on the Mac (1001 pass, none fail, 8 skipped). Nothing about how pictures look has changed.

**Task 19: your hand check on the Mac.**
1. Open a colour scan with the window at its normal size: the top bar is one line, and every button from *Open…* to the zoom figure is whole.
2. Drag the window's edge to make it narrower and wider: the bar stays on one line, and the file name shortens with "…" (hover for the whole name). With the window not full size, make an edit: the photo doesn't jump.
3. Open the black-and-white scan with no colour profile: no "No colour profile" message.
4. Click the versions drop-down: the versions, then *New version…*, *Rename…*, *Delete…*. Make a version with a very long name: it ends in "…" and the bar's buttons stay whole.
5. Open a raw scan (or a souped one): the bar shows "⚠ 1 notice"; click it and the message is listed.
6. Export a photo: "Exported ▾" appears; click it for *Show in folder* and *Close*.
7. On a colour scan, try **Cmd+L**, **Cmd+B**, **Cmd+U** and **Cmd+Alt+Shift+B**: each opens its panel. Then **Cmd+M**: does it open Curves, or does the Mac shrink the window to the Dock? (This one only a real Mac can tell.)
8. *Settings ▾ → Save settings…*: type a name straight away, without clicking the box.

**Checked on the Mac (22 November):** **all eight pass.** The bar looks a lot cleaner, and Cmd+M opens Curves, not the Mac's Minimize. Your idea from the check: pressing Cmd+M again could close the panel.

**Your idea, built (23 November): a second press folds the panel.** Press **Cmd+M** (or Cmd+L, B, U, Alt+Shift+B) once and the panel opens; press it again and it folds away, just like clicking its title. If the panel is open but only partly in view, the first press scrolls to it instead, so nothing vanishes that you couldn't see; the next press folds it. Holding the keys down counts as one press. Billy's code check found that holding the keys made the panel flick open and shut over and over; fixed, and the re-check approved. All the automatic tests pass on the Mac (1009 pass, none fail, 8 skipped).

**A second press folds the panel: your hand check.**
1. With Curves open and all of it in view, press **Cmd+M**: Curves folds away.
2. Press **Cmd+M** again: it unfolds and the column scrolls to it.
3. Make the window short so Curves only peeks in at the bottom. **Cmd+M** scrolls it into view (doesn't fold); **Cmd+M** again folds it.
4. Hold **Cmd+M** down for a second or two: the panel changes once, no flicker.
5. Keep **Cmd** held and tap **M** twice: it folds, then unfolds.
6. **Cmd+L**, **Cmd+B**, **Cmd+U** and **Cmd+Alt+Shift+B**: each opens on the first press and folds on the second.

**Checked on the Mac (23 November): all six pass.**

## What to do on the PC

1. **Bring the PC up to date**, once you've said this work may be sent up.
2. **Billy runs all the automatic tests.** He expects 652 to pass on Windows, with 5 skipped (one of them is the fingerprint test in step 7, until the PC's fingerprints are in; then 653 and 4). That number is worked out from the Mac's, not yet seen on the PC (a few tests are for one kind of computer only).
3. **Billy runs the export and picture checks** (the "golden" pictures and the 21 samples). Nothing about how pictures look has changed, so they should match exactly.
4. **Try it by hand, if you like.** Open any scan and press *Export…*:
   - Export to a new name: it goes straight away, as before.
   - Export to the same name again: it asks "Replace …?", and the old one is kept as `.replaced`, as before.
   - Type the scan's own name in its own folder: the window says it would overwrite your original, and nothing happens.
   - The new question: start a big export to a new name, and while it runs, export again to the same name. When the second one's turn comes, the top bar asks whether to replace the file the first one just made.
5. **The screen message on the PC, if you like.** The Windows part of the screen-profile check has only been written on the Mac, so the PC is its first real run. Billy can give the PC's screen an unusable profile for a moment: the top bar should show the message within a second, and it should go when the right profile is put back.

6. **Before you edit on the PC**, it needs this build: the stage 1 app there would show photos edited here as read-only (see the third job, point 3).

7. **Task 8: the PC's own fingerprints, first.** Billy sets aside a copy of the "before" version on the PC, takes its fingerprints (as was done on the Mac), adds them to the test, and checks that the new version matches them. Only then does he run Task 8's other checks. Until this is done, that one test is skipped on Windows (it would have nothing to compare with), so the PC's expected count is 652 passing and 5 skipped, then 653 and 4 once the fingerprints are in. Worked out from the Mac's, not yet seen.

8. **Task 9: the speed test on the laptop.** Billy runs the same test drive on the three scans (each with several tools and with Levels alone), and times exporting `BAD.tif` and the made-up 120 HDRi file with tone set. He expects 674 automatic tests to pass on Windows, with 4 skipped; that is worked out from the PC's own last count and the tests added since, not yet seen on the PC. If you like, open `BAD.tif` with `--debug` and check it opens and fits sharply as before (the Mac's screen was asleep, so this wasn't looked at there). The laptop's numbers come to you before any slider is built.

9. **The faster drag on the laptop.** Billy brings the PC up to date and runs all the automatic tests (he expects 694 to pass and 4 to be skipped; worked out, not yet seen). The screen fingerprints must match the Mac's exactly; if they don't, he stops and reports. He runs the same test drive as in step 8, once as before and once with the PC's own screen profile, and opens `BAD.tif` with `--debug` to see whether the new line says "fast display: on". The new numbers come to you.

10. **The failing test, again.** Billy brings the PC up to date, runs that one test, then all the automatic tests. He expects all 694 to pass now, with 4 skipped (or 701 and 4 if he brings it up to date after the next step's work has been sent up). If that test still fails, he stops and reports.

11. **Your choice on the laptop.** Once you've said this may be sent up, Billy brings the PC up to date and runs all the automatic tests (he expects 701 to pass and 4 to be skipped; worked out, not yet seen). Then he runs the same test drive seven times: the three scans, each with several tools and with Levels alone, and `BAD.tif` with Levels alone a second time. With Levels alone, the long strip should stay sharp all the way; if it ever goes softer then, he stops and tells you. With several tools on, the strip is right at the edge on the laptop, so it may go a little softer: if it does, he writes down how much and from when, and carries on. With Levels alone, the two colour scans should go a little softer while dragging and reach 15 updates a second or more. The numbers come to you.

12. **The histogram on the laptop.** Once you've said this may be sent up, Billy brings the PC up to date and runs all the automatic tests (he expects 716 to pass and 4 to be skipped; worked out, not yet seen), then the new histogram tests on their own, and checks that the check pictures and the 21 samples haven't changed (they shouldn't: the histogram changes nothing you see or export). Then, just to write down, he runs the test drive once on `Lots.tif` and once on `BAD.tif` and notes how fast the drag is and how long a histogram takes on the laptop.

13. **Dragging, Levels and the histogram on the laptop.** Once you've said this may be sent up, Billy brings the PC up to date and runs all the automatic tests (he expects 761 to pass and 4 to be skipped; worked out from the Mac's 765, not yet seen). The new tests alone, and the check that the check pictures haven't changed. Then he tries the eight things in the job's list by hand on `Lots.tif` and a grey scan, and writes down what he sees and whether dragging feels quick.

14. **Eyedroppers and clipped places on the laptop.** Once you've said this may be sent up, Billy brings the PC up to date and runs all the automatic tests (he expects 808 to pass and 4 to be skipped; worked out from the Mac's 812, not yet seen). Then the new tests on their own, and the check that the check pictures and the 21 samples haven't changed (they shouldn't: the marks are off unless asked for and never in exports). Then he tries it by hand on `Lots.tif` and a grey scan: the three eyedroppers (*Black*, *Grey*, *White*) on a colour scan and the two on a grey one; *Esc*; *Undo*; the Alt-drag showing red and blue marks and going when Alt or the mouse is let go; the *Clip* button; and an export with the marks showing, which must have none in the file. He writes down what he sees.

15. **The review's fixes and the curve editor on the laptop (steps 15 and 16 in the technical handover, done together).** Billy brings the PC up to date and runs all the automatic tests: he expects **850 to pass and 4 to be skipped** (worked out from the Mac's 857, not yet seen). Then the new tests on their own (including the one that presses the arrow keys in the real window, to prove they don't change photo while the curve has a point picked), and the check that the check pictures haven't changed. Then, if you like, the eight steps of "Task 13: your hand check" above, on Windows. He writes down what he sees.

16. **The typed-number fix on the laptop.** Fixed on the Mac (19 November): clicking the *Input* or *Output* box now keeps the point picked and lets you type; Tab from the curve also goes to the *Input* box now (before, it skipped to *Reset channel*, which is why Enter straightened the curve). The cause: the editor decided "nothing is picked" a split second before the box had a chance to take the click. It now decides after the boxes are drawn. Three new automatic tests click the real box with the mouse, as you would. Billy brings the PC up to date and runs all the automatic tests: he expects **853 to pass and 4 to be skipped** (worked out, not yet seen). Then, if you like, step 5 of "Task 13: your hand check" again on Windows: pick a point, click *Input*, type a number, press Enter, and the point moves; and Tab from the curve lands in *Input*.
   **Checked on the Mac (19 November): all pass.** You clicked *Input*, typed, pressed Enter and the point moved; Tab from the curve landed in *Input* and a typed number moved the point.

17. **Curves on the image on the laptop.** Billy brings the PC up to date and runs all the automatic tests: he expects **878 to pass and 4 to be skipped** (worked out from the Mac's 885, not yet seen). Then the new tests on their own, and the check that the check pictures haven't changed. Then, if you like, the eight steps of "Task 14: your hand check" above, on Windows. He writes down what he sees.

18. **Colour balance, saturation and vibrance on the laptop.** Billy brings the PC up to date and runs all the automatic tests: he expects **889 to pass and 4 to be skipped** (worked out from the Mac's 896, not yet seen). Then the new tests on their own, and the check that the check pictures haven't changed. Then, if you like, the eight steps of "Task 15: your hand check" above, on Windows. He writes down what he sees.

19. **Black-and-white and toning on the laptop.** Billy brings the PC up to date and runs all the automatic tests: he expects **903 to pass and 4 to be skipped** (worked out from the Mac's 910, not yet seen). Then the new tests on their own, and the check that the check pictures haven't changed. Then, if you like, the eight steps of "Task 16: your hand check" above, on Windows, on a colour and a black-and-white scan. He writes down what he sees.

20. **Before and after on the laptop.** Billy brings the PC up to date and runs all the automatic tests: he expects **933 to pass and 4 to be skipped** (worked out from the Mac's 940, not yet seen). Then the new tests on their own, and the check that the check pictures haven't changed. Then, if you like, the eight steps of "Task 17: your hand check" above, on Windows, noting what "edits drawn" says while you drag a slider in the split view. He writes down what he sees.

21. **Saved settings on the laptop.** Billy brings the PC up to date and runs all the automatic tests: he expects **975 to pass and 4 to be skipped** (worked out from the Mac's 983, not yet seen). Then the new tests on their own. Then copy `Test 1.json` and `Curve A.json` from the Mac's Documents → PhotoEditor → Presets into the same folder on the PC, and do steps 3 to 7 of "Task 18: your hand check" with them. He writes down what he sees.
   **Done on the PC (21 November), all but the hand check.** All the automatic tests: **976 pass, none fail, 4 are skipped** (the expected 975, plus the new test for the jump fix). The new tests on their own all pass. One part of the bad-files test was left out, as designed: this PC isn't set up to make file links (Windows' Developer Mode is off). The check pictures and the 21 samples haven't changed. **The hand check (22 November): steps 3 to 7 all pass on the PC**, with your `Test 1` and `TestC` from the Mac (`TestC` holds only curves, so it stood in for `Curve A`). Billy drove the app on copies of the scans and checked each step on screen and in the saved edits:
   - **3.** `Test 1` on a colour scan: black-and-white, warm toning and the curve appear; one *Undo* takes them all back.
   - **4.** *Copy from previous photo…* names the right photo; with only Levels ticked, only Levels changes; one *Undo* back.
   - **5.** Curves *Presets → TestC* changes only the curve.
   - **6.** On the black-and-white scan, `Test 1` brings in the curve and the toning and leaves the black-and-white mix out. The step's wording says "Levels and Curves only", but toning is one of the things that fits a grey scan, so this is right. A colour-only set (`PC colour only`, saved on the PC for this check and now in the PC's Presets folder) is greyed out there.
   - **7.** With *Save settings…* open, → doesn't change photo, *Esc* closes it, and clicking another photo in the strip closes it.
   - **Seen on the way, for the nineteenth job:** with the window full size or at 1700 pixels wide, the black-and-white scan's "No colour profile" message squashes the bar until it fills the window; at 1300 pixels wide, on a colour scan, the version buttons stack in a column and the bar takes about a quarter of the window. In the *Save settings* window you have to click the name box before typing.

22. **Shortcuts and the top bar on the laptop.** Billy brings the PC up to date and runs all the automatic tests: he expects **993 to pass and 4 to be skipped** (worked out from the Mac's 1001, not yet seen). Then the new tests on their own. Then, if you like, the steps of "Task 19: your hand check" on Windows (Ctrl instead of Cmd), with the window full size, at 1700 and at 1300 pixels wide, on the black-and-white HP5 scan and a colour scan: the bar must stay on one line each time.

**Done on the PC (22 November), with the hand check.**
- **All the automatic tests:** 993 pass, none fail, 4 are skipped, exactly as expected. The new tests on their own all pass too.
- **Billy did the hand check himself**, on copies of the HP5 scan, `Few.tif`, a raw scan and a souped scan. **The top bar stayed on one line at every size tried**, from full size down to 1300 pixels wide.
  - The laptop's screen is set to 150 %, so a 1300-pixel window is small as far as the editor is concerned. At that size *Redo*, the zoom figure and the file name are cut off on purpose, to keep *Export…* in reach. From 1450 pixels up every button is whole.
  - Long names end in "…", both the file name and a long version name.
  - An edit with the window not full size: the photo didn't move at all.
  - The black-and-white scan has no "No colour profile" message.
  - The raw scan shows "⚠ 1 notice", and clicking it lists the message.
  - Exporting shows "Exported ▾", with *Show in folder* and *Close*.
  - Ctrl+L, Ctrl+M, Ctrl+B, Ctrl+U and Ctrl+Alt+Shift+B each open their panel. On the black-and-white scan the colour ones do nothing.
  - In *Save settings…* you can type the name straight away.
- **One small fault, from the first stage, not this job:** in the *New version* and *Rename* windows, pressing Enter doesn't make the version. You have to click *Make it* (or *Rename*). The cause is found, and the fix is small.
- **Fixed the same day, as you asked:** Enter now makes or renames the version. Two new automatic tests check it (995 pass on the PC), and Billy tried it in the app, with a long name too.

23. **A second press folds the panel, on the laptop.** Billy brings the PC up to date and runs all the automatic tests: he expects **1001 to pass and 4 to be skipped** (worked out, not yet seen). Then, if you like, the six steps of "A second press folds the panel: your hand check" with Ctrl instead of Cmd. Steps 4 and 5 (holding the keys, and tapping M with Ctrl held) matter most, because Windows sends key presses its own way.
24. **The stage 2 checks and speed on the laptop** (Task 20). After 23, Billy runs every check (the tests, the check pictures, the 21 samples) and measures the laptop against its targets: a tone slider at least 15 updates a second (with and without the split view), a 35 mm scan sharp in under 2 seconds and the largest scan in under 6, panning and zooming at 30 frames a second or more, a toned 120 export in under 30 seconds, and memory under 2.5 GB with the largest scan, the histogram and the split view showing. Anything missed is written down for your decision at the end of the stage, not hidden.
25. **Curves against Photoshop on the laptop.** Billy repeats the Mac's check (the same curves on the same photo in both programs, every pixel compared) with the small program kept in the project. Then your look by eye: the same Levels and Curves numbers typed into both programs, side by side at 100 %.
26. **The PC's own review of stage 2.** Billy runs every check once more on the laptop and writes the PC's stage review, as for stage 1: does stage 2 do what the design says it should, on Windows, and does anything differ from the Mac's review? The outside review runs at the same time.
   **Done on the PC (25 November):** all 1010 automatic tests pass, the check pictures and the 21 samples match, and the near-black check is exactly as in stage 1 and on the Mac. On the PC, stage 2 does what the design asked. One test (a folder remembering the last film chosen) failed once in the first run and passed 53 times after; the cause isn't found and nothing was changed. The review: `docs/Reviews/2026-11-25-pc-stage-2-review-PLAIN.md`. Still before merging: your open-to-export run on the PC (or a note), and the stage 1 spare review offered again or carried to stage 3.
27. **The outside review's fixes on the laptop** (26 November). The outside review gave 8/10 and asked for four fixes before the merge. Two were already done after the Mac's review. Billy fixed the other two on the Mac: a failed settings save can no longer empty another file, and the Curves black and white eyedroppers now hit pure black and pure white. On the laptop, Billy runs every check again (expected: 1016 tests pass). One of the fixes relies on Windows letting the app move a file it still has open, so this run is what proves it on Windows. In plain English: `docs/Reviews/2026-11-26-response-to-stage-2-acceptance-review-PLAIN.md`.
    **Done on the laptop (26 November): everything passes.** 1016 tests passed, none failed, exactly as expected. Windows does let the app move a settings file it still has open, so the fix works there too. The check pictures and all 21 sample scans come out exactly as before. One tiny change was needed first: a line in the reviewer's test file was only used on the Mac, and Windows' tidiness check refused it. It is now marked as Mac-and-Linux only, and no test changed. The film-memory test that failed once last time passed.

   **Also settled (26 November):** your own run on the PC passed. The "spare review" of two stage 1 jobs (colour, and loading scans) turned out to be done already: the outside reviewer covered both in round 5 (13 November) and found two problems there, both fixed at the time. The note saying it was still owed was never ticked off and got copied forward. It's now closed; nothing carries into stage 3. The outside reviewer has since checked the fixes on the Mac (9/10, see "Still to come"). Left before the merge: this step, its results back to the reviewer, and the loose ends listed under "Still to come". Billy writes down the version tested and the actual numbers, and keeps an eye on the "remembered film" test.
28. **Today's loose-ends fixes on the laptop** (after step 27 is done and Billy has joined today's work to it). Billy runs every check again (expected: 1059 tests pass), with a close eye on the parts written for Windows that only the PC can try: the new preview store, the scan-swap test, and saves while Windows holds a file. Then four quick checks in the editor (the export warning goes when you change the name; a scan copied in appears in the strip; *Save as preset* greys while saving; the eyedropper after a turn), and the PC half of the Google Drive round trip.
    **Done on the laptop (26 November), except the Google Drive round trip.** All 1059 tests passed, none failed, exactly as expected, and the new Windows-only parts built and worked first time. The check pictures and all 21 sample scans come out exactly as before. By hand, in the editor: the "would overwrite your original" line now goes as soon as you change the name; a scan copied into the folder showed up in the strip within about 4 seconds; *Save as preset* saved at once (too fast on this PC to see it greyed); and the eyedropper on a turned, zoomed-out test picture picked what the screen shows under the pointer. One thing noted for the reviewer, not changed: on Windows the preview store doesn't refuse a "hard link" (a second name for the same file), as the code already says.
    **Google Drive round trip, the laptop's half (26 November): passes.** The three scans you sent opened on the laptop with every edit, and no warnings. Billy then changed one thing for the return trip: on `120 black and white.tif`, the Levels middle number went from 1.20 to **1.50** (the picture is a little lighter). Send the folder back the same way; the Mac should show 1.50.
    **Speed, measured on the laptop (26 November; nothing changed yet).** Two things make the slider drag slow. Each pixel does about 17 slow, very precise sums, two-thirds of the time; saturation and vibrance are half of it on their own. At first it looked as if some of the laptop's cores sat idle, but that was wrong: the editor already shares the picture out in thin bands, and all 6 of the laptop's real cores are busy. Each change while you drag takes 4 screen frames to show, sometimes 5; to reach 15 a second it has to be 4 every time, so each pixel has to take less work. The way to do that: make saturation and vibrance use quicker sums within the accuracy rules (the picture can change very slightly, the same on screen and in exports). Details: the results file, "Speed: where the time goes".
    **Speed, done on the laptop (26 November): 18.6 a second, above the target of 15.** Saturation and vibrance now use the editor's quick lookup tables instead of the very precise sums. Dragging a slider with five tools on `Lots.tif` went from 13.6 to 18.6 changes a second (each change now shows in 3 screen frames instead of 4); `BAD.tif` went from 18.6 to 28.4. The picture moves by less than one step in 65,535: all the check pictures and sample scans still pass, and the screen and your exports still match each other. Checked in the real window too: `Lots.tif` now keeps up with the mouse (36 to 41 changes a second, was 28 to 33), and `BAD.tif` now shows every change at full sharpness while you drag (25 to 30 a second; before it showed them slightly soft). **On the Mac (27 November):** every check passes; the five-tool drag on `Lots.tif` went from 18.2 to 18.8 a second, `BAD.tif` from 22.4 to 24.0. The Mac's own target is 30, so it is still short there.
    **Your two ideas, built (26 November).** A panel's title now lights up and the pointer turns into a hand when you're over it, so it's clear a click folds the panel. And on the Master view, changes made to the red, green and blue channels now show faintly: in Levels as small coloured lines under the histogram where a colour channel's points have moved, and in Curves as faint coloured curves behind the master one. So after an eyedropper you can see at once that it did something. Checked in the editor on the laptop. **You checked them on the Mac too (27 November), with the new panel names: all pass.**
    **Panel name (26 November):** "Saturation and vibrance" is now **"Saturation & Vibrance"**, in the panel and in the *Save settings* / *Apply settings* lists. **A note for later:** the other panels are still written "Colour balance", "Black-and-white", "Film setup"; if you'd like them in the same style ("Colour Balance", "Black & White", …), just say, now or in the next stage.
    **Panel name (27 November):** "Black-and-white" is now **"Black & White"**, in the panel; in the *Save settings* / *Apply settings* lists it reads **"Black & White and Toning"**. Left as it was: the film type "Black-and-white negative" in Film setup, and ordinary sentences like "Turn on black-and-white to tone". And at your say-so the same day, "Colour balance" is now **"Colour Balance"** (in the panel and the settings lists) and "Film setup" is now **"Film Setup"**, so all the panel names match.
29. **The panel names, the Mac's speed change and the preset fix on the laptop** (nothing by hand). Billy pulls the latest work (it must include the export-preset fix of 27 November, and he notes which version he ran, because the outside reviewer wants this check on the final code) and runs every check (expected: 1065 tests pass; the fix's test only runs on the Mac), then times the slider drag on `Lots.tif` and `BAD.tif` again, to see what the Mac's speed change does on the laptop (it was 18.6 and 28.4).

**Done on the PC (23 and 24 November): both.**
- **All the automatic tests:** 1001 pass, none fail, 4 are skipped, exactly as expected. The check pictures are unchanged and all 21 samples pass.
- **A second press folds the panel: all six steps pass on Windows**, with Billy driving the editor. Holding Ctrl+M for two seconds changed the panel once, with no flicker; with Ctrl held, tapping M twice folded it and then opened it again. Ctrl+L, Ctrl+B, Ctrl+U and Ctrl+Alt+Shift+B each open on the first press and fold on the second.
- **Speed in the editor: every target met.**
  - Dragging a tone slider with five tools on: 28 to 41 updates a second on the colour scans, with or without the split view (target 15). The long strip: 42 to 44.
  - Opening: the 35 mm scan sharp in about a quarter of a second (target 2), the big 120 test scan in under a second (target 6).
  - Panning and zooming: 60 frames a second (target 30).
  - Memory: at most 725 MB with the big scan, the histogram and the split view showing (target under 2.5 GB).
  - Exporting a toned 120 scan: 9 to 12 seconds (target 30).
- **One miss, in the speed test program only:** it draws a bigger picture than the editor's window does, and with five tools on the 35 mm colour scan it makes 13.6 updates a second against 15, the same as at the eleventh job.
- **Your decision (24 November), after trying it yourself:** keep the target at 15 and accept this shortfall for stage 2. Faster tone maths is the fix when speed work comes.

**Done on the Mac (24 November): the speed in the editor's own window, with and without the split view.** Billy drove the editor with a synthetic mouse on the Mac's own screen. The Mac's target is 30 updates a second.
- **The split view costs nothing:** every figure is the same with it on or off.
- **With five tools on:** the 120 colour scan draws 30 to 31 updates a second, just at the target; the 35 mm colour scan draws 23 to 24, short of it. That is the same shortfall you accepted for stage 2.
- **The long black-and-white strip:** 60 to 61.
- No update was drawn with a part missing, and the window kept up at 120 frames a second.
- **Opening:** the 35 mm scan sharp in 2.4 seconds the first time after starting the editor, the 120 scan in 1.1 seconds, the strip in a quarter of a second.

**Done on the Mac (24 November): Curves against Photoshop, by number.** Billy put the same curves on `Lots.tif` in the editor and in Photoshop, on exactly the same starting picture, and compared every pixel.
- **They match:** about two hundredths of one brightness step (out of 255) apart on average, and never more than a twentieth of a step. That includes a steep curve that bends past its points, so the shape between the points is the same too.
- **Same order as Photoshop:** each colour's curve first, then the overall curve. The other way round they'd be up to 10 steps apart.
- With Levels already matched on the PC, both tools now work the way Photoshop's do.
- The small program that made this check is kept with the project, so anyone can repeat it.
- **Still to do:** your look by eye at 100 % (the editor and Photoshop side by side), and the same check on the PC.

**Done on the PC (24 November): Curves against Photoshop, by number.** Billy ran the same check with Photoshop on the laptop, driving it from the command line.
- **The same result as the Mac, to the last figure:** two hundredths of a step apart on average, never more than a twentieth; the other order up to 10 steps away.
- **One small fix:** the check program wrote the folder's name in a Windows-only form that Photoshop couldn't open. It now writes it plainly.
- **Your look by eye on the PC: passes** (24 November). The same Levels and Curves numbers in the editor and in Photoshop, side by side at 100 %, looked the same.
- **Your look by eye on the Mac: passes** (25 November). Billy put the same numbers into both programs for you; you read them back in each and compared the two side by side at 100 %. They looked the same.
- **So this check is done on both computers.**

**Your acceptance of stage 2: given** (25 November). Next: the stage reviews and the outside review.

**Fixed (25 November, on the Mac): the faults the Mac's stage review found.** You said fix them all. Each fault got a test that failed first, and the test passes now.
- **A number typed for one curve point no longer lands on another.** Say you typed a number into *Output* and then clicked a different point without pressing Enter. The number used to go to the point you clicked. Now it is just dropped.
- **Esc in a number box only cancels the number.** It no longer puts the eyedropper down as well. A second Esc still puts it down.
- **Switching Levels off only puts down Levels' own eyedropper.** It used to put down a Curves eyedropper too.
- **Saved settings can't freeze the menu.** If something odd, such as a special system file, sits in the Presets folder, the editor now refuses it straight away instead of waiting for ever.
- **"Copy from previous photo" now means the last photo whose colours or brightness you changed today, as the design says.** A photo you only looked at, or only turned or cropped, doesn't count. Adding or switching versions afterwards doesn't lose it.
- **One sentence in the notes was wrong and is corrected.** It said the Curves eyedroppers round their numbers the same way as Levels'. They don't, and the difference is far too small to see.
- **Tidied:** a few old lines in the notes; the four speed misses are now all named; and a note that a refused preset save can leave an empty hidden file in the Presets folder. That's harmless and can be deleted by hand.

**Done on the PC (18 November): everything but the hand checks.**
- **All the automatic tests:** 850 pass, none fail, 4 are skipped, exactly as expected.
- **One small fix was needed first.** The tidiness check failed on Windows only: one of the reviewer's new test files holds only Mac tests (they use a kind of file Windows doesn't have), so on Windows its opening lines went unused, and the check counts that as an error. The file is now marked Mac-only as a whole. Nothing changes on the Mac.
- **The new tests on their own all pass**, including the one that presses the arrow keys in the real window.
- **Pictures:** the check pictures and the 21 samples haven't changed.
- **The checks by hand (later the same evening, Billy driving the app on copies of the scans): seven of the eight curve editor steps work on Windows; one doesn't.**
  - **Works:** adding points and dragging them (the picture follows while you drag); one *Undo* for a click-and-drag, two for a click then a separate drag; dragging a middle point off the square removes it, while an end point just stops at the edge; the arrow keys (and Shift for bigger steps), *Delete* and *Backspace* work on the picked point and never change photo, and with nothing picked the arrows change photo again; + and − move along the points; no more than 16 points; each colour has its own curve; the graph behind follows *Levels* but not the curve; a black-and-white scan offers Master only; the curves are still there after closing and reopening.
  - **Doesn't work: typing a number.** Clicking the *Input* (or *Output*) box makes the picked point let go, so the boxes disappear and what you type goes nowhere. It's the editor's fault, not Windows': Billy made it happen in the automatic test setup too. The existing test missed it because it puts the keyboard on the box directly instead of clicking it. It's for Billy on the Mac to fix. [Since fixed on the Mac (19 November); step 16 below checks it on the PC.]
  - **The Esc check from the review:** *Black*, a click on the photo, then *Esc* straight away, four times: each time the change was made and the eyedropper went down. Never the change after the button was out.
  - **Small things seen:** if another window takes the keyboard and you come back, the picked point is no longer picked (by design). Once, on the grey scan, a click-and-drag added a point without moving it; it didn't happen again.

**Done on the PC (21 November): steps 16 to 20 above, all of it, hand checks included. Everything passes.**
- **All the automatic tests:** 933 pass, none fail, 4 are skipped, exactly as expected. No fix was needed on Windows this time. The new tests on their own all pass, and the check pictures and the 21 samples haven't changed.
- **Checked by hand in the window** (Billy driving the app on copies of the scans, reading screenshots and measuring the colours on screen):
  - **Typing a number into Curves now works on Windows.** Clicking *Output*, typing 150 and Enter moved the point; the same in *Input*; Tab from the curve lands in *Input*.
  - **Curves on the photo: all eight steps pass.** The yellow marker follows the mouse. *On image* adds a point, drags it up and down without sliding sideways, and one *Undo* takes it back. **The arrow keys after letting go nudge the point and don't change photo** (the thing that went wrong on the Mac at first). *Esc* stops the drag. *Black* made the darkest spot exactly black and *White* the brightest nearly white; *Grey* made the teal sky a plain grey. The buttons pop each other up as they should, and the grey scan has only *Black* and *White*.
  - **Colour balance, saturation and vibrance: all eight pass.** The panels are in the right order; sliders move only by their handle; a double-click resets one slider; 150 stops at 100; one *Undo* per drag; the ticks and *Reset* work; the grey scan has neither panel.
  - **Black-and-white and toning: all eight pass.** *Red filter* darkened the blue sky with the total still 100 %; the total turns orange away from 100; *Sepia*, *Selenium* and *Cyanotype blue* tint the photo warm, magenta and blue; with *Split*, the shadow colour changed only the dark parts; switching black-and-white off gives the colour photo back exactly, and on again keeps the toning. On the grey scan toning works straight away.
  - **Before and after: all eight pass.** Holding `\` shows "before" straight away every time; Shift+`\` and the *Before | After* button open the split; the divider stops short of the edges; while dragging a slider in the split only the right side changes, and the laptop drew **23 edits a second** doing it; zoom and pan keep both sides lined up; the eyedroppers do nothing on the left; and `\` never got stuck on "before".
  - **Small things seen:** with the divider pushed to the far left, the *Before* label is cut off at the edge. The grey scan's long "No colour profile" message still pushes *Export…* onto a second line of the top bar (already on the list for the nineteenth job).


**Done on the PC (17 November, steps 10 to 14 together, with the test watcher switched off):**
- **The test that failed only on the PC now passes.** The Mac's fix works on Windows too.
- **All the automatic tests:** 808 pass, none fail, 4 are skipped, exactly as expected. The new tests on their own all pass too, and the check pictures and the 21 samples haven't changed.
- **Speed on the laptop (target 15 updates a second):** with Levels alone, `Lots.tif` makes 28 a second and `BAD.tif` 32; the long strip stays sharp all the way, at 42 a second with several tools on and 57 with Levels alone. With several tools on, `BAD.tif` makes 18 a second (past the target) and `Lots.tif` 13.4 (still short, the same as before). A histogram takes between 0.1 and 2.2 seconds and never holds up the picture.
- **Tried by hand in the window (the same evening): everything worked.** Billy drove the app himself on copies of `Lots.tif` and the long strip, and checked each thing from screenshots:
  - **Levels:** the picture changes while you drag a handle, not just after. The histogram goes pale while you drag and comes back at full strength as soon as you let go. Black and white can't cross (they stop 2 steps apart). One *Undo* takes back a whole drag; Ctrl+Z while still holding a handle takes it back and the handle then stays put. The tick switches Levels off and on; *Reset* puts it all back. Clicking a handle without moving it does nothing, and a typed number counts once, when you press Enter. Zooming, panning and resizing the window leave the histogram alone.
  - **The eyedroppers:** *Black* and *White* set the black and white points from the spot you click, and one *Undo* takes it back. *Grey* on a cloud made that spot neutral and took the colour cast away; on a pure black edge it changed nothing and said "Pick a mid-tone for the grey point". Esc, pressing the button again, *Undo*, switching Levels off and opening another photo all put the eyedropper down. On the black-and-white strip only *Black* and *White* are offered.
  - **The clipped places:** holding Alt while dragging the black or white handle shows red (blown highlights) and blue (blocked shadows); they go when you let go of Alt or of the mouse; the middle handle never shows them. *Clip* shows the same marks and stays on when you change photo (it starts off again when the app is reopened). An export made with the marks showing has none in the file.
  - **For you to look at:** once the black or white handle has moved, the graph above the handles no longer lines up with them, because it shows the picture after Levels (in Photoshop it shows the picture before). Say whether you'd like that changed. **You chose Photoshop's way, and it's done** (see "Made on the PC" below).
  - **Small things seen on the way:** you can pan the photo right off the screen; the top bar puts *Export…* on a second line when the window is narrower or a long message shows; clicking just outside the picture with an eyedropper does nothing. Billy has noted these for the Mac.
  - **How quick the drag feels** can't be judged by a script; the speed figures above are the measure.

**Done on the PC (17 November, later): the milestone check, the PC's part.**
- **All the automatic tests:** 812 pass, none fail, 4 are skipped, as before.
- **Levels against Photoshop: they match.** The plan asked you to compare by eye; Billy compared by number instead. He put the same Levels settings (on the overall picture, on red and on blue) on `Lots.tif` in the editor and in Photoshop, on exactly the same starting picture, and compared every pixel. They differ by about a hundredth of one brightness step (out of 255) on average, and never by a whole step. Applied in the other order (the overall setting first, then the colours) they'd be up to 28 steps apart, so this also shows the editor applies them in the same order as Photoshop: each colour first, then the overall setting.
- **The speed in the window itself** (you let Billy take over the screen): dragging the Levels middle handle non-stop, the picture updated **28 to 29 times a second on `Lots.tif` and 32 to 39 on `BAD.tif`**, staying fully sharp throughout. The target is 15. One *Undo* put the handle back each time.
- **Seen on the way:** Photoshop warns that this PC is low on room (about 40 GB free; it likes 100 GB). The editor's build folder takes 31 GB of that and can be cleared if room is needed; it is rebuilt when next needed.
- **Your own checks on the PC: all passed.** You dragged the Levels handles, undid a drag in one go, used the three eyedroppers and Esc, the Alt-drag marks and the *Clip* button, exported, and closed and reopened the photo with your Levels kept.
- **Still to do on the Mac:** the same milestone check there.

**Done on the PC (15 November):**
- **The automatic tests:** with the PC's fingerprints in, all 665 pass and 4 are skipped, as expected. One test (about a square that keeps failing while you drag) sometimes fails when all the tests run at once on the busy laptop, and always passes on its own. It looks like the test's timing, not the app; it's for Billy on the Mac to make sturdier.
- **Pictures:** the 21 samples are untouched, and every check picture, the two new tone ones included, matches the Mac exactly.
- **Fingerprints (step 7):** the PC's 30 "before" fingerprints turned out identical to the Mac's, and the new version matches them. Tone changes nothing you already do on the PC either.
- **Speed (step 8):** on the laptop, dragging gives about **5 updates a second with several tools** on the colour scans, **8 with Levels alone**, and **12 on the long strip**. The target is 15, so it's missed, as on the Mac. Toned exports take 10 seconds (`BAD.tif`) and 9 (the made-up 120), well under 30.
- **In the app:** `BAD.tif` opens and goes sharp in about a second, as before.
- **The export questions by hand (step 4):** all as described. A new name exports at once; the same name asks "Replace …?" and keeps the old file as `.replaced`; the scan's own name is refused with "That would overwrite your original scan" and the scan isn't touched. The new question, "A file called … appeared before the export started. Replace it?", appears; *Replace* keeps the first file as `.replaced`, *Cancel* leaves it alone, and opening another photo instead says it "wasn't exported: the photo was closed before you answered." Two small things seen: the "would overwrite" line stays after you change the name until you press Export again, and a scan added to the open folder didn't show up in the thumbnail strip.
- **The screen-profile message (step 5):** tried. Billy set the PC's screen to Windows' own greyscale profile and opened a scan. The photo drew normally in standard sRGB (the safe result), but the warning didn't appear. That's because Windows won't hand a greyscale screen profile to the app at all: it answers "not found", so the app is told there's no profile and, as designed, says nothing. The other way to test it (a profile file renamed away) needs administrator rights on the PC, so it wasn't tried. Your colour settings were put back exactly as they were. It's for Billy on the Mac to decide whether the Windows side needs more.

**Done on the PC (16 November):**
- **The automatic tests:** 693 pass, 4 are skipped, and 1 fails (694 were expected to pass). The failing one checks that the fast screen drawing gives exactly the same numbers on every computer, using two made-up screen profiles; on the PC it gives different numbers from the Mac. But the check that counts, the screen fingerprints, matches the Mac's exactly, so the drawing itself is the same on both. The likely cause is how those made-up profiles come out on Windows; it's for Billy on the Mac to look into. The test was left as it is.
- **Pictures:** all the check pictures match the Mac exactly, and the 21 samples are untouched.
- **Speed:** much faster than before on the laptop. Updates a second while dragging, target 15:
  - `Lots.tif`: **about 14 with several tools** and **10 with Levels alone**. Missed.
  - `BAD.tif`: **19 with several tools** (met) and **14 with Levels alone** (just missed).
  - The long strip: **30 to 59**. Met.
  
  Before this work the laptop managed 5, 8 and 12. With several tools, the colour scans get their speed by showing a slightly coarser picture while you drag; with Levels alone they don't, which is why those are slower. Using the PC's own screen profile made no real difference.
- **In the app:** `BAD.tif` opens and is sharp in about a second, and the new line says "fast display: on", so the laptop's screen gets the fast path.

**The failing test, looked into on the Mac (17 November).** It was the test, not the editor. To check the darkest shades, the test made its own list of 300 tiny brightness values using a shortcut for "multiply 1.07 by itself so many times". Windows works that shortcut out slightly differently from the Mac, so 106 of the 300 values came out a hair different on the PC, and so did the answers. Billy proved it: when the Mac makes those values the Windows way, it gives exactly the number the PC got. So the drawing itself gives exactly the same numbers on both computers. The test now makes its values by plain multiplication, which comes out the same everywhere and gives the Mac's values exactly, so nothing else changed. The PC should now pass all 694 (step 10).

## Still to come in stage 2

**Stage 2 is approved (28 November).** The outside reviewer checked the fix and said yes: **9 out of 10, approved to join the main version, nothing left to do first.** It stays at 9 only because the Mac is just under 30 on `Lots.tif`, which was already accepted. Two small follow-ups, neither needed for the merge: make one old test wait properly (the one that failed once on the laptop; the editor itself was fine), and the Mac speed work the reviewer's letter suggests. **Joined into the main version on 28 November**, after every check passed again on the Mac. The laptop just needs to switch to the main version and pull; nothing to rerun. Reports: `docs/Reviews/PhotoEditor-stage-2-fin1-closure-verification-PLAIN.md`.

**The edits files are now hidden (28 November, your choice).** You didn't like seeing a `.pedit` file next to every scan, so the editor now marks them hidden, with the computer's own "hidden" setting. Explorer and Finder show only your scans. The files are still there with the same names, so a folder you copy still carries its edits. If a copy loses the "hidden" mark (the Google Drive website's zip can), the editor hides them again as soon as it looks at the folder. **Done on the PC:** every check passes (1,075 tests), and in the real app both the old and the newly saved edits files disappeared from view while the scans stayed. **Still to do:** the same run on the Mac, then one Google Drive round trip through the website, to make sure Drive copies hidden files. Then it joins the main version when you say so. **Done on the Mac (28 November):** every check passes (1,092 tests); in the real app the old edits files in a test folder on the Desktop vanished within a few seconds and the scans stayed. Your look in Finder passed. The Google Drive trip from the PC to the Mac passed: the edits files came through, the Mac showed your edits, and hid the files again. **Joined into the main version (28 November)**, after every check passed again on the Mac. On the laptop: switch to the main version and pull; nothing to rerun.

**Tidied up after joining (28 November).** The old test now waits properly (passed 20 times in a row; every check passes again on the Mac). The Mac speed work moves to stage 3 as its first named job; the Mac being just under 30 stays accepted. A small stage 1 test program is now kept with the rest. The laptop only needs to switch to the main version and pull. **For stage 3, you're bringing new scans:** the same frame scanned as 8-bit SilverFast and as HDRi RAW, a black-and-white 16-bit HDR RAW, a "souped" RAW, and a cross-processed scan (any kind for now). Copy them to both machines by hand.

**Where it stands (27 November).** Everything on the list is done except: (1) ~~the Mac speed~~ done (29 and 35 a second); (2) ~~the Mac half of the Google Drive round trip~~ **done (28 November): you opened the three scans on the Mac; `120 black and white.tif` showed 1.50 in Levels with its other edits, and no warnings on any of them. The round trip passes both ways;** you'll do it next time you're at the PC. (The reviewer also asked about a folder copied before Drive has finished. That can't happen the way you work: you use the Drive website, which gives you the whole folder as one zip or nothing, so it doesn't apply, and we've told the reviewer why); (3) ~~the laptop to pull the latest, run the checks and time the speed~~ **done (27 November):** all 1065 tests pass, as expected, and the check pictures are unchanged. The speed on the laptop is the same as before (18.6 a second on `Lots.tif`, 28.4 on `BAD.tif`): the 64-at-a-time change makes the sums a fifth quicker here, but not quite enough for each change to show one screen frame sooner; (3a) **faster still, tried the same day (your "try it"):** the editor now does its own power sums, eight at a time, instead of asking Windows or macOS for each one. On the laptop, dragging with five tools on `Lots.tif` went from **18.6 to about 26 to 27 changes a second** (each change now shows in 2 screen frames instead of 3), and the histogram keeps up a little faster too. Pictures change by less than the tests notice (the check pictures are the same as before), and the Mac and the PC now give exactly the same answers for these sums. It is kept apart (a branch called `stage-2-faster-powers`) so the version the reviewer pinned stays as it was. **Mac run done (28 November):** all 1089 tests pass and the check pictures are unchanged. On the Mac it makes no difference to dragging (still about 29 a second on `Lots.tif`, 35 on `BAD.tif`), because macOS's own sums were already that quick; the histogram is about a quarter quicker. So the gain is the laptop's. **You said yes (28 November), but the final review found a problem:** in one rare setup (a pixel exactly on the Levels black point, with a very strong master gamma) it could turn a black pixel slightly red. You chose to take it out again, so the picture code is back to what the reviewer had already passed, plus the reviewer's two new tests. Mac: all 1084 tests pass, pictures unchanged. ~~Next: the laptop pulls and runs its checks~~ **Laptop done (28 November): all 1067 tests pass, as expected, the reviewer's two new tests pass, the check pictures are unchanged, and the speed is back to before (18.8 a second on `Lots.tif`, 28.2 on `BAD.tif`; target 15).** (One old test from stage 1 failed once on the first run, then passed 20 times in a row and in the full rerun, so it was a one-off.) Next: the results go back to the reviewer; (4) ~~a pack for the outside reviewer~~ **reviewed (27 November): 9/10, accept with conditions.** The last four conditions are closed for Windows too, and your PC run and the stage 1 spare review are settled. One new fault: if a certain kind of special system file (a "pipe") sat in the export presets folder with a `.json` name, the preset list waited for it for ever, and a later *Save as preset* stuck at "Saving…". Your photos were never at risk. **Fixed the same day:** the editor now opens a preset without waiting and skips anything that isn't an ordinary file, like the settings presets already did. The reviewer's own test failed before and passes now. Reports: `docs/Reviews/PhotoEditor-stage-2-loose-ends-review-PLAIN.md` and our answer, `docs/Reviews/2026-11-27-response-to-stage-2-loose-ends-review-PLAIN.md`; then the laptop's and the Drive results go back to the reviewer; then (5) joining stage 2 into the main version, when you say so.

- **The outside reviewer has checked the fixes (26 November): 9/10 for the Mac, up from 8.** All four problems are confirmed fixed on the Mac, and nothing new was found. The reviewer's own run passed all 1029 tests, including your 21 scans, and the check pictures are unchanged. The last thing the reviewer is waiting for is tonight's PC check (step 28). Reports: `docs/Reviews/PhotoEditor-stage-2-acceptance-fixes-verification-PLAIN.md`, and the review it follows, `PhotoEditor-stage-2-acceptance-review-PLAIN.md`.
- **Loose ends: finished in stage 2, not passed on to stage 3** (your choice, 26 November). You'll get the hand checks together at the end.
  - Speed: the laptop draws about 13.6 times a second against 15, the Mac about 18 against 30. First Billy measures where the time goes, changing nothing. **Laptop done (26 November): 18.6, over its 15.** **Mac done too (27 November): 29 a second on `Lots.tif` (was 18.8), 35 on `BAD.tif` (was 24).** The editor now works through the picture 64 pixels at a time, a step at a time, so the computer can overlap its work. Every pixel comes out exactly as before, so your exports don't change. `Lots.tif` is a hair under the Mac's 30; `BAD.tif` is over. **Laptop measured (27 November):** unchanged at 18.6 and 28.4; the sums are a fifth quicker, but each change still takes the same number of screen frames. **Then the faster powers (27 November, kept apart for now):** `Lots.tif` 26 to 27 a second on the laptop; the Mac measures it next.
  - **Done:** two things the PC saw on 15 November: the "would overwrite your original" line staying after the name changes, and a scan copied into the open folder not appearing in the strip.
  - **Done, as far as the Mac can go:** the "remembered film" test that failed once on the PC. Billy found that if saving the folder's remembered film failed (say, Windows antivirus holding the file for a moment), the failure was quietly dropped and never tried again. Now it tries again, deletes nothing it didn't make, and writes down why if it still fails. If the test ever fails again, it says exactly what happened.
  - **Done:** an eyedropper click on a zoomed-out, turned picture could land one pixel off.
  - The strip's small preview pictures are never cleared out. That means deleting files, so Billy designs it first and asks you before building it. **Done (your choice, 26 November):** nothing is deleted; each scan keeps exactly one preview, overwritten in place, so the total stays small (about 30 to 60 MB for 3,000 scans). The editor never writes through a link or into a file that isn't its own. The old pile is left for you to bin by hand: on the Mac it's the `thumbs` folder in `~/Library/Caches/PhotoEditor`.
  - **Done:** two jobs still read files while you use the window: the list of export presets, and the strip's list of scans. Now both happen in the background, and the strip checks the folder every few seconds, so a scan copied in shows up even if the editor stays in front.
  - **Done:** a drag that ends where it started no longer makes the picture redraw or the histogram dim. (One harmless save of identical content still follows.) There's also a small repeat in the code.
  - **Done:** two tests never written since stage 1 (one of them finishes on the PC).
  - **Done:** your two ideas (clickable panel titles, the colour-curve outline), and the panel names. You checked them on the Mac (27 November): all pass.
  - **Done:** a check of how the edits-file code clears away leftover temporary files. Opening a photo used to delete any old leftover in the folder by its name alone, which on a synced folder could take one belonging to the other computer. That sweep is gone, and a failed copy now empties its own file instead of deleting by name. The only cost: after a crash, a small leftover file can stay in the folder.
  - **Dropped:** the OneDrive check. You don't use OneDrive with the editor.
  - **Added:** a Google Drive round trip, since you use Drive to move folders between the Mac and the PC. The folder is on your Desktop: `PhotoEditor Drive round-trip test`, with three scans (35 mm colour, 120 black-and-white, 120 colour). Edit them on the Mac, with saved settings on one and an export of one. Copy the folder into Drive, then out of Drive on the PC once it has synced. Every edit should be there, with no "this scan has changed" and no read-only notice. Change something on the PC and send it back the same way; the Mac should show it. **Passed both ways (26 and 28 November).**

- **The outside review is back (18 November): 8/10, carry on.** It found three problems: Escape coming too late after an eyedropper click, the black eyedropper missing pure black when the mid-tone setting is very strong, and Export waiting forever if the name chosen was a special system file. You asked for all three to be fixed now, and they are. The reviewer's own tests showed each problem first and pass now. Our answer: `docs/Reviews/2026-11-18-response-to-stage-2-milestone-review-PLAIN.md`. The reviewer also closed the four items left over from stage 1. Still to do: one test run on the PC (step 15 in the technical handover), then the curve editor (Task 13, now built and waiting for your hand check; see above). Two things stay on the list for the end of stage 2: the slower redraw with several tools on, and keeping the PC's Photoshop comparison files for the Curves check.

- **The twelfth job is built** (the eyedroppers, the *Clip* button and Alt-drag; see above), and waits for your hand check on the Mac, for its review and for the laptop. After it the plan has the milestone check on both machines (step 5 of that job), then the curve editor (job thirteen).

- Both stage-1 jobs, the groundwork for tone, the tone sums, the tone stage and its connection to the screen, exports and previews are built and wait for review and the PC run. The screen now keeps redrawing while a slider moves, and has been made faster (the second half of the ninth job); it still misses 30 a second with several tools on. You chose to keep the picture sharp while it keeps up, softer only when needed, and to go on to the histogram, the Levels panel and the eyedroppers next. The histogram's workings are built (the tenth job); the Levels panel that shows it is next.
- ~~Two small things still read files while you use the window, and stay that way for this stage: the list of export presets (and saving one), and the list of scans in the thumbnail strip. Everything new in stage 2 reads files in the background.~~ **Now done:** both moved to the background (26 November).
- Nothing in stage 2 deletes files. ~~Tidying up the small pictures the strip keeps waits for a later stage.~~ **Settled without deleting** (26 November): one small picture per scan, overwritten in place.
- **Fixed (25 November, on the PC): the side panel's scroll bar no longer gets in the way of the curve.** It now has its own thin strip down the right edge, always faintly shown, so it never slides over the panels. The panels stop a little short of it, so the white triangles under Levels and the curve's white end point are whole and can be dragged (checked in the window; you spotted the half-cut triangles on the first try). **You checked it on the Mac too (25 November): passes.**
