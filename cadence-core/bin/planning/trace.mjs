// @ts-check
// planning/trace.mjs - the `trace` family: the joined run record (.planning/records/trace.jsonl)
'use strict';

import { lstatSync, readFileSync, readdirSync } from 'node:fs';
import { join, relative } from 'node:path';
import { ARGV, PLAN_REVIEW, RECORD_TOKEN, argRefusal, fail, intFlag, judgeRepo, ok, realChain, taskPhase } from './core.mjs';
import { deriveCounts, recordName } from '../lib/adjudication-record.mjs';
import { CONTRACTS, evaluateFlag } from '../lib/arg-contract.mjs';
import { unfixedFromEntries } from '../lib/filing-decision.mjs';
import { storyRecordsDir } from '../lib/agile-paths.mjs';
import { fromRoot, judgeSprintStory, tasksHome } from '../lib/project-homes.mjs';
import { resolveTextFlag } from '../lib/text-flag-file.mjs';
import { ANCHOR, FAMILIES, appendEvent, correlationId, renderTrace } from '../lib/trace.mjs';

// Workflows append run anchors and outcomes here.
// `append` is best effort and says so: a write that didn't happen is ok:true with `written:false` and a reason
// the trace records what a run did and may never change what it does
// the grammar the append body judges string flags by, read off arg-contract, not restated below
const TRACE_GRAMMAR = CONTRACTS['planning.mjs']['trace append'];

// flags whose whole rule is the value grammar, in read order: the first three `fallback`, the rest `refuse`
const TRACE_STRING_FLAGS = ['--plan', '--sha', '--base', '--trigger', '--anchor', '--authorization-id'];

function cmdTrace(dir, sub, opts) {
  if (sub === 'append') {
    // a call names its sprint and story by file, in the phase and plan slots, or --phase 0 for a task's
    let parsedPhase;
    let story;
    // the file whose records folder holds the fire a receipt settles: a story's, or the sprint's when the fire is its own
    let recordsFile;
    if (opts.sprint !== undefined || opts.story !== undefined) {
      for (const flag of ['phase', 'plan']) {
        if (opts[flag] !== undefined) {
          return fail('bad-args', `trace append --sprint and --story take the place of --phase and --plan, so --${flag} can't be given with them`,
            'name the work by its sprint and story files, or by --phase 0 and --plan for a task, never both - nothing was appended');
        }
      }
      const judged = judgeSprintStory(dir, opts.sprint, opts.story);
      if (judged.ok === false) {
        return fail('bad-args', `trace append ${judged.reason}`,
          'name a plain file inside the agile folder for each, with no space or comma in its path, and give --sprint with'
          + ' --story - nothing was appended');
      }
      parsedPhase = { raw: judged.sprint };
      story = judged.story;
      recordsFile = story ?? judged.sprint;
    } else {
      parsedPhase = taskPhase('trace append', opts.phase);
      if (!parsedPhase) return;
    }
    // --detail-file is the safe transport for a derived detail (a verdict, an override's reason); see text-flag-file
    const resolvedDetail = resolveTextFlag(opts, 'detail', 'trace append');
    if (!resolvedDetail.ok) {
      return fail('bad-args', resolvedDetail.detail,
        'pass --detail or --detail-file, never both, and point --detail-file at a readable,'
        + ' non-empty file - nothing was appended');
    }
    const detail = resolvedDetail.value !== undefined ? resolvedDetail.value : opts.detail;
    const family = typeof opts.family === 'string' ? opts.family : '';
    if (!FAMILIES.includes(family)) {
      return fail('bad-args', `trace append --family must be one of ${FAMILIES.join(' | ')}`,
        'send one of the families the detail lists - nothing was appended');
    }
    const event = typeof opts.event === 'string' && opts.event ? opts.event : '';
    if (!event) {
      return fail('bad-args', 'trace append needs --event <name>',
        'add --event <name> for what happened - an outcome such as adjudication, or phase_start; nothing was appended');
    }
    // The only lifecycle event accepted here is the run anchor.
    if (family === 'lifecycle' && event !== ANCHOR) {
      return fail('bad-args', `trace append --family lifecycle takes only --event ${ANCHOR}`,
        `send --event ${ANCHOR} to anchor a run, or --family outcome for what a run decided - nothing was appended`);
    }

    // --raised counts findings before adjudication: 0 of 0 found nothing, 0 of 9 refuted every one
    // structured, since a figure parsed back out of --detail prose can't be trusted
    let raised;
    if ('raised' in opts) {
      const parsed = intFlag(opts.raised, 0, 'trace append --raised needs a non-negative integer',
        'send the number of findings the reviewers raised before adjudication as a plain whole'
        + ' number, ungrouped; nothing was appended');
      if (!parsed.ok) return;
      raised = parsed.value;
    }

    // --survivors / --downgraded / --refuted are the settled figures of a fire, the other side of --raised
    // omitted when absent, but a real --survivors 0 records 0: an uncounted fire isn't one that counted zero
    const settled = {};
    for (const flag of ['survivors', 'downgraded', 'refuted']) {
      if (!(flag in opts)) continue;
      const parsed = intFlag(opts[flag], 0, `trace append --${flag} needs a non-negative integer`,
        `send --${flag} as a plain whole number, ungrouped - the settled figures come off the`
        + " adjudication seam's own return rather than being typed; nothing was appended");
      if (!parsed.ok) return;
      settled[flag] = parsed.value;
    }

    // --round names the re-arm round: without it a settle resolves round one's record and checks stale rulings
    // absent means round 1 on both sides, so the write and receipt sides resolve one filename by one rule
    let round = 1;
    if ('round' in opts) {
      const parsed = intFlag(opts.round, 1,
        'trace append --round needs the re-arm round after it, a whole number of at least 1',
        'send --round as the re-arm round this event belongs to - 2 for the first re-arm - or'
        + ' leave it off for an ordinary round-1 fire; nothing was appended');
      if (!parsed.ok) return;
      round = parsed.value;
    }

    // the string flags, each read through its declared row: the one place the two bare-flag dispositions are decided
    // a bare flag parses as boolean true in parseArgs, which is why the read is against ARGV
    const flags = {};
    for (const flag of TRACE_STRING_FLAGS) {
      const parsedFlag = evaluateFlag(ARGV, flag, TRACE_GRAMMAR[flag]);
      if (!parsedFlag.ok) {
        return fail('bad-args', argRefusal('trace append', flag),
          'give the flag the detail names a value, or leave it off entirely - nothing was appended,'
          + ' so a corrected re-run writes exactly one event');
      }
      flags[flag] = parsedFlag.value;
    }
    const trimmed = (flag) => (flags[flag] === undefined ? undefined : String(flags[flag]).trim());
    const trigger = trimmed('--trigger');
    const clone = judgeRepo('trace append', dir, opts);
    if (!clone.ok) return;
    if (round > 2 || (round === 2 && (trigger !== 'plan' || !sameCommit(commitSpelling(flags['--base']), commitSpelling(flags['--sha']))))) {
      return fail('bad-args', 'only a plan review takes --round 2', 'omit --round for a commit range');
    }
    if (event === 'rearm' && (!trigger || !commitSpelling(flags['--base']) || !commitSpelling(flags['--sha']) || Object.keys(settled).length)) {
      return fail('bad-args', 'rearm needs the trigger and both commits of the first review, without settled figures',
        'pass --trigger <name> --base <commit> --sha <commit> and --repo for a nested repository');
    }

    // An explicit anchor SHA lets a receipt settle an earlier window for the same trace key.
    const anchor = trimmed('--anchor');
    const plan = story !== undefined ? story : flags['--plan'];
    const corr = anchor !== undefined ? correlationId(dir, parsedPhase.raw, anchor) : undefined;

    // the human answer this receipt descends from: one authorization over two ranges is two receipts, now linked
    const authorizationId = trimmed('--authorization-id');

    // the settled figures are typed in by hand, so the record is recounted here and a disagreeing figure refused
    // an absent record skips the check (an old fire, an advisory arm), or those fires would be unrecordable here too
    const loadRecord = fireRecordLoader(dir, {
      trigger, plan, sha: flags['--sha'], base: flags['--base'], round, recordsFile,
    });
    const recount = recountReceipt(loadRecord, { round, settled });
    if (!recount.ok) return fail(recount.reason, recount.detail, recount.hint);

    // second check over the same record: a receipt settling a range a person cleared past a blocking halt must say why
    const override = overrideAccounted(loadRecord, { settled, reason: detail });
    if (!override.ok) return fail(override.reason, override.detail, override.hint);

    const res = appendEvent(dir, {
      phase: parsedPhase.raw,
      family,
      event,
      ...(clone.repo === null ? {} : { repo: clone.repo }),
      ...(corr === undefined ? {} : { corr }),
      ...(plan === undefined ? {} : { plan }),
      ...(flags['--sha'] === undefined ? {} : { sha: flags['--sha'] }),
      // --base beside --sha: two ranges can share a head and differ at the base, so a receipt names both ends
      ...(flags['--base'] === undefined ? {} : { base: flags['--base'] }),
      ...(typeof detail === 'string' && detail ? { detail } : {}),
      ...(raised === undefined ? {} : { raised }),
      // each key only when its flag was: a fire nobody counted stays distinguishable from one that counted zero
      ...settled,
      ...('round' in opts ? { round } : {}),
      ...(trigger === undefined ? {} : { trigger }),
      // it only labels: risk-check status still wants each fired record's own receipt, so a shared id settles nothing
      ...(authorizationId === undefined ? {} : { authorization_id: authorizationId }),
    });
    return ok({
      written: res.written,
      ...(res.corr ? { corr: res.corr } : {}),
      ...(res.reason ? { reason: res.reason } : {}),
    });
  }
  if (sub === 'render') {
    let phase;
    if (opts.sprint !== undefined) {
      if (opts.phase !== undefined) {
        return fail('bad-args', 'trace render --sprint takes the place of --phase, so --phase can\'t be given with it',
          'name the run by its sprint file or by --phase 0, never both - nothing was read');
      }
      const judged = judgeSprintStory(dir, opts.sprint, undefined);
      if (judged.ok === false) {
        return fail('bad-args', `trace render ${judged.reason}`,
          'name a plain file inside the agile folder, with no space or comma in its path - nothing was read');
      }
      phase = judged.sprint;
    } else if (opts.phase !== undefined) {
      const parsedPhase = taskPhase('trace render', opts.phase);
      if (!parsedPhase) return;
      phase = parsedPhase.raw;
    }
    const r = renderTrace(dir, phase);
    // --events is a presence flag: "hand me the raw array", no value to get wrong
    const full = 'events' in opts;
    return ok({
      file: r.file,
      corr: r.corr,
      capped: r.capped,
      // only where a rotation marker is present, so the envelope stays byte-identical for a record that never rotated
      ...(r.rotated ? { rotated: r.rotated } : {}),
      counts: r.counts,
      ...(r.malformed ? { malformed: r.malformed } : {}),
      ...(full ? { events: r.events } : { outcomes: r.events.filter((e) => e.family === 'outcome') }),
    });
  }
  return fail('usage', 'trace <append|render>');
}

/** A commit as a receipt or a record name spells it: lower-cased hex, 7 to 40 characters, or ''. @param {any} v */
const commitSpelling = (v) => {
  const s = typeof v === 'string' ? v.trim().toLowerCase() : '';
  return /^[0-9a-f]{7,40}$/.test(s) ? s : '';
};

/** One commit spelled short and full is still one commit, so the compare is prefix-wise from the shorter side. */
const sameCommit = (/** @type {string} */ a, /** @type {string} */ b) => {
  if (!a || !b) return false;
  const [x, y] = a.length <= b.length ? [a, b] : [b, a];
  return x.length >= 7 && y.startsWith(x);
};

/** A range-named discriminator, `<short base sha>-<short head sha>` and nothing after: a `-rN` on it names nothing. */
const RANGE_DISCRIMINATOR = /^([0-9a-f]{7,40})-([0-9a-f]{7,40})$/;

/**
 * The record a receipt settles, as an absolute path, or '' (never a throw) when none can be resolved.
 * A receipt naming both ends first looks for the one record of its trigger named by that exact range (D-03).
 * Finding none, it falls back to the legacy names (D-13): `plan-<k>` with its round for a per-plan fire, a head-sha
 * tail for every other. A `plan-<k>` record storing its ids is only this receipt's when both ends agree with them.
 * Two candidates answer '', not a guess: a check that might read another fire's rulings refuses a correct receipt.
 * A task's receipt looks in every folder under `tasksHome`, since a receipt carries no slug.
 * A story's receipt looks in that story's own records folder, and its `plan` is the story's file, so no `plan-<k>` name is tried.
 * A sprint's own receipt looks in the folder beside the sprint's file, and tries no `plan-<k>` name either.
 * `trigger` goes through RECORD_TOKEN before `join`.
 * @param {string} dir
 * @param {string|undefined} trigger @param {any} plan @param {any} sha
 * @param {number} round @param {any} [base] @param {string} [recordsFile] the story's file from the planning root, or the sprint's for its own fire
 * @returns {string}
 */
function recordForFire(dir, trigger, plan, sha, round, base, recordsFile) {
  if (typeof trigger !== 'string' || !RECORD_TOKEN.test(trigger)) return '';
  /** @type {string[]} */
  let homes = [];
  if (recordsFile !== undefined) {
    // a real folder first, as the tasks arm judges its own: a link to one is never walked, and one not made yet holds nothing
    const sdir = storyRecordsDir(join(dir, recordsFile));
    if (realChain(dir, fromRoot(dir, sdir))) homes = [sdir];
  } else {
    // judged first, as fireHome does: readdirSync follows a symlink and would walk outside the planning tree
    // each entry's isDirectory reads as lstat does, so a symlink to a directory is false
    const { path: troot, rel } = tasksHome(dir);
    if (realChain(dir, rel)) {
      try {
        homes = readdirSync(troot, { withFileTypes: true })
          .filter((d) => d.isDirectory()).map((d) => join(troot, d.name));
      } catch { homes = []; }
    }
  }
  /** A regular file at `name` under `home`, or ''. A symlink isn't a record, and later readers would follow it out. */
  const regular = (home, name) => {
    const file = join(home, name);
    try { return lstatSync(file).isFile() ? file : ''; } catch { return ''; }
  };
  /** Every `ADJUDICATION-<trigger>-<discriminator>.json` across the homes, the discriminator cut out. */
  const prefix = `ADJUDICATION-${trigger}-`;
  const listed = () => {
    /** @type {{home: string, name: string, discriminator: string}[]} */
    const out = [];
    for (const home of homes) {
      /** @type {string[]} */
      let names = [];
      // continue, never return: an unreadable home answered nothing, and the task arm still has other homes to try
      try { names = readdirSync(home); } catch { continue; }
      for (const name of names) {
        if (!name.startsWith(prefix) || !name.endsWith('.json')) continue;
        out.push({ home, name, discriminator: name.slice(prefix.length, name.length - '.json'.length) });
      }
    }
    return out;
  };

  const head = commitSpelling(sha);
  const baseEnd = commitSpelling(base);
  const bothEnds = Boolean(head && baseEnd);
  if (bothEnds) {
    // the range is the identity, so the round plays no part here and B..C never answers for A..C
    const hits = listed().filter(({ discriminator }) => {
      const m = RANGE_DISCRIMINATOR.exec(discriminator);
      return Boolean(m) && sameCommit(m[1], baseEnd) && sameCommit(m[2], head);
    });
    if (hits.length > 1) return '';
    if (hits.length === 1) return regular(hits[0].home, hits[0].name);
  }

  if (trigger === 'plan' && head && baseEnd && sameCommit(head, baseEnd)) {
    const hits = listed().filter(({ discriminator }) => {
      const name = round === 2 && discriminator.endsWith('-r2') ? discriminator.slice(0, -3) : discriminator;
      const m = PLAN_REVIEW.exec(name);
      return m && sameCommit(m[1], head) && (round === 1 || name !== discriminator);
    });
    if (hits.length) return hits.length === 1 ? regular(hits[0].home, hits[0].name) : '';
  }
  const planKey = recordsFile !== undefined || plan === undefined || plan === null ? '' : String(plan).trim();
  if (planKey) {
    const discriminator = `plan-${planKey}`;
    // refused as the writer refuses it: a discriminator outside this grammar names no record it could have written
    if (!RECORD_TOKEN.test(discriminator)) return '';
    const name = recordName(trigger, discriminator, round);
    const found = homes.map((home) => regular(home, name)).filter(Boolean);
    if (found.length !== 1) return '';
    if (!bothEnds) return found[0];
    // old and new names share a directory, so a second fire of plan <k> over a new range must not read the first's
    let stored;
    // unparseable keeps the file: the loader refuses it as bad-record, which is louder than a quiet miss
    try { stored = JSON.parse(readFileSync(found[0], 'utf8')); } catch { return found[0]; }
    const ids = [[stored && stored.base_id, baseEnd], [stored && stored.head_id, head]];
    return ids.every(([id, end]) => id === undefined || id === null || sameCommit(commitSpelling(id), end))
      ? found[0] : '';
  }

  if (!head) return '';
  const suffix = round > 1 ? `-r${round}` : '';
  /** @type {{home: string, name: string}[]} */
  const hits = [];
  for (const entry of listed()) {
    if (!entry.discriminator.endsWith(suffix)) continue;
    const discriminator = entry.discriminator.slice(0, entry.discriminator.length - suffix.length);
    // at round 1 the bare .json suffix also ends every higher round's file, so a -r<n> tail is another round's record
    if (round === 1 && /-r\d+$/.test(discriminator)) continue;
    // a range name ends in a head too, but B..C and A..C share one, so it is never answered on its head alone
    if (RANGE_DISCRIMINATOR.test(discriminator)) continue;
    // the last segment is the short head sha, compared as a prefix either way: a receipt may spell it 7-char or full
    const tail = discriminator.slice(discriminator.lastIndexOf('-') + 1).toLowerCase();
    if (tail.length >= 7 && (head.startsWith(tail) || tail.startsWith(head))) hits.push(entry);
  }
  // count names first and run regular only on a lone hit: dropping symlinks first would turn a tie into a guess
  return hits.length === 1 ? regular(hits[0].home, hits[0].name) : '';
}

/**
 * The fire's record file, looked up and parsed on the first call and remembered for the second.
 * `null` is an absent record. An unreadable one comes back with `record: undefined` and the file's name, so each check
 * words its own refusal; the parse error isn't quoted back, since the redaction census counts echoes.
 * @param {string} dir
 * @param {{trigger: string|undefined, plan: any, sha: any, base?: any, round: number, recordsFile?: string}} fire
 * @returns {() => {rel: string, record: any, readable: boolean}|null}
 */
function fireRecordLoader(dir, fire) {
  /** @type {{rel: string, record: any, readable: boolean}|null|undefined} */
  let loaded;
  return () => {
    if (loaded !== undefined) return loaded;
    const file = recordForFire(dir, fire.trigger, fire.plan, fire.sha, fire.round, fire.base, fire.recordsFile);
    if (!file) return (loaded = null);
    const rel = relative(dir, file);
    try {
      return (loaded = { rel, record: JSON.parse(readFileSync(file, 'utf8')), readable: true });
    } catch {
      return (loaded = { rel, record: undefined, readable: false });
    }
  };
}

/**
 * Do this receipt's settled figures agree with the rulings in its fire's own record?
 * The `adjudication` seam derives the three figures and they're copied by hand, so a mistyped one enters here.
 * Only when all three are present: a partial set can't be checked against a recount that answers all three.
 * An absent record omits the check (a fire predating the format, or an advisory arm that wrote none).
 * @param {ReturnType<typeof fireRecordLoader>} loadRecord
 * @param {{round: number, settled: Record<string, number>}} fire
 * @returns {{ok: boolean, reason: string, detail: string, hint: string}}
 */
function recountReceipt(loadRecord, fire) {
  const keys = ['survivors', 'downgraded', 'refuted'];
  const pass = { ok: true, reason: '', detail: '', hint: '' };
  if (!keys.every((k) => k in fire.settled)) return pass;
  const loaded = loadRecord();
  if (!loaded) return pass;
  const { rel, record } = loaded;

  if (!loaded.readable) {
    // refused, not skipped: the seam wrote one atomic JSON object, so unparseable means truncated or edited
    return { ok: false, reason: 'bad-record',
      detail: `${rel} exists but is not readable as JSON, so this receipt's counts cannot be `
        + 'checked against its rulings and nothing was appended',
      hint: 'restore or re-write the record for this fire, then append the receipt' };
  }
  const counts = deriveCounts(record && record.entries);
  for (const [flag, counted] of [['survivors', counts.survived],
    ['downgraded', counts.downgraded], ['refuted', counts.refuted]]) {
    if (fire.settled[flag] !== counted) {
      return { ok: false, reason: 'count-disagreement',
        detail: `--${flag} says ${fire.settled[flag]}, but counting the rulings in ${rel} gives `
          + `${counted} - the count is DERIVED from the record, never typed beside it, so `
          + 'nothing was appended',
        hint: `pass the figures the adjudication seam returned for this fire (round ${fire.round})`
          + ', or fix the record if the receipt is the one that is right' };
    }
  }
  return pass;
}

/**
 * Does this receipt account for a halt the record says a person cleared?
 * A survived blocker or high marked `overridden: true` stood with no commit; settling it silently reads as clean.
 * It runs on any settled figure, unlike the recount, or dropping one figure would discharge the marker.
 * Absent omits the check, but unreadable is refused: nobody wrote the first, somebody changed the second.
 * A receipt carrying a reason (`--detail-file`) is answered before the file is opened.
 * @param {ReturnType<typeof fireRecordLoader>} loadRecord
 * @param {{settled: Record<string, number>, reason: any}} fire
 * @returns {{ok: boolean, reason: string, detail: string, hint: string}}
 */
function overrideAccounted(loadRecord, fire) {
  const pass = { ok: true, reason: '', detail: '', hint: '' };
  if (!['survivors', 'downgraded', 'refuted'].some((k) => k in fire.settled)) return pass;
  if (typeof fire.reason === 'string' && fire.reason.trim() !== '') return pass;
  const loaded = loadRecord();
  if (!loaded) return pass;
  const { rel, record } = loaded;

  if (!loaded.readable) {
    // refused, never passed, as above
    return { ok: false, reason: 'bad-record',
      detail: `${rel} exists but is not readable as JSON, so the rulings this receipt settles `
        + 'cannot be read - a record that was truncated or edited may hold a halting finding '
        + 'that STOOD with a person clearing it, and nothing was appended',
      hint: 'restore or re-write the record for this fire and settle the range again - or, if a '
        + 'halt was let stand, carry the reason on --detail-file' };
  }
  const { haltingSurvivors } = unfixedFromEntries(record && record.entries);
  if (haltingSurvivors.length === 0) return pass;
  const n = haltingSurvivors.length;
  return { ok: false, reason: 'unaccounted-override',
    detail: `${rel} holds ${n} finding${n === 1 ? '' : 's'} raised at blocker or high that STOOD `
      + 'with no fix commit, marked as a halt a person cleared, and this receipt settles the '
      + 'range without carrying a reason at all - the record and the receipt contradict each '
      + 'other, so nothing was appended',
    hint: 'settle this range with the user\'s own words on --detail-file, naming why the halt was '
      + 'let stand; or fix the findings and re-write the record so no cleared halt is left in it' };
}

// Count starts against the first range even after a new run has opened.
export function cmdRearmCount(dir, opts) {
  const { trigger } = opts;
  const base = commitSpelling(opts.base);
  const head = commitSpelling(opts.sha);
  if (!RECORD_TOKEN.test(trigger || '') || !base || !head) {
    return fail('bad-args', 'rearm-count needs --trigger <name> --base <commit> --sha <commit>',
      'name both commit IDs of the first review');
  }
  const agile = opts.sprint !== undefined || opts.story !== undefined;
  let phase;
  let story;
  if (agile) {
    const scope = judgeSprintStory(dir, opts.sprint, opts.story);
    if (scope.ok === false || opts.phase !== undefined) {
      return fail('bad-args', scope.ok === false ? scope.reason : 'rearm-count takes a sprint or --phase 0, not both',
        'give --sprint <file>, with --story <file> for a story\'s review, or --phase 0');
    }
    phase = scope.sprint;
    story = scope.story;
  } else {
    if (!taskPhase('rearm-count', opts.phase)) return;
    phase = '0';
  }
  const clone = judgeRepo('rearm-count', dir, opts);
  if (!clone.ok) return;
  const trace = renderTrace(dir, phase);
  if (trace.unreadable || trace.capped || trace.malformed) {
    return fail('unreadable-trace', 'the review count needs a complete trace', 'check the trace file and retry the count');
  }
  const spent = trace.events.filter((e) => e.family === 'outcome' && e.event === 'rearm'
    && e.trigger === trigger && (e.repo ?? null) === clone.repo && (!agile || e.plan === story)
    && sameCommit(commitSpelling(e.base), base) && sameCommit(commitSpelling(e.sha), head)).length;
  return ok({ spent });
}

export { cmdTrace };
