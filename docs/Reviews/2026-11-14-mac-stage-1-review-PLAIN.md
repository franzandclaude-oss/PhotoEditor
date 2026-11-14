# Stage 1 review from the Mac, in plain English

The plain-English companion to `2026-11-14-mac-stage-1-review.md`. It is the Mac's view of whether stage 1 is finished, to set beside the PC's.

## The short answer

Stage 1 does everything the design said it must, on both computers. But there is one promise we made in writing that we haven't kept yet, and it should be kept (or openly changed) before you sign stage 1 off.

## What stage 1 had to do, and did

- **Every sample scan opens correctly on both computers,** including the very long film strip and the HDRi RAW file (shown as the negative it is). All 21 pass on the Mac (checked again today) and on the PC.
- **Speed and memory on the laptop:** every target that applies to stage 1 is met, most by a wide margin:

  | What | Target | Laptop |
  |---|---|---|
  | Small 35mm scan sharp | under 2 s | 0.33 s |
  | Big 120 file sharp | under 6 s | 1.0 s |
  | Dragging | 30 frames a second or more | 60 |
  | Exporting a 120 frame | under 30 s | 4.8 s |
  | Memory | under 2.5 GB | about 1.2 GB |

  The other three targets (tone sliders, healing, dust finding) belong to later stages, because those tools don't exist yet.
- **cyanoneg** takes the app's export and makes a negative, with no Photoshop involved.

Billy also went through everything stage 1 was meant to contain, item by item, and each one is built and tested.

## Where the Mac and the PC differ

After the round 5 reviews, we wrote back that seven small findings would each be "fixed or decided before stage 1 is signed off". One has been fixed. Six are still open; Billy checked each in the code today.

The PC's review lists them as "carry forward, fix later". The Mac's review says that by our own written word they come before sign-off. That is the only difference between the two reviews.

None of the six affects anything that was measured or checked. They are:
- **Four small fixes** Billy can just do: a mix-up when you discard changes while an older copy is reloading; a test that depends on waiting a fixed time; a "same file?" check that is too trusting when the computer doesn't report a file's date; and a "not enough memory" message that should say "this file changed".
- **Tidying test tolerances** that are looser than they should be.
- **Two decisions for you:**
  1. When the app first saves edits beside a scan, it moves aside any old edits files for that scan kept in its own folder (nothing is deleted). But the message shown earlier said those would be left alone. Should the app leave them alone, or should the message say what really happens?
  2. A very rare, deliberately crafted colour profile could, in theory, make the app draw your own photo with the wrong colours. Write it down as a known limit, or have Billy close it off using a stronger check the app already has?

**Update, later the same day:** you chose to keep the promise. Billy fixed the small items, each with a test, and you made the two decisions (the message now says old edits will be set aside; the crafted-profile case is written down as a known limit). Every check passes again on the Mac. Because the code changed, the PC should run its checks once more before sign-off.

## Things noted, not hidden

- The automatic checks on GitHub now run only by hand and only on Windows, to stay within the free minutes. The last two attempts were refused by GitHub's spending limit. In their place, every check was run on both computers directly.
- The OneDrive check was skipped, at your choice.
- On the PC, you checked the viewer and the notices yourself; the later checks were done by Billy. Smoothness on the PC was measured but you haven't judged it by eye. Two minutes dragging the big file would close that, if you want.
- Things carried into later stages (the edits-file-from-someone-else problem has since been fixed, before the outside review): the thumbnail cache never shrinks; the top bar wraps onto several rows with a long file name; two tests not yet written; and an outside review of two early parts.

## What the Mac recommends

Keep the promise first: Billy does the small fixes (a few hours), you make the two decisions, and then you sign stage 1 off. Or, if you'd rather sign off today, we openly move the six items to stage 2 and say so in the reply to the reviewer, so nothing is quietly dropped.
