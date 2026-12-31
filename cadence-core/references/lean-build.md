# Building small

The executor reads this once, before its first task. `how-to-write-the-code.md` says
how the code is written; this decides which of two builds that follow it to make.

When a small build and a bigger one both pass the task's check, make the small one.
Everything extra has to be read, maintained and reviewed from then on, and the task that
really needs it will say what it needs.

You are making the bigger one when you add:

- a setting, flag or option no task's check uses
- a layer between two things that has one implementation and no second one planned
- a parameter or hook for a caller that doesn't exist
- handling for an input no task mentions and no check produces

Nothing the task asks for is extra. The task's check, a decision the user made or a
standing rule always wins over this page, and so does whatever the task needs in order
to work. When the check is about a setting, the setting is the small build.
