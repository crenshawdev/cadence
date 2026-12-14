<purpose>
The agile path's next step: one read-only call names it, and the run acts on
that answer. Refinement, sprint planning, the build, the review and the
retrospective are built. Refinement, sprint planning and the retrospective run on
the release branch, and the build and the review start on the sprint's branch.
</purpose>

<process>

<step name="step">
One call, which writes nothing:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" step
```

On `ok:false`, print `detail` and `hint`, one line each, and end, having asked
nothing.
</step>

<step name="act">
Act on the answer's `step`, never on your own reading of the records:

- `refinement`: first make sure of the release branch, which this call makes
  from main the first time and reuses after:

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release-branch
  ```

  On `ok:false` with reason `release-version-unanswered`, no release is open:
  ask once, in plain prose with no options, and end the turn on the question
  (`references/seam-ask-user.md`, the open-ended arm): "What version is the next
  release? Type v then the number, such as v1.2.0." Suggest none. Go on only
  with the next message's text, and make the call again with it single-quoted:

  ```
  node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release-branch --version '<version>'
  ```

  A text holding a single quote, a space or nothing, or an answer with reason
  `bad-version` or `release-branch-released`, is refused: say its `detail` and
  ask again. On any other `ok:false`, print `detail` and `hint`, one line each,
  and end, having asked and written nothing. On `ok:true`, switch only when the
  answer's `on_branch` is false: run `git switch --no-overwrite-ignore '<branch>'` with
  the answer's `branch` single-quoted (git's default writes over an ignored
  local file the branch tracks), and if git refuses, print what git said and
  end. After a switch the records are the release branch's, so run the `step`
  call again, and when its `step` isn't `refinement`, act on that step's arm
  below and stop there, with no second release-branch call. Then Read
  `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/refine.md` and follow it; its
  commit lands on the release branch.
- `sprint-planning`: make the release-branch call as the `refinement` arm does,
  asking for the version as it does when no release is open, and switch only
  when the answer's `on_branch` is false, with `--no-overwrite-ignore` as it
  does. On any other `ok:false`, print `detail` and `hint`, one line each, and
  end, having asked and written nothing.
  If git refuses the switch, print what git said and end. After a switch, run
  the `step` call again, and when its `step` isn't `sprint-planning`, act on that
  step's arm and stop there, with no second release-branch call. Then Read
  `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/sprint-planning.md` and follow
  it; its commit lands on the release branch.
- `build`: Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/build.md` and
  follow it with the answer's `sprint` number. This arm makes no call of its own:
  the sprint's branch is that file's.
- `review`: Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/review.md` and
  follow it with the answer's `sprint` number. This arm makes no call of its own:
  the sprint's branch and every call are that file's.
- `retrospective`: Read
  `${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/retrospective.md` and follow it
  with the answer's `sprint` number. This arm makes no call of its own: the
  release branch, every call and the commit are that file's.
- `nothing`: say nothing is waiting, name `/cad-agile` and `/cad-capture`, and end.

The run ends after the one step it took and starts no other.
</step>

</process>
