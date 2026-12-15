# Bug patterns

Each entry is a pattern, the sign that suggests it, and the cheapest check that
rules it in or out. Don't put a pattern at the top of the list when you have no
cheap check for it. When nothing here fits, the bug belongs to this code, and the
ideas come from reading it.

Live data can hold a password, a key or somebody's personal details. When a check
prints a value, print what answers the question: its type, its length, the
character codes around the suspect spot. Never print or save one that is, or might
be, a secret.

1. **The code that ran isn't the code you are reading.** A stale build, an older
   process still up, a cached module, an installed copy in front of the repository,
   the wrong branch or worktree. *Sign:* a fix changes nothing at all, or the error
   names a line that doesn't match the file. *Check:* print the resolved file name,
   version and modified time from inside the running path, and compare them with the
   file you edited.

2. **The input isn't what you think it is.** Trailing whitespace, CRLF, quotes left
   on, a value wrapped or turned into a string, another encoding. *Sign:* the same
   function is right in a test and wrong on live data. *Check:* at the boundary,
   before anything parses it, print the value's type, its length and the codes of
   its first and last characters.

3. **An error was swallowed.** A bare `catch`, a `|| default`, an ignored return
   code. What you see is the fallback working. *Sign:* a believable wrong result and
   no error anywhere. *Check:* search the path for catches, defaults, `?.` and `??`,
   and make each one speak once.

4. **Something later overrides the value.** Layered config, a second assignment, a
   default applied after your write, an environment variable that beats the file.
   *Sign:* the value is right where it is written and has no effect. *Check:* at the
   place that uses it, print the value in force and where it came from.

5. **Order or timing.** A read before the write, the order things start in, a
   listener added after the event, a promise nobody awaits. *Sign:* it comes and
   goes, passes alone and fails in the suite, or fails only on the fast or the slow
   machine. *Check:* number the two suspects in the log, or force them one after the
   other and see whether the symptom goes.

6. **A valid value that counts as false.** `0`, `""`, `false`, or `null` against
   `undefined`. *Sign:* it fails only for zero, for empty or for the first one.
   *Check:* run exactly `0` and `""`.

7. **Boundaries.** Off by one, inclusive against exclusive, empty, one element,
   exactly at the limit. *Sign:* right in the middle and wrong at either end.
   *Check:* run empty, one, and exactly the limit.

8. **Shared state that changes.** A cache in a module, a fixture used by several
   cases, a global a neighbor sets. *Sign:* the result depends on the order, and it
   passes alone. *Check:* run the failing case alone, then the suite in reverse.

9. **The environment differs.** Working directory, PATH, user, time zone, locale, a
   missing variable, another runtime version. *Sign:* it works in your shell and
   fails under the tool, the hook, CI or the editor. *Check:* from inside the failing
   process, print the working directory, the interpreter's path, and for each
   variable that matters whether it is set.

10. **The symptom comes after the real failure.** What crashed is the second thing
    to go wrong, and the first was absorbed. *Sign:* the stack points at code that
    hasn't changed and is right. *Check:* walk up a frame at a time to the first
    value that is already wrong.

11. **A recent change did it.** *Sign:* it used to work, and nothing in this file
    changed. *Check:* `git log -S<symbol>` on the symbol in the failing path, or
    bisect the smallest range you can name, before any theory.
