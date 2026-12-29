# Building small

The executor reads this once, before its first task. `how-to-write-the-code.md` says
how the code is written; this decides which of two builds that follow it to make.

When a small build and a bigger one both pass **Verify**, make the small one and
note the other. Everything extra has to be read, maintained and reviewed from then
on, and the task that really needs it will say what it needs.

You are making the bigger one when you add:

- a setting, flag or option no check in the plan uses
- a layer between two things that has one implementation and no second one planned
- a parameter or hook for a caller that doesn't exist
- handling for an input no check produces and no line of "Must be true when done"
  mentions

Nothing the plan asks for is extra. A check, a line of "Must be true when done", a
decision the task names or a standing rule always wins over this page, and so does
whatever the task needs in order to work. When the check is about a setting, the
setting is the small build.

Write one line for each bigger build you passed over, under `Open items:`, so
someone can pick it up later:

```
Open items: no setting for the retry count - the check asks for one retry, so it
is a constant where it is used; make it a setting when a second value is needed.
```
