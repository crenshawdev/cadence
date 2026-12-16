# /cad-config: the menu

Part of `config.md`, read only while `workflow.config_menu` is true. Every count and value
shown comes from `config.mjs layers`. The menu is plain text that ends the turn, never a
choice box.

## Opening screen

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" layers
```

```
Cadence config
This repo sets <totals.repo>, <totals.at_default> of them the shipped default. Your global config sets <totals.global>. <totals.beating> repo values beat global.

1. <name>   <settings> settings   <global> global, <repo> this repo (<beating> beat global)

For the full walk of every setting, run /cad-config --walk
Pick a number or say what you want to change.
```

One line for each of `groups`, in the order answered. Leave out a number that is 0, and
"beat global" when it is. When a count comes back `unreadable`, write that and the file's
name, never 0.

A reply that is only a number opens that group. Anything else is **A sentence**.

## A group

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" layers --group "<name>"
```

List the `rows` in order, numbered, by `label`, with the value and who set it: `this repo`,
`your global config` or `the default`. Add to a row what applies to it:

- no `winner`: it is on only when both the project's section and the top of the user's file set it. Say which one doesn't.
- a cell whose state is `ignored`: that file's value isn't used there.
- `dropped`: those reviewers aren't in force until the user's own file lists them too.
- `applies: false`: `(no effect right now)`.

Under the list, put `A. Advanced` when `advanced` isn't empty, the group's own setup when it
has one (`--roles` for Models and effort, `--surfaces` for When reviews run, `--review` for
Who reviews, `--testing` for Testing), and that `done` finishes the group.

**A number** opens that setting, with `layers --key <key>`. Show its key, `Now:` with the
value and who set it, the default, global and repo values, and what it does: its
`question`, its `purpose`, and each `explain` text beside its value. Show
`No effect right now:` with the `no_effect` sentences when it doesn't apply, and
`Works with:` with `interacts` and `works_with` when there are any. Ask for the new value in
the last line, and when it has no effect now, add "You can still set it now."

- A list is typed one entry a line, and an empty answer means unset.
- The risk surfaces setting goes to **Risk surfaces** in `config.md`, and anything under
  `review.providers` to **Review provider setup**. Neither is typed here.
- A value equal to the one in force changes nothing: say so. For `git.auto_close` and
  `review.reviewers` compare with what the file being written stores, because the value in
  force comes from both places. When the project already turns `git.auto_close` on and the
  user wants it on, the question about the second file is still asked.

Then do **Saving** in `config.md`. Print its preview like this, leaving out a line with
nothing to say:

```
If you pick <value>:
             Writes <key>=<value> to <file>.
             <field>: <before> becomes <after>
             <key> starts applying.   <key> stops applying: <why>.
             The setting stays off until <second file> turns it on too. A value there applies in every repo that also turns it on.
```

When nothing in force changes, say "Nothing changes right now." After saving, show the list
again.

**`A`** reads `layers --group "<name>" --advanced` and works the same way.

**`done`,** or anything that says the user has finished: do **Where worktrees start** in
`config.md` when that group holds the worktree settings, then its **Before ending**.

## A sentence

Find the settings the user means. The whole catalog is long, so it goes to a file and only
the matching lines come back. Write the words the sentence turns on, and words close to
them, as a JSON list to `<D>/terms.json` with the Write tool, after the first of these:

```
D="$(mktemp -d "${TMPDIR:-/tmp}/cad-XXXXXX")" && case "$D" in (*[!A-Za-z0-9._/-]*) echo "scratch-unsafe: $D" >&2; exit 1;; esac && T="$$-$(date +%s)" && printf '%s' "$T" > "$D/run-token" \
  && node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/config.mjs" catalog > "$D/catalog.json" \
  && echo "scratch dir: $D  run token: $T"
```

```
node -e 'const f=require("fs");const d=process.argv[1];let tok;try{tok=f.readFileSync(d+"/run-token","utf8")}catch(e){console.error("scratch-stale: no run token in "+d);process.exit(1)}if(tok!==process.argv[2]){console.error("scratch-stale: "+d+" belongs to another run");process.exit(1)}let c,t;try{c=JSON.parse(f.readFileSync(d+"/catalog.json","utf8"));t=JSON.parse(f.readFileSync(d+"/terms.json","utf8"))}catch(e){console.error("scratch-unreadable: "+e.message);process.exit(1)}if(!Array.isArray(c.settings)||!Array.isArray(t)){console.error("scratch-shape: catalog.json has no settings array or terms.json is not an array in "+d);process.exit(1)}const w=t.map((x)=>String(x).toLowerCase()).filter((x)=>x);for(const s of c.settings){const x=[s.key,s.label,s.question,s.purpose].concat((s.explain||[]).map((e)=>e.value+" "+(e.text||""))).join(" ").toLowerCase();if(w.some((v)=>x.includes(v)))console.log([s.key,s.label||"",JSON.stringify(s.value),s.question||"",s.purpose||"",(s.explain||[]).map((e)=>e.value+(e.text?": "+e.text:"")).join(" | ")].join("\t"))}' "<the printed folder>" "<the printed token>"
```

When this prints `scratch-` and a reason, nothing was read: say so and stop. From the lines,
pick what the sentence asks to change and the value each should take. When nothing fits, say
so and name the groups.

Go by what is being changed, not by the words used. "Set up OpenAI reviews" is **Review
provider setup**, and so is any pick that adds an outside reviewer. A pick that changes which
risky areas are watched is **Risk surfaces**. "Make reviews cheaper"
changes tiers, here. When a pick belongs to another part, do that part, and say which of
the other picks weren't made.

Show each pick with its key, `Now:`, `New:`, what it does, and `No effect right now:` when it has
`no_effect` sentences. Then do **Saving** once for all
of them, and finish as `done` does.
