# Getting onto the release's branch

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/agile.mjs" release-branch
```

- **`ok:true`:** `branch` is the open release's. When `on_branch` is false, run
  `git switch --no-overwrite-ignore '<branch>'`. The flag keeps git from writing over an
  ignored local file that the branch tracks. When git refuses, print what it said and end.
- **`release-version-unanswered`:** no release is open. Ask in plain words, suggest no
  version, and end the turn on the question:

  "What version is the next release? Type v then the number, such as v1.2.0."

  With the answer, run the call again with `--version '<version>'`. When the answer holds a
  space or a quote, or the call answers `bad-version` or `release-branch-released`, say why
  and ask again.
- **Any other `ok:false`:** print `detail` and `hint` and end.

After a switch the records are that branch's, so read again what you read before it.
