# Recall: the result shape, and how /cad-debug uses it

## The return

`planning.mjs recall "<terms>"` prints one JSON line:

```
{ok, results:[{score, source, snippet}], total}
```

`results` is ranked, best first, and BOUNDED - `--top N` returns at most N,
default 5. `total` is how many matched. Raise `--top` only when the caller
genuinely consumes the tail; nothing here does. Empty `results` renders nothing.

## /cad-debug: folded into the hypotheses

No block and no payload. Fold any matching past task, capture or filed finding
into the candidate hypotheses, noting each in the Hypotheses list with its
`source` file.

A recalled hypothesis is a candidate like any other: ranked with the rest and
confirmed by evidence, never assumed because it happened before.
