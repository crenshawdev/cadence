# Asking the user

## Seam: ask-user

How a command asks the user something and waits for the answer.

**Claude Code binding:**
- Notify first: before the panel or `AskUserQuestion` call, or before the open-ended
  question that ends the turn, send one `PushNotification`, loading it by name when the
  host lists it as deferred. It is one line under 200 characters with no markdown,
  naming the command and what the user has to answer. Send one for each ask, so four
  questions in one call get one. A host without the tool skips the push and still asks.
- Panel: ask with `mcp__cadence__ask` when the session has it, typed questions
  included, loading it by name when the host lists it as deferred. When its result says
  to use `AskUserQuestion`, do that and send no second notification.
- Structured choice: the `AskUserQuestion` tool, when the session doesn't have the
  panel or its result says so, and always for the two under "No recommendation". It
  takes at most four options per question and at most four questions per call, with
  `multiSelect: true` when more than one option may be picked. A longer list is split
  across questions, and an option that is always there, such as NONE, counts toward the
  four. Put independent questions in one call. A question whose wording depends on an
  earlier answer waits for it.
- Open-ended question: outside the panel, end the turn with the question in plain prose.
- Neither tool: print every question that can be asked at that point, with the options,
  the recommendation, the reasons and the downside, and stop. The next message holds the
  answers, so carry on from there.
- Never make up or assume an answer the user was asked for.

**When not to ask.** A question with one possible answer isn't a question: say what
was chosen and go on. Don't ask for something already saved. Read it and say what is
in force.

**Recommended option.** Put the option you recommend first and label it
`(recommended)`. The panel adds the label itself, so leave it out there. The label is
for display and never a pre-selection: the user still chooses and the seam still
blocks. Take the recommendation from what the step already knows, and add no work to
find one. Every question with one pick has a recommendation, its reasons and its
downside, except the two below. A question that takes several picks may leave them out,
and a typed one has none.

**No recommendation.** Two questions are shown plainly, with no option recommended
or moved to the front, because the choice is the user's alone:
- how /cad-land publishes (push, a request, a tag, or leave it local);
- what to do when work would land on a protected branch
  (`references/git-guard.md`, rail 1).
