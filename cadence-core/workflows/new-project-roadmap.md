# new-project roadmap (cold branch)

A section of `new-project.md`, the project initialization run. It holds the `roadmap` step, which builds the phased roadmap once the testing policy is set. The core's `roadmap` step Reads it and follows it.

<step name="roadmap">
Build the roadmap inline in this context - there is no roadmapper agent.

Derivation rules:

1. Derive phases from the requirements; don't impose a canned structure.
2. Phase count follows config `granularity`: coarse 3-5, standard 5-8,
   fine 8-12. When in doubt, fewer.
3. Prefer vertical slices: each phase delivers something a user can
   exercise end to end, not a horizontal layer assembled at the end.
4. Map every v1 requirement to exactly one phase. 100% coverage, no
   orphans, no double-mapping.
5. Give each phase 2-5 falsifiable success criteria: observable statements
   that could be shown false ("running X shows Y", "user can Z"). Never
   "X works" or "X is improved".
6. Order by dependency; state each phase's `Depends on` explicitly.

Read `${CLAUDE_PLUGIN_ROOT}/cadence-core/templates/ROADMAP.md` and write
`.planning/ROADMAP.md`: the overview, an empty `## Phases` heading and every
`### Phase N:` detail section. Leave REQUIREMENTS.md's Traceability table as bare
headers - `/cad-plan` seeds each row when its phase is planned
(`references/req-traceability.md`); do not hand-author a row here.

Then enter each phase, in order, one add each and no hand-written line:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" phase-entry add --phase <N> --name <name> --description <one line>
```

Then count what you just wrote:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" criteria-size --roadmap-min 2 --roadmap-max 5
```

No `--phase`: one call walks every phase the roadmap declares. Each `over` entry
names the phase, its measured count and the bound it broke. `roadmap_found:
false` is not zero criteria - that phase's block declares none at all, so write
them rather than report it as under the floor. A REPORT, not a gate: present it
and let the approval gate decide.

**Present the roadmap** inline: a table (phase, goal, REQ-IDs, and the criteria
count the seam just reported), then per-phase details with their success
criteria. Name every `over` phase and its numbers in that same presentation.

**Approval gate** (ask-user seam):

- header: "Roadmap"
- question: "Does this roadmap structure work for you?"
- options:
  - "Approve" - save the roadmap and finish setup
  - "Change phases" - you tell me what to change, and I update the roadmap
  - "Show the whole file" - I print the roadmap file as written, then ask again

On "Change phases": take the feedback. Every change to the phase list goes
through a seam - a name or description, a new phase, a dropped one, an inserted
one whose slot `phase-entry add` fills:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" phase-entry edit --phase <N> [--name <name>] [--description <one line>]
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" phase-entry add --phase <N> --name <name> --description <one line>
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" renumber remove --n <N>
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" renumber insert --at <N>
```

The seam runs before the `### Phase N:` sections are hand-edited: a renumber
shifts every `Phase K` heading, so a section edited first is moved or removed
under the edit. Run `renumber insert` or `renumber remove` first, then
`phase-entry add` into the slot an insert freed, and only then edit the
overview, the `### Phase N:` sections, their criteria and requirement mapping
inline.

Run `criteria-size` again, re-present, loop until approved. On "Show the whole
file": show the file, then re-ask.
</step>
