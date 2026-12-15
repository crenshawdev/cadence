// @ts-check
// planning/recall.mjs - `recall`: BM25 retrieval over the .planning/ artifacts
// Cadence writes and never read back.
'use strict';

import { fail, intFlag, memoryBackend, ok, read } from './core.mjs';
import { buildIndex, search } from '../lib/bm25.mjs';
import { agileDir, backlogFile } from '../lib/agile-paths.mjs';
import { readBacklog } from '../lib/agile-backlog.mjs';
import { filedHome, fromRoot, onAgilePath } from '../lib/project-homes.mjs';
import { parseFiledRows, parseTaskRecordSnippets } from '../lib/planning-files.mjs';
import { taskRecordsIn } from '../lib/task-record.mjs';

// deterministic (sorted traversal, total result order, no timestamps)
// an empty corpus is ok:true with results:[] because recall never blocks the spine
function cmdRecall(dir, query, opts) {
  if (!query) {
    return fail('bad-args', 'recall needs a query',
      'put the search words after the subcommand: `recall "<what you are looking for>"`');
  }

  // --top bounds the returned set (default 5), since an unbounded one got spooled by the host; total shows truncation
  let top = 5;
  if (opts.top !== undefined) {
    const parsed = intFlag(opts.top, 1, '--top must be a positive integer',
      'send --top as a whole number of 1 or more, or drop it to take the default 5 results');
    if (!parsed.ok) return;
    top = parsed.value;
  }

  // the off switch, via the one reader in core: a successful check with a negative answer
  // warnings only when non-empty so output stays byte-stable; a torn layer would un-set memory.backend none
  const { backend, warnings } = memoryBackend(dir);
  const warn = warnings.length ? { warnings } : {};
  if (backend === 'none') return ok({ backend: 'none', results: [], total: 0, ...warn });

  // fixed corpus order: the backlog, the task records, the filed findings
  const corpus = [];
  if (onAgilePath(dir)) {
    // captures are backlog items, cut ones too; a backlog that doesn't read valid adds nothing, since recall never blocks
    const file = backlogFile(agileDir(dir));
    const got = readBacklog(file);
    if (got.ok) for (const it of got.backlog.items) {
      corpus.push({ text: [it.name, ...it.done_when].join('\n'), source: fromRoot(dir, file) });
    }
  }

  // the tasks tier: /cad-task is where most real work goes and the corpus had a hole there
  // taskRecordsIn is guarded and contained: an absent tasks/ is an empty list and an outside-the-root slug is skipped
  for (const { path, label } of taskRecordsIn(dir)) {
    const record = read(path);
    if (!record) continue;
    for (const text of parseTaskRecordSnippets(record)) {
      corpus.push({ text, source: `${label}/RECORD.md` });
    }
  }

  // the filed tier keeps findings routed to the tracker reachable: pointers only, and a declined finding is never here
  const filedFile = filedHome(dir);
  const filed = read(filedFile);
  if (filed) for (const row of parseFiledRows(filed)) {
    corpus.push({ text: row.text, source: fromRoot(dir, filedFile) });
  }

  if (!corpus.length) return ok({ results: [], total: 0, ...warn });

  // search() is already in total order, so don't re-sort; round the score so stdout is byte-stable across Node
  const index = buildIndex(corpus.map((c) => c.text));
  const matched = search(index, query);
  const results = matched.slice(0, top).map(({ i, score }) => {
    const c = corpus[i];
    return {
      score: Math.round(score * 1e4) / 1e4,
      source: c.source,
      snippet: c.text,
    };
  });
  ok({ results, total: matched.length, ...warn });
}

export { cmdRecall };
