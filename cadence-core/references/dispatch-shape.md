# Dispatch shape

For whoever writes or changes a command's dispatch, or decides when a command reads a
file. A run doesn't need it.

**The prompt.** The prompt cache reuses the longest identical beginning. Put what
repeats across dispatches of a role first (the sprint, the goal, the shared files)
and what differs last (this plan, this scope, the tasks already done). Leave out the
rules the agent's own definition holds: those are cached, and the prompt isn't.

**The return.** Keep it short. When the agent wrote a file or made commits, it returns
a summary with the paths and hashes, and the session opens the file only when it has
to. When it made neither, it returns what the session will act on, and raw evidence
goes to a file.

**Handing over a file.** The session reads a file only to shorten it for the prompt.
When the agent will read the whole file itself, pass the path. Reading it first pays
for it twice and leaves it in the session for the rest of the run.

**Passing results through a file.** This costs one more turn, the read. It pays when
the session was going to take that turn anyway, to write a record or make a commit,
and the text would otherwise sit in its context for a long run. A small result it acts
on at once stays in the return.

**When a command reads a reference.** Text a command loads at the start is paid for on
every turn after it. Text it reads later costs one call.

- A reference only some runs need is read when the run gets there.
- A reference every run needs is loaded at the start, unless it is big enough that its
  cost on every turn passes the price of the call. `weight.mjs resident` gives the
  figures.
- A reference several steps need is loaded at the start, or read once and kept.
- Text only one step needs belongs in a file of its own once the command is long,
  because after compaction the host keeps only about the first 5,000 tokens of a
  skill. A long command says to read its workflow again after compaction.
