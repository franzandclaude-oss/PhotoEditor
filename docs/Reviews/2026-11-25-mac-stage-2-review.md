# Stage 2 review from the Mac (25 November 2026)

The Mac's review of stage 2 against the design (section 15, row 2; plan Task 20 step 6), to be set beside the PC's (`2026-11-25-pc-stage-2-review.md`, On the PC step 27). Branch `stage-2-tone-colour`, reviewed at `0a773f0`; the code is as at `bbcb435` (`git diff bbcb435..HEAD -- crates Cargo.toml Cargo.lock` is empty). Three in-house reviewers read it: one the evidence against the design, the plan and every written promise; two the code of `fd357bc..bbcb435` (Tasks 13 to 16 with the milestone fixes; Tasks 17 to 20 with the measurement tools). The independent review runs at the same time (brief `2026-11-25-stage-2-acceptance-review-brief.md`).

**Verdict from the Mac: the design's "done when" for stage 2 is met. Ste's acceptance stands. One code fault (C-1) should be fixed before the merge; five smaller ones and some documents to tidy can be fixed before the merge or early in stage 3, as Ste chooses.**

## 1. The design's "done when"

| Condition | Evidence | Met |
|---|---|---|
| An 8-bit scan, open to exported final | Tests: Mac 1010/0/8 at `bbcb435`; PC 1002/0/4 with the same code (decision 166). Golden 9 of 9 and the 21 samples: Mac at `bbcb435`, PC at `2f47fd4`. Export by hand on both (Task 19 hand check, step 6; PC handover step 4) | Yes |
| ...with tone and colour (histogram, Levels, Curves, balance, saturation and vibrance, black-and-white, toning, saved settings, before and after) | Each task's tests. Ste's Mac hand checks of Tasks 11 to 19, every step passed. On the PC, Billy drove the hand checks of Tasks 13 to 19; Ste's own PC checks were the Levels milestone (17 November, including export and reopening), the five-tool drag (decision 164) and the Photoshop look | Yes on the Mac; on the PC by Billy's checks more than Ste's |
| ...that he is happy with | Ste's acceptance (25 November): "I've been happy with everything so far." The Photoshop look by eye passed on both machines (24 and 25 November) | Yes, by Ste's word |
| ...without Photoshop | Levels (decision 103) and Curves (decision 165) match Photoshop's by number, within a twentieth of an 8-bit step; saved settings made on the Mac applied on the PC (step 22) | Yes |

Departures that stand, all declared: CI runs only when asked and has not run in stage 2; C12 (16 points per curve); decision 102 (the Levels graph shows the picture going into Levels); decision 146 (the *Settings* button above the histogram).

## 2. Plan Task 20

- **Steps 1 and 2:** done (results file, "Task 20"). At `bbcb435`: Mac 1010/0/8, fmt, clippy and licences pass, golden 9 of 9 and samples pass, golden files unchanged; PC 1002/0/4 (golden and samples there to repeat at step 27).
- **Step 3:** done on both. Every figure in the handover, the decisions and the brief agrees with the results file. The misses, all recorded: laptop bench `Lots.tif` full tone 13.6 (target 15); Mac bench `Lots.tif` 18.0 and `BAD.tif` 25.4 (target 30); Mac window `Lots.tif` 23 to 24. Decision 164 names the laptop and Mac `Lots.tif`; it should name `BAD.tif`'s Mac bench figure too (section 5). The window figures for the colour scans are all drawn one level softer while dragging (decision 65's "softer only when needed"); the tables say so, the plain summaries don't. The Mac's window figures were taken on the laptop's own screen, smaller than Ste's usual one. The Mac's first opening of `Lots.tif`, 2.38 s to sharp, is start-up cost (0.04 s in the bench).
- **Step 4:** done on both, by number and by eye, for C6. No comparison of the histogram with Photoshop's (C10) is recorded; decision 102 and the look by eye cover it in practice.
- **Step 5:** Ste's acceptance given (25 November), from his hand checks and use so far. The run as the plan words it (a colour and a black-and-white scan from open to export, saved settings on a second frame, on both machines) has not been done as one sequence; on the PC, Curves, black-and-white, toning, before and after and saved settings have not been under Ste's own hands. Either Ste does the run once on the PC (about 15 minutes), or the handover records that step 5 rests on the task-by-task checks and his word. Before the merge, not a block on acceptance.
- **Step 6:** this review; the PC's (step 27); the independent review.

## 3. Written promises

**Kept, checked in the code:**
- S2-I1: `escape` runs before `session.pump` and `take_samples` in `ui()` (`app.rs:1499`, 1504, 1507), with real-window tests for the Levels and Curves eyedroppers. **Can be closed.**
- S2-I2: `at_or_above` and `at_or_below` from `levels_in_exact`; `eyedropper_precision.rs` covers colour and grey, gammas 9.99 to 0.1, both sides of the f32 grid. **Can be closed.**
- S2-I3: `O_NONBLOCK` and `is_file()` on the opened handle (`source.rs:118`, 131), `NotAnOrdinaryFile` in `destination_now`. **Can be closed on Unix**; Windows uses a plain `File::open`, not tested independently.
- The milestone regression files are in, in all three crates; the speed shortfall kept visible; C12; C13 (presets written with `create_new` and a no-replace move; no new delete in `src`); no new file work on the UI thread; the stage 1 golden files unchanged.
- **The near-black measurement** (stage 1's IH-15 decision: run by hand at each stage review on each machine): run on the Mac today at `0a773f0`; every row is exactly the stage 1 Task 5 table. The PC runs it at step 27.

**Not kept, or partly:**

| # | Promise | State | Needs | When |
|---|---|---|---|---|
| P1 | Task 20 step 5, as worded | See section 2 | Ste's run on the PC, or a written note | Before merge |
| P2 | Near-black at each stage review, both machines | Mac done today; PC not yet | PC step 27 | Before merge |
| P3 | An independent read of stage 1's Tasks 5 and 6 (plan, "Open items from stage 1") | Offered once, not taken up; dropped from the handover and the brief | Offer it to the reviewer, or carry it to stage 3 in writing | Before merge (in writing) |
| P4 | Keep the Photoshop comparison tools (milestone review) | Curves kept (`spikes/photoshop-curves`); the Levels files of decision 103 are not, and the spike has no Levels case | A Levels case in the spike | Can wait |
| P5 | "Results file (and PLAIN)" (Task 20 step 1) | No separate PLAIN results file; the results file has plain sections inside | Say so | Can wait |

## 4. Findings in the code

None critical. Each finding with a test was proved by that test failing on the current code; the tests are in the appendix.

**C-1 (Important): a number typed for one curve point lands on another point.** `panels/curves.rs:636` (`number`), used at 854 and 858. The *Input* and *Output* fields' ids come from their place, so they are the same whichever point is selected. A press on another point (or an on-image press) takes the keyboard from the field in the same frame; egui then commits the typed text if the field's value equals the one the text was typed against. The field is drawn after the plot has moved the selection, so the text goes to the new point; if the values differ, it is lost. *Sequence:* points (64,128) and (192,128); click the first; Tab twice to *Output*; type 200, no Enter; click the second: the second point's output becomes 200. *Fix:* give each field an id salted with the channel and the selected point (`ui.push_id`); add the test.

**C-2 (Minor): Esc that gives up a typed number also puts the eyedropper down.** `app.rs:1125` (`escape`). Decision 99 leaves the tools alone while a text field has the keyboard, using `egui_wants_keyboard_input()`, but egui clears focus on a plain Escape before `ui()` runs, so the guard is never true on that frame. No test covered decision 99. *Fix:* remember at the end of each frame whether a text field had the keyboard (as `settings.note_focus` does) and test that.

**C-3 (Minor): switching Levels off ends every image tool.** `app.rs:806`: Levels' switch sends `EndImageTools`, so a Curves eyedropper in use is put down too; Curves' own switch ends only its own use (decision 123). *Fix:* end only the Levels eyedropper. Not proved by a test; the path is direct.

**C-4 (Minor): decision 105's last sentence is not what the code does.** It says the Curves eyedroppers round towards clipping as Levels' do; `tools::curves_eyedropper` (`tools.rs:302`) takes `trace.curves_in`, the nearest f32. The effect is under 1e-4 of the scale and nothing after Curves magnifies it. *Fix:* correct the sentence, or add an exact Curves input. No end-to-end Curves precision test exists (the brief now says so).

**B-1 (Minor): the preset reader can wait for ever on a pipe.** `settings_presets.rs:337` checks each name with `symlink_metadata`, then `read_preset_file` (367) opens the name again with `File::open`. If a pipe (or a link to one) is put there in between, the jobs thread waits for good: the menu says "Looking for saved settings…" for the rest of the session, and every later save waits too (it lists first, 632). Unix only, and it needs something to swap the file at that moment. The same kind of fault as S2-I3. *Fix:* open with the engine's `open_without_waiting` (made public), refuse unless the handle is an ordinary file, then read with the 64 KB limit.

**B-2 (Minor, Ste's choice): "Copy from previous photo" can offer a photo only looked at.** `session/presets.rs:29` (`PreviousPhoto::of`): a photo becomes "previous" when it is left with any tone, including tone saved in an earlier session. Design 5.4 and the plan say "the last photo edited in this session". *Sequence:* B edited last week; today edit A, step past B, open C: the copy offers B. The window names the file, so it can be noticed. *Fix:* remember a photo only if its tone changed while it was open; or, if Ste prefers it as built, a decision and a renamed test.

**Looked at and sound:** the on-image press's life and every late-reply check (same photo, opening, version and document; newest use; drag still open); the Curves eyedropper arithmetic, ordering and the 16-point cap; the four new panels (one drag one undo, a typed number one edit, grey scans and toning rules); nothing on screen only reaching the edits; "before" never reaching an export, a preview or the edits file; the two worker streams and the GPU cache by stream; `\` held and released; reading presets (bounded, unknown fields refused, names checked) and saving (never replaced, never deleted); the shortcuts, folding and the one-row bar; the bench, the `--debug` readout and the Photoshop Curves spike (sound; caveats: two cases on one scan, and it relies on Photoshop keeping the embedded profile).

## 5. Documents to tidy

- Decision 164: name all four speed misses (section 2).
- Handover line 9 ("816 passed") and line 475 ("not pushed") are stale; row 12's "step 5 has not been done" is overtaken; decision 155's "check it on the Mac" was done by Task 19's hand check, step 2.
- A refused preset save leaves an empty `.preset-*.tmp` in the Presets folder (by design under C13); worth a line so Ste isn't surprised.
- The results file should carry the `bbcb435` gate runs and the near-black run (done with this review).
- Tool names in the documents: reworded (`f21502d`).
- `spikes/colour-passthrough/` is untracked: scratch from 13 November (stage 1), not part of stage 2.

## 6. Recommendation from the Mac

Ste's acceptance stands. Before merging into `main`:
1. Fix C-1, with its test.
2. Settle step 5 (P1).
3. The PC's step 27, with near-black.
4. Write down P3 (offer it, or carry it to stage 3).
5. Ste's choice on the rest: C-2, C-3, B-1 and B-2 (or B-2 as a decision) now or early in stage 3; C-4 and the documents now.

## Appendix: the reviewers' tests

C-1 and C-2 use the `curve_keys::Window` harness (`ev_pointer(at, Option<pressed>)`: a pointer move plus an optional primary button event; `key(k)`: one key press, no modifiers).

```rust
#[test]
fn a_typed_output_is_not_put_on_the_next_point_clicked() {
    let mut w = Window::new();
    let s = |v: f32| v / 255.0;
    let set = vec![[0.0, 0.0], [s(64.0), s(128.0)], [s(192.0), s(128.0)], [1.0, 1.0]];
    let pts = set.clone();
    w.app.session.act(Action::Edit(Box::new(move |d: &mut EditDoc| d.tone.curves.master.points = pts)), Instant::now());
    w.run(Vec::new()); w.run(Vec::new());
    let rect = w.app.curves.plot_rect.unwrap();
    let at = |p: [f32; 2]| egui::pos2(rect.left() + p[0] * rect.width(), rect.bottom() - p[1] * rect.height());
    for e in [None, Some(true), Some(false)] { w.run(ev_pointer(at(set[1]), e)); }
    w.run(Vec::new());
    assert_eq!(w.app.curves.editor.selected, Some(1));
    w.run(key(Key::Tab)); w.run(Vec::new());
    w.run(key(Key::Tab)); w.run(Vec::new());          // Output field
    w.run(vec![egui::Event::Text("200".into())]); w.run(Vec::new());
    for e in [None, Some(true), Some(false)] { w.run(ev_pointer(at(set[2]), e)); }
    w.run(Vec::new());
    let after = w.app.session.view().photo.unwrap().state.doc().tone.curves.master.points.clone();
    assert_eq!(after[2], set[2], "point B was changed by the number typed for A");
}

#[test]
fn esc_that_cancels_a_typed_number_leaves_the_eyedropper_in_use() {
    let mut w = Window::new();
    let rect = w.app.curves.plot_rect.unwrap();
    for e in [None, Some(true), Some(false)] { w.run(ev_pointer(rect.left_bottom(), e)); }
    w.run(Vec::new());
    let field = w.app.curves.input_rect.unwrap().center();
    for e in [None, Some(true), Some(false)] { w.run(ev_pointer(field, e)); }
    w.run(Vec::new());
    assert!(w.ctx.egui_wants_keyboard_input(), "the field has the keyboard");
    let purpose = SamplePurpose::Eyedropper(ToolKind::Curves, Eyedropper::Black);
    w.app.session.act(Action::BeginToolUse(purpose), Instant::now());
    w.run(vec![egui::Event::Text("120".into())]);
    w.run(key(Key::Escape)); w.run(Vec::new());
    let view = w.app.session.view(); let photo = view.photo.unwrap();
    assert_eq!(photo.state.doc().tone.curves.master.points[0], [0.0, 0.0]);
    assert!(crate::tools::eyedropper_in_use(&photo.tool_uses).is_some(),
        "Esc in a number field put the eyedropper down (decision 99 says it must not)");
}
```

B-1 (in `crates/pe-app/tests/`, Unix):

```rust
#[cfg(unix)]
#[test]
fn reading_a_pipe_named_like_a_preset_never_waits() {
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("p.json");
    assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
    let (tx, rx) = std::sync::mpsc::channel();
    let at = path.clone();
    std::thread::spawn(move || {
        let read = pe_app::settings_presets::read_preset_file(&at);
        let _ = tx.send(read.is_err());
    });
    let answered = rx.recv_timeout(Duration::from_secs(2));
    let _ = std::fs::OpenOptions::new().write(true).open(&path); // let the thread go
    assert!(answered.is_ok(), "the read of a pipe waited");
}
```

B-2 (in `crates/pe-app/tests/`, with the `common` World harness):

```rust
mod common; use common::*;
use pe_app::session::Action; use pe_engine::{EditDoc, Tone};
fn set_tone(w: &mut World, tone: Tone) {
    w.act(Action::Edit(Box::new(move |doc: &mut EditDoc| { doc.tone = tone; })));
}
#[test]
fn a_photo_only_looked_at_is_not_the_last_photo_edited() {
    let mut w = World::new();
    let a = w.scan("a.tif", 40, 30);
    let b = w.scan("b.tif", 44, 33);
    let c = w.scan("c.tif", 48, 36);
    w.open(&b);
    let mut old = Tone::default(); old.saturation.saturation = 40.0;
    set_tone(&mut w, old);
    w.save();
    w.restart();
    w.open(&a);
    let mut today = Tone::default(); today.levels.master.gamma = 1.3;
    set_tone(&mut w, today);
    w.open(&b);
    w.open(&c);
    let previous = w.session.view().presets.previous.map(|p| p.scan.clone());
    assert_eq!(previous, Some(a), "the last photo edited in this session");
}
```

## Since this review (25 November)

Ste asked for every finding to be fixed now, and for B-2 to match the design. All are done: C-1 to C-3, B-1 and B-2 in the code (decisions 167 to 171, each with its test, failing first), C-4 by correcting decision 105, and the documents of section 5 tidied. B-2 counts a photo once its tone is edited in this session; a turn or crop alone does not. One combined check of the fixes, then a re-check: approved, with one more small fix (deleting a version moved the remembered one).
