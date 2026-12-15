# A blocker the plan's revision didn't close

Read this when the plan workflow hands a story back as `blocker-standing`. The
planner has revised the plan once and the checker has looked at it again, so a
second revision isn't made. `detail` names the file with the checker's report.

Show each blocker that still stands, with the planner's answer to it, and ask once
(`references/seam-ask-user.md`):

- header: "Plan problem"
- question: "The plan for {story} still has a problem after one fix: {the blocker, in one sentence}. Build it anyway, or leave it out of this run?"
- options:
  - "Build it anyway - the plan is kept as it is"
  - "Leave it out - the story isn't built, and you can change it or split it"
