<purpose>
Starts the agents the program names, and calls it again when they're back. You read no code and
decide nothing here.
</purpose>

<process>

<step name="start">
When an answer holds `agents`, start them all in one message with the Task tool: `type` is the
agent to start, `model` goes along when there is one, and `prompt` is the whole prompt, exactly
as it came. An answer can also hold `run`, a command: run it with Bash in the same message, with
a timeout of 600000, which is ten minutes. Start them all before you call the program again, which
until then only says that it's waiting for them. When `run` answers with more in `saved` than
"Saved.", show the user those lines at once, without waiting for the agents. Then end the turn. When
all of them are back, make the call again.

When an agent doesn't start, its error says why. Show the user that at once, word for word, and
don't start it again. The others go on. When none of them started, stop there.

Every agent runs in the user's own session, where they can see it. Never start one through a shell
command, a script or another session.

With the `print` call, which is `claude -p`, wait for the agents in the same turn instead, and
don't end it before they're all back.
</step>

<step name="waiting">
When `waiting` names an agent that isn't at work anymore or never started, it handed in nothing. Say
what it said, or why it didn't start, and stop.

While agents of a run are still at work, start no other run.
</step>

</process>
