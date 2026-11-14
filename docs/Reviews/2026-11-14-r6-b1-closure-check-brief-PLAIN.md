# The last look: what we're asking the reviewer, in plain English

**Why:** the reviewer held stage 1 back on one point, the last moment of an export, when the file goes in place. Billy has fixed it, and this is the reviewer's look at that fix alone.

**What gets sent:** a zip of the code with the fix and the results from both computers, plus this brief.

**What they're asked to check:**
- that the file now goes in place in one step that can't overwrite anything, on both the Mac and Windows;
- that Replace, which you kept, only ever deletes the file you agreed to replace;
- whether the few small limits we wrote down matter.

**Current state:** every check passes on both computers (517 tests on the Mac, 515 on the PC), as do the golden pictures and all 21 of your scans. The fix was also tested on a pretend USB stick on the Mac.

**What we want back:** whether this last problem is closed, and a clear answer on stage 1: accept, accept with conditions, or not yet.
