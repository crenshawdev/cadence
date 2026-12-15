// @ts-check
// planning/workflow-run.mjs - `workflow-run`: a finished review-panel run becomes a payload and a review input, and an
// execute wave's run hands back each plan's outcome
// it reads the run file whole from disk, and a review's findings and rulings from the journal beside it, and writes into the
// run's scratch directory. The record and the review file are
// written by their own seams, so --round, --task and the receipts stay where review-record.md states them
// --plans names an execute wave's plans, so the wave is told by the flag and not by what its file still holds
'use strict';

import { lstatSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { dirFlag, fail, ok, readCapped, taskPhase } from './core.mjs';
import { atomicWrite } from '../lib/planning-store.mjs';
import { judgeSprintStory } from '../lib/project-homes.mjs';
import {
  ANSWERS_FILE, JOURNAL_REFUSAL, MAX_ANSWERS_BYTES, MAX_JOURNAL_BYTES, MAX_RUN_BYTES, PAYLOAD_FILE, REVIEW_INPUT_FILE,
  isWaveRun, joinJournal, journalReturns, mapRun, mergeAnswers, parseAnswers, parsePlanList, parseRun, parseWave,
} from '../lib/workflow-run.mjs';

/** A provider's saved reply is one JSON line, so this is generous. */
const MAX_ENVELOPE_BYTES = 1024 * 1024;

/**
 * Turn the answers file and the answers earlier calls kept into one list, or say what is wrong with either.
 * @param {string} outDir @param {unknown} answersFile
 * @returns {{ok: boolean, reason?: string, detail?: string, answers?: any[], fresh?: boolean}}
 */
function loadAnswers(outDir, answersFile) {
  /** @type {any[]} */
  let prior = [];
  const kept = join(outDir, ANSWERS_FILE);
  let present = true;
  try { lstatSync(kept); } catch { present = false; }
  if (present) {
    const r = readCapped(kept, MAX_ANSWERS_BYTES);
    /** @type {any} */
    let parsed = null;
    try { parsed = r.text === null ? null : JSON.parse(r.text); } catch { /* judged below */ }
    const checked = parseAnswers(parsed);
    if (!checked.ok) return { ok: false, reason: 'bad-answers', detail: `the answers kept from an earlier call (${kept}) are unusable: ${r.text === null ? r.why : checked.detail}` };
    prior = checked.answers || [];
  }
  if (answersFile === undefined) return { ok: true, answers: prior, fresh: false };
  if (typeof answersFile !== 'string' || !answersFile.trim()) {
    return { ok: false, reason: 'bad-args', detail: 'workflow-run --answers-file needs a path after it' };
  }
  const r = readCapped(answersFile, MAX_ANSWERS_BYTES);
  if (r.text === null) return { ok: false, reason: 'bad-answers', detail: `the answers file ${r.why}` };
  /** @type {any} */
  let parsed;
  try { parsed = JSON.parse(r.text); } catch { return { ok: false, reason: 'bad-answers', detail: 'the answers file is not JSON' }; }
  const checked = parseAnswers(parsed);
  if (!checked.ok) return { ok: false, reason: 'bad-answers', detail: checked.detail };
  return { ok: true, answers: mergeAnswers(prior, checked.answers || []), fresh: true };
}

/**
 * Each provider voice's envelope as parsed from the file outside-review wrote, null where it can't be read as JSON.
 * @param {any} run a run `parseRun` accepted
 * @returns {Map<string, any>}
 */
function readEnvelopes(run) {
  const found = new Map();
  for (const v of run.result.voices) {
    // a voice that did not run may still carry what its provider saved before the wrapper failed to answer
    if (typeof v.envelope !== 'string' || !v.envelope.trim()) continue;
    const r = readCapped(v.envelope, MAX_ENVELOPE_BYTES);
    /** @type {any} */
    let parsed = null;
    try { parsed = r.text === null ? null : JSON.parse(r.text); } catch { /* an unreadable envelope falls back to the agent's return */ }
    if (Array.isArray(parsed?.voices)) {
      const row = parsed.voices.find((entry) => entry?.voice === v.voice);
      parsed = row?.returned ? { ...row, ok: true, findings: row.returned.findings }
        : { ok: false, reason: row?.reason || 'missing provider reply' };
    }
    found.set(v.voice, parsed);
  }
  return found;
}

function cmdWorkflowRun(dir, opts) {
  // a run names its sprint by file, or --phase 0 for a task's; the file judge answers for it, as at every seam
  let phase;
  if (opts.sprint !== undefined) {
    if (opts.phase !== undefined) {
      return fail('bad-args', 'workflow-run --sprint takes the place of --phase, so --phase can\'t be given with it',
        'name the run by its sprint file or by --phase 0, never both - nothing was written');
    }
    const judged = judgeSprintStory(dir, opts.sprint, undefined);
    if (judged.ok === false) {
      return fail('bad-args', `workflow-run ${judged.reason}`,
        'name a plain file inside the agile folder, with no space or comma in its path - nothing was written');
    }
    phase = { raw: judged.sprint };
  } else {
    phase = taskPhase('workflow-run', opts.phase);
    if (!phase) return;
  }
  for (const flag of ['run-file', 'out-dir']) {
    if (typeof opts[flag] !== 'string' || !opts[flag].trim()) {
      return fail('bad-args', `workflow-run needs --${flag} <value>`, `pass --${flag} and re-run - nothing was written`);
    }
  }
  // the wave's plan list, when the caller has it: the run file alone cannot say which plans a wave held
  let planned = null;
  if ('plans' in opts) {
    const listed = parsePlanList(opts.plans);
    if (listed.ok === false) return fail('bad-args', listed.detail, 'pass the wave\'s plan numbers as --plans 1,2,3 and re-run - nothing was written');
    planned = listed.plans;
  }
  const outArg = dirFlag('out-dir', opts['out-dir']);
  if (outArg.detail !== null) {
    return fail('bad-args', outArg.detail, 'make this run\'s scratch directory first and pass it - nothing was written');
  }
  const outDir = outArg.abs;

  const runRead = readCapped(opts['run-file'], MAX_RUN_BYTES);
  /** @type {any} */
  let file = null;
  if (runRead.text !== null) { try { file = JSON.parse(runRead.text); } catch { /* judged below */ } }
  const runId = file && typeof file.runId === 'string' && file.runId ? file.runId : basename(opts['run-file'], '.json');
  const wave = planned !== null || isWaveRun(file);

  if (runRead.text === null) {
    return fail(runRead.tooLarge ? 'run-too-large' : 'run-unreadable', `the run file ${runRead.why}`,
      planned ? 'no outcome was handed back - read each plan\'s report'
        : 'no payload was written - read the run file named on the launch result if it is still there');
  }
  if (wave) {
    // a wave has no payload, review input or answers file: those are the review's, so its plans' outcomes are the whole answer
    const w = parseWave(runRead.text);
    if (!w.ok) return fail(/** @type {string} */ (w.reason), w.detail, 'no outcome was handed back - read each plan\'s report and the run file another way');
    return ok({ phase: phase.raw, run_id: runId, plans: w.plans, restarted: w.restarted });
  }
  const unclean = 'no payload was written - a run that did not complete cleanly is not a clean review, so rule this fire another way';
  const parsed = parseRun(runRead.text);
  if (!parsed.ok) return fail(/** @type {string} */ (parsed.reason), parsed.detail, unclean);
  // the findings and rulings are the journal's, beside the run file in the host's layout, named by the run file's own name (D-04)
  const runFile = opts['run-file'];
  const journal = join(dirname(dirname(runFile)), 'subagents', 'workflows', basename(runFile, '.json'), 'journal.jsonl');
  let returns = new Map();
  if (parsed.run.result.voices.some((/** @type {any} */ v) => v.ran)) {
    const read = readCapped(journal, MAX_JOURNAL_BYTES);
    if (read.text === null) return fail(JOURNAL_REFUSAL, `the journal ${journal} ${read.why}`, unclean);
    returns = journalReturns(read.text);
  }
  const joined = joinJournal(parsed.run, returns, journal);
  if (!joined.ok) return fail(/** @type {string} */ (joined.reason), joined.detail, unclean);

  const loaded = loadAnswers(outDir, opts['answers-file']);
  if (!loaded.ok) return fail(/** @type {string} */ (loaded.reason), loaded.detail, 'nothing was written - repair the answers and re-run');
  const answers = loaded.answers || [];

  const mapped = mapRun(joined.run, answers, readEnvelopes(joined.run));
  if (!mapped.ok) return fail(/** @type {string} */ (mapped.reason), mapped.detail, 'no payload was written - this run cannot be turned into a record');

  const files = {
    payload: join(outDir, PAYLOAD_FILE),
    review_input: join(outDir, REVIEW_INPUT_FILE),
    answers: join(outDir, ANSWERS_FILE),
  };
  atomicWrite(files.payload, `${JSON.stringify(mapped.payload, null, 2)}\n`);
  atomicWrite(files.review_input, `${JSON.stringify(mapped.review, null, 2)}\n`);
  if (loaded.fresh) atomicWrite(files.answers, `${JSON.stringify({ answers }, null, 2)}\n`);

  return ok({
    phase: phase.raw,
    run_id: runId,
    payload: files.payload,
    review_input: files.review_input,
    ...(loaded.fresh || answers.length ? { answers: files.answers } : {}),
    ...mapped.summary,
  });
}

export { cmdWorkflowRun };
