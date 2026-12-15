# Risk surfaces

Some changes are reviewed before they count as done, because a mistake in them is
expensive. A script decides which, from the changed paths and lines, never your own
reading of the diff.

## risk_surface detection

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" risk-check run (--sprint <sprint file> --story <story file> | --phase 0) --base <base> --head <head> [--repo <dir>]
```

Read `ok` first.

- **`ok:true`**, with something in `matches`, or `inconclusive: true`: fire
  `risk_surface` over this range, as
  `${CLAUDE_PLUGIN_ROOT}/cadence-core/references/review-triggers.md` says. Don't drop a
  match because it looks harmless. That is the reviewer's call.
- **`ok:true`** with neither: nothing to review. Go on.
- **`no-diff`:** the range couldn't be read, so nothing is known about it. Fix the two
  ends as `detail` says and run it again. It is not a match and not a pass.
- **`surfaces-unanswered`:** read `detail`. When it says a config file didn't parse, say
  which, and stop until it is repaired, since asking again would change nothing.
  Otherwise nobody has chosen the surfaces yet: ask, as below, and run it again.

## Asking which surfaces count

This is asked once for a project. Look at the project first:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" detect-surfaces --root .
```

Ask with `references/seam-ask-user.md`, showing what each name means:

- `auth` - signing in, sessions and permissions
- `migrations` - database schema and migrations
- `billing` - money, billing and pricing
- `concurrency` - concurrent, async and locking code
- `destructive` - deletes, bulk updates and drops
- `secrets` - passwords, keys and encryption
- `api_contract` - public APIs and wire formats
- `untrusted_input` - parsing input from outside

The call's `options` are the choices, at most four options per question, in the order
they come. Show each with its `reason` and add none. The first is the one labelled
`(recommended)`, and it holds all eight: the scan reports what it saw, and not seeing
something doesn't show it isn't there. The label is never a pre-selection, and the seam
still blocks until the user answers.

Save the picked option's `surfaces` as they are. When `.planning/` is there and its
`config.json` isn't, write `{}` to that file with the Write tool first:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" set 'review.triggers.risk_surface.surfaces=<the picked set as a JSON list>'
```

In a project with no `.planning/`, save nothing: add
`--surfaces <the picked set, comma separated>` to this run's `risk-check run` calls.

Only the chosen surfaces are checked from then on. A story whose files touch one also has
its plan review made `blocking`, when nobody set that gate.
