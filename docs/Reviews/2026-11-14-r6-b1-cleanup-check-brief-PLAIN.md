# The cleanup check: what we're asking the reviewer, in plain English

**Why:** the reviewer held stage 1 back because the tidy-up after an export could, at exactly the wrong instant, delete your original. Billy has changed it, and this is the reviewer's look at that change alone.

**What gets sent:** a zip of the code with the change and the results from both computers, plus this brief.

**What they're asked to check:**
- that the export now deletes nothing except its own hidden temporary file;
- that Replace keeps the old file (with `.replaced` added to its name), as you chose;
- that replacing a file on a Mac USB stick formatted for Windows is refused before anything changes;
- why their two timing tests weren't added: what they test no longer exists, and Billy's tests check it stays gone.

**Current state:** every check passes on both computers (518 tests on the Mac, 516 on the PC), as do the golden pictures and all 21 of your scans. The USB stick behaviour was tested on pretend sticks on the Mac.

**What we want back:** whether this problem is closed, and a clear answer on stage 1: accept, accept with conditions, or not yet.
