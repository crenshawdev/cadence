<purpose>
Drafts the stories for what was picked in `/cad-next`. The program saves only what the user says
yes to.
</purpose>

<process>

<step name="draft">
`write.epic` is the epic the work belongs to, `write.other_items` names what else is open in it,
and `write.drafts` holds what to draft. `write.answered_spikes` is what was found out for this epic,
each question with its answer: draft by it, and don't ask what's answered there again. Read the code
as far as drafting takes.

The result has to be this:

- Each story delivers something by itself.
- The stories come in the order they have to be built.
- Work too big for one story is split.
- Each acceptance criterion says something the user can see or do, and none needs a person to
  check it.
- No criterion is there that nobody asked for. When you think one is missing, ask.

Ask only what the epic, the user's words and the code don't answer. Ask before you draft, by
`references/seam-ask-user.md`.
</step>

<step name="send">
`drafts` holds one or more stories for each entry of `write.drafts` and none for anything else.
Each story has the `place` its entry came with, a `title`, a `description` and
`acceptance_criteria`, a list with one text for each. An entry with `words` is a story to write
again the way those words say.
</step>

<step name="start">
When the program asks which story to start, make the next call with that answer and without
`drafts`.
</step>

</process>
