<purpose>
Answers the spike picked in `/cad-next`: you say what you'll try, and after the user's yes you find
out. The program saves only the answer, and closes the item with it.
</purpose>

<process>

<step name="show">
`show.question` holds the spike's texts and `show.epic` those of the epic it's in. Read them and as
much code as it takes, and write what you'll try:

- What comes first.
- What each outcome would tell.
- When you give up.

Send it as `"spike": {"attempt": "..."}` beside `typed`. With `show.words`, write `show.attempt`
again the way those words say, and leave out the earlier answer to `Try`. When the user says in the
chat what should be different, those words are the answer to `Try`.
</step>

<step name="find-out">
When `find_out` came back, the user said yes. Find out in this session. How and where is up to you,
and you may use an agent when there's a lot to read. Once you're done, the project is as it was: no
file changed or added, and no commit or branch left behind.
</step>

<step name="answer">
The answer goes back in the same call: `answer` beside the same `attempt` in `spike`, word for word,
with the same `answers` and `hash`. It has to make sense by itself, with what it's based on, because
nothing else is kept.
</step>

<step name="no-answer">
When you can't find out, send no `answer`. Send a new `attempt` that says what you saw and what you
would try next. The program asks about it like the first one.
</step>

<step name="refused">
When the answer is refused, say why, and keep the answer to send in the same call once that's sorted
out.
</step>

</process>
