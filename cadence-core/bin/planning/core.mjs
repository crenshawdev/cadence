// @ts-check
// planning/core.mjs - shared core of the planning seam: envelope helpers, shared readers and the refusal composers
// ok, fail and read live here once; planning.mjs can't export them because importing it runs the dispatch
// a helper moves here once two handler families reach it; a second copy elsewhere is what helper-census.test.mjs stops
'use strict';

import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync, lstatSync } from 'node:fs';
import { basename, dirname, join, relative, resolve as resolvePath } from 'node:path';
import { fileURLToPath } from 'node:url';
import { recordName } from '../lib/adjudication-record.mjs';
import { CONTRACTS } from '../lib/arg-contract.mjs';
import { mergeLayers } from '../lib/config-merge.mjs';
import { nestedRepoOf } from '../lib/nested-repos.mjs';
import { isQueueName, queueIdentity } from '../lib/deferred-queue.mjs';
import { agileDir, storyRecordsDir, storyRecordsDirs } from '../lib/agile-paths.mjs';
import { agileFileJudge, fromRoot, judgeSprintStory, tasksHome } from '../lib/project-homes.mjs';
import { redactUrl } from '../lib/redact-url.mjs';
import { requireInt } from '../lib/require-int.mjs';
import { emit } from '../lib/seam-io.mjs';

// raw argument list: arg-contract flags need the spelling, and parseArgs collapses bare, empty and flag-shaped into one
const ARGV = process.argv.slice(2);

const ok = (o) => emit({ ok: true, ...o });

const fail = (reason, detail, hint) =>
  emit({ ok: false, reason, ...(detail ? { detail } : {}), ...(hint ? { hint } : {}) });

/**
 * Explain why a path cannot serve as a records directory.
 * It builds the text only: each refusal keeps its own literal reason and hint at its own `fail`.
 * `call` names the fs call that would follow the link, so the note says what would have gone wrong.
 * @param {string} label the path as the refusal names it
 * @param {import('node:fs').Stats} stat the path's `lstatSync`
 * @param {string} call
 * @returns {string}
 */
function notRealDirDetail(label, stat, call) {
  return `${label} exists and is not a real directory`
    + `${stat.isSymbolicLink() ? ` (it is a symlink, which ${call} would follow out of the planning root)` : ''}`
    + ' - move or remove it, then re-run';
}

/**
 * A directory flag resolved, and the refusal detail when it names nothing or something that is not a directory (else null).
 * It builds the text only: each command keeps its own literal reason and its own hint at its own `fail`.
 * @param {string} flag the flag's name, without the dashes @param {unknown} value what it was given
 * @returns {{abs: string, detail: string|null}}
 */
function dirFlag(flag, value) {
  const abs = resolvePath(String(value));
  let st = null;
  try { st = lstatSync(abs); } catch { /* refused by the caller */ }
  return { abs, detail: st && st.isDirectory() ? null : `--${flag} ${abs} is not a directory` };
}

/** Read a file or return null - absence is data here, never a crash. */
function read(file) {
  try { return readFileSync(file, 'utf8'); } catch { return null; }
}

/**
 * The one number --phase takes: 0, which names a task's work. Everything else is named by its sprint and story files.
 * It emits its own refusal and answers null, like fireIdentity, so the caller's arm is `if (!parsed) return;`.
 * @param {string} face the subcommand's spelling, which opens the detail @param {unknown} phase `opts.phase`, as the caller sent it
 * @returns {{raw: string, value: number} | null}
 */
function taskPhase(face, phase) {
  if (phase === '0') return { raw: '0', value: 0 };
  fail('bad-args', `${face} needs --sprint <file>, or --phase 0 for a task's work`,
    'name the work by its sprint file, with --story for a story, or pass --phase 0 for a task, then re-run - nothing was written');
  return null;
}
// `cadence-core/bin`, not this directory: its consumers swallow read failures, so a wrong level answers ok:true
// resolve and not join, so it stays the same normalized absolute path planning.mjs computed
const HERE = resolvePath(dirname(fileURLToPath(import.meta.url)), '..');

/**
 * Reads a JSON payload from `--payload <file>`, else stdin, and returns a discriminated result.
 * A parse failure and a real `null` payload used to look alike, so `merge` exited 0 having printed nothing.
 * `ok:false` means a refusal is already emitted, so the caller returns without a second one.
 * Empty input is `no-payload`, not `bad-payload`: handing over nothing and the wrong shape are different repairs.
 * @param {string|boolean} [file] `opts.payload`; stdin when undefined
 * @returns {{ok: true, value: any} | {ok: false}}
 */
function readJsonPayload(file) {
  let text;
  let where = 'stdin';
  if (file !== undefined) {
    // a valueless flag parses as boolean true, so refuse it here before it reaches readFileSync
    if (typeof file !== 'string' || !file.trim()) {
      fail('no-payload', '--payload needs a file path',
        'write the payload JSON to a file and name it: --payload <path>; this flag reads a file'
        + ' and never a value typed on the command line');
      return { ok: false };
    }
    where = file;
    text = read(file);
    if (text === null) {
      fail('no-payload', `${file} not found or unreadable`,
        'write the payload JSON to that path before re-running, or point --payload at the file that'
        + ' already holds it');
      return { ok: false };
    }
  } else {
    try { text = readFileSync(0, 'utf8'); }
    catch (e) {
      fail('no-payload', `stdin: ${e.message}`,
        'pipe the payload JSON into this command, or send it as a file with --payload <path> where'
        + ' the subcommand takes one');
      return { ok: false };
    }
  }
  if (!text.trim()) {
    fail('no-payload', `${where} is empty`,
      'put the payload JSON there and re-run - an empty payload is what a truncated or'
      + ' never-written findings file looks like, so check the step that was supposed to write it');
    return { ok: false };
  }
  try { return { ok: true, value: JSON.parse(text) }; }
  catch (e) {
    fail('bad-payload', e.message,
      'repair the JSON at the position the detail names - in the file, or in the step that wrote'
      + ' it - then re-run');
    return { ok: false };
  }
}

/**
 * `memory.backend` effective across the config layers (repo over global), plus the layer warnings.
 * Recall defaults to the builtin backend.
 * Warnings are returned, not surfaced: a torn layer reads as absent and flips a deliberate `none` back to `builtin`.
 */
function memoryBackend(dir) {
  const { config, warnings } = mergeLayers(join(dir, 'config.json'));
  return { backend: config?.memory?.backend ?? 'builtin', warnings };
}

// the schema row whose `values` array is each named ladder
// explicit map, no default branch: a fall-through gave risk-check the gate ladder for its surface list
const LADDER_ROWS = Object.freeze({
  gates: 'review.triggers.plan.gate',
  risk_surface_categories: 'review.triggers.risk_surface.surfaces',
});

/**
 * One ordered ladder, or undefined when it isn't a non-empty array of non-empty strings.
 * The `values` arrays of the LADDER_ROWS rows in schema order, gates weakest first; route.mjs depends on that.
 * It ignores CADENCE_CONFIG_SCHEMA: an env-supplied ladder would decide what a gate suggestion says to set.
 * An unreadable schema means no ladder, so the gate arm omits `proposed`, and nothing is ever substituted from memory.
 * @param {string} key
 * @returns {string[]|undefined}
 */
function routeLadder(key) {
  const ok = (ladder) => (Array.isArray(ladder) && ladder.length
    && ladder.every((g) => typeof g === 'string' && g) ? [...ladder] : undefined);
  const row = Object.prototype.hasOwnProperty.call(LADDER_ROWS, key) ? LADDER_ROWS[key] : null;
  if (!row) return undefined;
  try {
    const schema = JSON.parse(readFileSync(join(HERE, '..', 'config.schema.json'), 'utf8'));
    return ok(schema?.keys?.[row]?.values);
  } catch { /* unreadable schema: no ladder, and the omission says so */ }
  return undefined;
}

/** Most of a `git diff` we read. Oversize is a reported state (`checked:false`), never a throw with no answer. */
const RISK_DIFF_MAX_BUFFER = 32 * 1024 * 1024;

/**
 * A ref the caller stated, or null.
 * A leading `-` is refused: git would read it as an option, and the gate could be told to look at something else.
 * @param {any} raw
 */
function riskRef(raw) {
  if (typeof raw !== 'string') return null;
  const t = raw.trim();
  if (!t || t.startsWith('-')) return null;
  return t;
}

/**
 * One git read, and the only catch in this region, so the failure shape is built once.
 * redactUrl on the message because a git failure can carry a remote URL with credentials.
 * One wrapped catch also keeps the `planning-detail-sites` census where it stands.
 * @param {string[]} args
 * @returns {{ok: boolean, out: string, error: string}}
 */
function gitLine(args) {
  try {
    return {
      ok: true,
      out: execFileSync('git', args,
        { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim(),
      error: '',
    };
  } catch (e) {
    return { ok: false, out: '', error: redactUrl(e && e.message ? e.message : String(e)) };
  }
}

/**
 * One end of a range: the repository, and the commit id one caller ref names.
 * Separate because `risk-check`'s staged arms call it for a lone `--base`, and resolveRange must stay rev-only.
 * `error` opens with `base` or `head`, then the spelling, then git's message, so a refusal says which half to fix.
 * `^{commit}` makes a tag resolve to its commit and a ref naming no commit an error; a leading `-` is already refused.
 * `top` is probed here unless the caller resolved it; an unreadable toplevel fails with git's message, no end name.
 * @param {string} end @param {string} ref @param {string} [top]
 * @returns {{ok: boolean, top: string, id: string, error: string}}
 */
function resolveRef(end, ref, top) {
  let where = top;
  if (where === undefined) {
    const probe = gitLine(['rev-parse', '--show-toplevel']);
    if (!probe.ok) return { ok: false, top: '', id: '', error: probe.error };
    where = probe.out;
  }
  const r = gitLine(['-C', where, 'rev-parse', '--verify', `${ref}^{commit}`]);
  return r.ok
    ? { ok: true, top: where, id: r.out, error: '' }
    : { ok: false, top: where, id: '', error: `${end} ${ref}: ${r.error}` };
}

/**
 * The other end of a staged scope: the index's content identity.
 * The index is mutable, so keying on the base alone let `status` match a record over contents nothing ever scanned.
 * `git write-tree` names the contents and writes only a tree object, no ref or index change, so reporting can use it.
 * An index git can't name (unmerged entries) is a refusal whose error opens with `index`, since it has no identity.
 * `top` is the caller's resolved toplevel, so identity and diff come from one repository and one index file.
 * @param {string} top
 * @returns {{ok: boolean, id: string, error: string}}
 */
function resolveIndex(top) {
  const r = gitLine(['-C', top, 'write-tree']);
  return r.ok
    ? { ok: true, id: r.out, error: '' }
    : { ok: false, id: '', error: `index: ${r.error}` };
}

/**
 * The repository, and the commit ids a caller's two refs name.
 * Range identity is the commit pair, never the ref spelling, or a record from one HEAD satisfies a later, wider one.
 * An unresolvable ref is a refusal at both call sites, never a match.
 * `base` and `head` hold the id of the end that resolved and '' for the one that didn't; `error` names the failing end.
 * One shape, no `ok` union: CI typechecks with strict off, where JSDoc unions don't narrow and callers need casts.
 * `top` names the repository to resolve in, a clone's directory; left off, it is the current directory's toplevel.
 * @param {string} base @param {string} head @param {string} [top]
 * @returns {{ok: boolean, top: string, base: string, head: string, error: string}}
 */
function resolveRange(base, head, top) {
  const probe = top === undefined ? gitLine(['rev-parse', '--show-toplevel']) : { ok: true, out: top, error: '' };
  if (!probe.ok) return { ok: false, top: '', base: '', head: '', error: probe.error };
  const b = resolveRef('base', base, probe.out);
  const h = resolveRef('head', head, probe.out);
  return {
    ok: b.ok && h.ok,
    top: probe.out,
    base: b.id,
    head: h.id,
    // both failures joined, base first: told about one bad end, a caller fixes it and meets the second next run
    error: [b, h].filter((e) => !e.ok).map((e) => e.error).join('; '),
  };
}

/**
 * A call's `--repo`, judged: the root-relative directory of an ignored nested repository, as `story range --repo` judges it.
 * The value reaches `git -C`, so anything `nestedRepoOf` doesn't answer for that same directory is refused `bad-args`.
 * Absent is the project's own repository: `repo` and `top` come back null. A refusal is emitted here and answers `ok:false`.
 * One shape, as resolveRange has: strict is off in CI, where a JSDoc union doesn't narrow.
 * @param {string} face @param {string} dir the planning directory @param {any} opts
 * @returns {{ok: boolean, repo: string | null, top: string | undefined}}
 */
function judgeRepo(face, dir, opts) {
  if (!('repo' in opts)) return { ok: true, repo: null, top: undefined };
  const root = dirname(resolvePath(dir));
  const clone = typeof opts.repo === 'string' ? nestedRepoOf(root, `${opts.repo}/`) : null;
  if (clone === null || clone.ok === false || clone.repo !== opts.repo) {
    fail('bad-args',
      clone !== null && clone.ok === false
        ? `${face} --repo: git couldn't say whether ${JSON.stringify(opts.repo)} is an ignored nested repository: ${redactUrl(clone.detail)}`
        : `${face} --repo needs the root-relative directory of a nested repository the project ignores, got ${typeof opts.repo === 'string' ? JSON.stringify(opts.repo) : 'nothing'}`,
      'give --repo the directory of an ignored clone inside the project, like tests, or drop it for the project\'s own repository'
      + ' - nothing was recorded');
    return { ok: false, repo: null, top: undefined };
  }
  return { ok: true, repo: clone.repo, top: join(root, clone.repo) };
}

/**
 * A plan identity as one spelling: `trace append --plan` stores a string, `risk-check run` a number, so stringify both.
 * No plan keys to '' and is still carried, since an unidentified range isn't an exempt one. `corr` is stringified too.
 * @param {any} v
 */
const planKey = (v) => (v === undefined || v === null ? '' : String(v));

/**
 * The spelling `--trigger` and `--discriminator` may carry: the character set the on-disk REVIEW names already use.
 * No separator, no `.` (the `.json` suffix stays ours) and no leading `-`, so nothing later reads it as an option.
 */
const RECORD_TOKEN = /^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$/;

/**
 * A fire's sprint and story, judged, or null when it named neither: they stand where --phase and --task do, so each is
 * refused beside them. A sprint with no story is the sprint's own fire, the sprint review's, and its records are beside the
 * sprint's file; a story with no sprint is refused. A refusal is emitted here and answers `refused`; the one home of these
 * sentences. One shape, as resolveRange has: strict is off in CI, where a JSDoc union doesn't narrow.
 * @param {string} face @param {string} dir @param {any} opts
 * @returns {{refused: boolean, sprint: string, story?: string} | null}
 */
function fireStory(face, dir, opts) {
  if (opts.sprint === undefined && opts.story === undefined) return null;
  for (const flag of ['phase', 'task']) {
    if (opts[flag] !== undefined) {
      fail('bad-args', `${face} --sprint and --story take the place of --phase and --task, so --${flag} can't be given with them`,
        'name the fire by its sprint and story files, or by --phase 0 and --task for a task, never both - nothing was written');
      return { refused: true, sprint: '', story: '' };
    }
  }
  const judged = judgeSprintStory(dir, opts.sprint, opts.story);
  if (judged.ok === false) {
    fail('bad-args', `${face} ${judged.reason}`,
      'name a plain file inside the agile folder for each, with no space or comma in its path, and give --story only'
      + ' with --sprint - nothing was written');
    return { refused: true, sprint: '', story: '' };
  }
  return { refused: false, sprint: judged.sprint ?? '', story: judged.story };
}

/**
 * The identity a fire's artifact is filed under, validated once: phase as spelled, two tokens, re-arm round, two refs.
 * Shared because `adjudication` and `deferred record` write into one directory and could disagree on the fire.
 * It emits its own refusal and answers null, like readJsonPayload, so the caller's arm is `if (!id) return;`.
 * @param {string} face the subcommand's spelling, for every refusal's wording
 * @param {string} dir the planning directory, for the tree-aware spelling check
 * @param {any} opts
 * @returns {{n: string, trigger: string, discriminator: string, round: number,
 *            base: string, head: string, task?: string, story?: string} | null}
 *   `task` is only there when the fire named one. An agile fire carries `n` as its sprint's file, and `story` as its own
 *   when it is a story's: a sprint's fire has none, and `fireHome` reads `n` as the sprint's file.
 */
function fireIdentity(face, dir, opts) {
  // a fire names a sprint and a story, each a file, or --phase 0 and --task for a task's
  const agile = fireStory(face, dir, opts);
  if (agile && agile.refused) return null;
  const parsedPhase = agile ? { raw: agile.sprint } : taskPhase(face, opts.phase);
  if (!parsedPhase) return null;
  const n = parsedPhase.raw;

  const trigger = opts.trigger;
  const discriminator = opts.discriminator;
  for (const [flag, raw] of [['--trigger', trigger], ['--discriminator', discriminator]]) {
    if (typeof raw !== 'string' || !RECORD_TOKEN.test(raw)) {
      fail('bad-args',
        `${face} ${flag} reaches a FILENAME, so it takes letters, digits, _ and - `
        + 'only, opening with a letter or a digit and at most 64 characters - got '
        + `${typeof raw === 'string' ? JSON.stringify(raw) : 'nothing'}`,
        `re-send ${flag} spelled with those characters only - it becomes part of this artifact's`
        + ' filename, so nothing else can be stored; nothing was written');
      return null;
    }
  }

  // the re-arm round: without it a blocking re-arm's artifact replaces round one's, the record an auditor reads
  let round = 1;
  if ('round' in opts) {
    const parsedRound = intFlag(opts.round, 1,
      `${face} --round needs the re-arm round after it, a whole number of at `
      + 'least 1: --round 2',
      'send --round 2 for the first re-arm of this trigger, or leave the flag off for a first'
      + " fire - without it a re-arm would overwrite round one's record, which is the one an"
      + ' auditor reads');
    if (!parsedRound.ok) return null;
    round = parsedRound.value;
  }

  // both required, neither defaulted, like `risk-check run`: a defaulted head is a range the caller never stated
  const base = riskRef(opts.base);
  const head = riskRef(opts.head);
  if (!base || !head) {
    fail('bad-args', `${face} needs --base <ref> and --head <ref>, neither opening with \`-\``,
      `name both ends of the range this fire reviewed, as refs this repository can resolve, then`
      + ` re-run the ${face}`);
    return null;
  }

  // the task's home gets the same rail because it reaches a path
  let task;
  if ('task' in opts) {
    if (typeof opts.task !== 'string' || !RECORD_TOKEN.test(opts.task)) {
      fail('bad-args',
        `${face} --task reaches a DIRECTORY name, so it takes letters, digits, _ and - `
        + 'only, opening with a letter or a digit and at most 64 characters - got '
        + `${typeof opts.task === 'string' ? JSON.stringify(opts.task) : 'nothing'}`,
        're-send --task with the task slug spelled with those characters only - it addresses'
        + ` .planning/${tasksHome(dir).rel}/<slug>/ verbatim; nothing was written`);
      return null;
    }
    task = opts.task;
  }

  if (!agile && task === undefined) {
    fail('bad-args',
      `${face} --phase 0 is a task's number, and a task keeps its record beside the sibling REVIEW file under .planning/${tasksHome(dir).rel}/<slug>/`,
      'pass --task <slug> naming the task directory');
    return null;
  }

  return { n, trigger, discriminator, round, base, head, task, ...(agile ? { story: agile.story } : {}) };
}

/**
 * The directory a fire's artifact is written into, or null once the refusal is out.
 * It sits beside the sibling REVIEW file. A task names its own home, which must exist; a sprint's or a story's records
 * folder need not, and nothing is created here: the writer makes it on its first write.
 * @param {string} dir @param {string} n the sprint's file, or 0 for a task's fire
 * @param {string} what the artifact, for the refusal's wording
 * @param {string} [task] the task slug, when this fire is a task's
 * @param {string} [story] the story's file as the planning root names it, when this fire is a story's: its own records folder
 * @returns {string|null}
 */
function fireHome(dir, n, what, task, story) {
  // a sprint's own fire names no story or task, and `n` is its sprint's file
  if (task === undefined) {
    const file = story || n;
    // one already there must be real, since a link would carry the file out of the tree
    const sdir = storyRecordsDir(join(dir, file));
    const rel = fromRoot(dir, sdir);
    let sstat = null;
    if (realChain(dir, dirname(rel))) {
      try { sstat = lstatSync(sdir); } catch { /* not made yet */ }
    } else {
      fail('records-unusable', `${dirname(rel)}/ is not a real folder under ${dir}, so a write there could leave the tree`,
        'clear that path and re-run - nothing was written');
      return null;
    }
    if (sstat && !sstat.isDirectory()) {
      fail('records-unusable', notRealDirDetail(`${rel}/`, sstat, 'a write'),
        'clear that path and re-run - nothing was written');
      return null;
    }
    return sdir;
  }
  const { path, rel } = tasksHome(dir);
  const tdir = join(path, task);
  let tstat = null;
  if (realChain(dir, rel)) {
    try { tstat = lstatSync(tdir); } catch { /* absent is the answer, never a throw */ }
  }
  if (tstat && tstat.isDirectory()) return tdir;
  fail('no-task-dir',
    `${rel}/${task}/ is not a directory under ${dir} - the ${what} is written BESIDE the `
    + 'sibling REVIEW file, and a task keeps both under its own slug, so that directory has '
    + 'to exist already',
    `check the --task spelling first - it addresses ${rel}/${task}/ verbatim. A task that `
    + 'never wrote a PLAN.md has no directory: the inline path writes no plan, so a blocking '
    + 'gate there is settled by the user rather than recorded here');
  return null;
}

/**
 * A whole-number flag, or its refusal: `requireInt`, then a floor, then a `bad-args` refusal the caller words.
 * Emits its own refusal and answers `{ok: false}`, like firePayload, so the caller's arm is `if (!n.ok) return;`.
 * @param {unknown} raw @param {number|null} min the lowest accepted value, null for no floor
 * @param {string} detail @param {string} hint
 * @returns {{ok: true, value: number} | {ok: false}}
 */
function intFlag(raw, min, detail, hint) {
  const parsed = requireInt(raw);
  if (!parsed.ok || (min !== null && parsed.value < min)) {
    fail('bad-args', detail, hint);
    return { ok: false };
  }
  return parsed;
}

/**
 * A fire's `--payload`, read once. An absent flag is refused here, never fed to stdin: evaluateRow checks values and
 * not presence, and readJsonPayload with no argument would sit reading a stdin no gate site opens.
 * Emits its own refusal and answers `{ok: false}`, like readJsonPayload, so the caller's arm is `if (!p.ok) return;`.
 * @param {any} opts @param {string} detail @param {string} hint what the fire's own refusal says
 * @returns {{ok: true, value: any} | {ok: false}}
 */
function firePayload(opts, detail, hint) {
  if (opts.payload === undefined) {
    fail('bad-args', detail, hint);
    return { ok: false };
  }
  return readJsonPayload(opts.payload);
}

/**
 * The range a fire reviewed, resolved, or null once the refusal is out. An unresolvable range refuses, since a head
 * that can't be checked out can't be triaged.
 * `top` is a clone's directory, where its two refs resolve; left off they resolve where the call is made.
 * @param {string} n @param {string} base @param {string} head @param {string} [top]
 * @returns {ReturnType<typeof resolveRange> | null}
 */
function fireRange(n, base, head, top) {
  const range = resolveRange(base, head, top);
  if (range.ok) return range;
  emit({
    ok: false,
    reason: 'unresolved-range',
    phase: n,
    base,
    head,
    detail: range.error,
    hint: 'name a --base and --head this repository can resolve, then re-run this record',
  });
  return null;
}

/** What each fire's artifact holds and is called in its refusal: [held, noun]. */
const FIRE_TARGETS = {
  record: ['rulings', 'a record'],
  queue: ['deferred findings', 'a queue member'],
  review: ['survivors', 'a review file'],
};

/**
 * Refuses, and answers true, when the fire's target already exists: forgetting --round on a re-arm would silently
 * lose the first round. lstat, since a symlink at the target is already something there.
 * @param {string} dir the planning directory @param {string} file @param {number} round
 * @param {'record'|'queue'|'review'} kind
 * @returns {boolean}
 */
function fireTargetTaken(dir, file, round, kind) {
  let existing = null;
  try { existing = lstatSync(file); } catch { /* the ordinary case */ }
  if (!existing) return false;
  const [held, noun] = FIRE_TARGETS[kind];
  const detail = `${relative(dir, file)} already exists and holds round ${round}'s ${held} - this seam never overwrites ${noun}`;
  // a range-named target ends in its two shas: --round there would mint a `-r2` name the resolver never reads
  const rangeNamed = /-[0-9a-f]{7,40}-[0-9a-f]{7,40}\.[a-z]+$/.test(basename(file));
  const hint = rangeNamed
    ? 'this range was already fired, and a range-named fire is identified by its two ends, so do '
      + 'not pass --round: a re-arm fires over its own range, named by the --base and --head it '
      + 'passes'
    : 'a re-arm is a SECOND fire of the same trigger on the same plan: pass --round '
      + `${round + 1} so it lands beside round ${round} instead of replacing it`;
  if (kind === 'review') fail('review-exists', detail, hint);
  else fail('record-exists', detail, hint);
  return true;
}

/**
 * The directories a queue member may live in: `rel` is how an answer names it, `path` where it is on disk. The tasks folder is
 * one home, one directory per task, and `task` says so; each story's records folder is one more, holding its members directly,
 * with `fault` set where the agile folder couldn't be listed for them.
 * @param {string} dir the planning directory
 * @returns {{rel: string, path: string, task?: boolean, fault?: string}[]}
 */
function queueHomes(dir) {
  const home = tasksHome(dir);
  const stories = storyRecordsDirs(agileDir(dir));
  return [{ rel: home.rel, path: home.path, task: true },
    ...stories.dirs.map((path) => ({ rel: fromRoot(dir, path), path })),
    // a folder that couldn't be listed may hold members, so it rides as a home that says why it can't be read
    ...stories.failed.map((f) => ({ rel: fromRoot(dir, f.path), path: f.path, fault: f.error }))];
}

/** Is every component of `rel` under `dir` a real directory? lstat follows all but the last, so each is asked. */
function realChain(/** @type {string} */ dir, /** @type {string} */ rel) {
  let at = dir;
  for (const part of rel.split('/')) {
    at = join(at, part);
    let stat = null;
    try { stat = lstatSync(at); } catch { return false; }
    if (!stat.isDirectory()) return false;
  }
  return true;
}

/**
 * Every unadjudicated queue member under dir, and everything in its homes that couldn't be proven to hold none.
 * @param {string} dir the planning directory
 * @returns {{members: {phase: string, trigger: string, discriminator: string,
 *            round: number, path: string, findings: number}[],
 *            findings: number, unreadable: {path: string, detail: string}[]}}
 */
function readQueue(dir) {
  /** @type {{phase: string, trigger: string, discriminator: string, round: number, path: string, findings: number}[]} */
  const members = [];
  /** @type {{path: string, detail: string}[]} */
  const unreadable = [];
  // redactUrl on every message: a land refusal prints these, and they can carry a path nobody wants published
  const why = (/** @type {any} */ e) => redactUrl(e && e.message ? e.message : String(e));

  // one folder's members. `check` answers true to keep one, or the detail that lists it unreadable
  const readMembers = (/** @type {string} */ pdir, /** @type {string} */ where, /** @type {boolean} */ absentOk,
    /** @type {(id: {phase: string}) => true|string} */ check, /** @type {boolean} */ storyHome = false) => {
    /** @type {string[]} */
    let names;
    try { names = readdirSync(pdir); } catch (e) {
      // a story that wrote no record has no records folder, which is absence and not a fault
      if (absentOk && e && /** @type {any} */ (e).code === 'ENOENT') return;
      unreadable.push({ path: where, detail: why(e) });
      return;
    }
    const present = new Set(names);
    for (const name of names) {
      if (!isQueueName(name)) continue;
      const path = `${where}/${name}`;
      const file = join(pdir, name);
      let stat = null;
      try { stat = lstatSync(file); } catch (e) {
        unreadable.push({ path, detail: why(e) });
        continue;
      }
      if (!stat.isFile()) {
        unreadable.push({ path, detail: 'not a regular file - a symlink wearing a queue member\'s name is not a queue member' });
        continue;
      }
      let parsed;
      try { parsed = JSON.parse(readFileSync(file, 'utf8')); } catch (e) {
        unreadable.push({ path, detail: why(e) });
        continue;
      }
      const id = queueIdentity(name, parsed);
      if (!id.ok) {
        unreadable.push({ path, detail: id.detail });
        continue;
      }
      // supersession is one filename comparison, regular files only, or a link to anything could clear a queue
      const record = recordName(id.trigger, id.discriminator, id.round);
      const superseded = () => {
        if (!present.has(record)) return false;
        let rstat = null;
        try { rstat = lstatSync(join(pdir, record)); } catch { return false; /* unreadable is not superseded */ }
        if (!rstat.isFile()) return false;
        if (!storyHome) return true;
        // a story's folder is shared by every sprint it passes through, so only its own sprint's ruling clears it
        try { return JSON.parse(readFileSync(join(pdir, record), 'utf8'))?.phase === id.phase; } catch { return false; }
      };
      // a story's ruling clears its member before the sprint is judged, so a sprint file moved away unblocks no land
      if (storyHome && superseded()) continue;
      const kept = check(id);
      if (typeof kept === 'string') {
        unreadable.push({ path, detail: kept });
        continue;
      }
      if (!storyHome && superseded()) continue;
      members.push({
        phase: id.phase,
        trigger: id.trigger,
        discriminator: id.discriminator,
        round: id.round,
        path,
        findings: id.findings,
      });
    }
  };

  for (const home of queueHomes(dir)) {
    if (home.fault !== undefined) {
      unreadable.push({ path: `${home.rel}/`, detail: why(home.fault) });
      continue;
    }
    if (!home.task) {
      // readdirSync follows a link, so the folder is asked first, as a records folder is: a link would list files from outside the tree
      let sstat = null;
      try { sstat = lstatSync(home.path); } catch (e) {
        if (e && /** @type {any} */ (e).code === 'ENOENT') continue;
        unreadable.push({ path: `${home.rel}/`, detail: why(e) });
        continue;
      }
      if (!sstat.isDirectory()) {
        unreadable.push({ path: `${home.rel}/`, detail: 'a symlink or file where the records folder should be - not followed' });
        continue;
      }
      // the member's phase is the sprint its fire named, a file the agile folder holds as the planning root spells it
      readMembers(home.path, home.rel, true, (id) => {
        const sprint = agileFileJudge(dir, join(dir, id.phase));
        if (sprint.ok === false || sprint.rel !== id.phase) {
          return `queue member says phase ${id.phase} but that is not a sprint file the agile folder holds`;
        }
        return true;
      }, true);
      continue;
    }
    let entries;
    try { entries = readdirSync(home.path, { withFileTypes: true }); } catch (e) {
      // ENOENT is absence; anything else might hide one
      if (e && /** @type {any} */ (e).code === 'ENOENT') continue;
      unreadable.push({ path: `${home.rel}/`, detail: why(e) });
      continue;
    }
    for (const ent of entries) {
      const rel = `${home.rel}/${ent.name}`;
      // withFileTypes classifies the link, not its target: a symlink where a task's directory belongs is refused
      if (ent.isSymbolicLink()) {
        unreadable.push({ path: rel, detail: 'a symlink where a task directory should be - not followed' });
        continue;
      }
      // a regular file here holds no queue member, only a directory can
      if (!ent.isDirectory()) continue;
      // a task's member is a phase 0 fire, in the folder of the task it was fired for
      readMembers(join(home.path, ent.name), rel, false, (id) => (id.phase === '0'
        ? true : `queue member says phase ${id.phase} but sits in ${rel}/`));
    }
  }
  // sorted so a refusal prints the same list twice running
  members.sort((a, b) => a.path.localeCompare(b.path));
  unreadable.sort((a, b) => a.path.localeCompare(b.path));
  return { members, findings: members.reduce((n, m) => n + m.findings, 0), unreadable };
}

// refusal wording for the flags this script's rows declare: arg-contract names the flag and nothing else
// bad-args, never the missing-flag-value throw: this file has no e.seam catch arm, so that would read as internal
// only the spellings that already ship are listed; the rest compose from the flag's name and declared type
const FLAG_SENTENCES = {
  '--dir': 'needs a path after it: --dir <planning dir>',
  '--root': 'needs a path after it: --root <project root>',
  '--role': 'needs a role name after it: --role <name>',
  '--trigger': 'needs a trigger name after it: --trigger <name>',
};

/**
 * The sentence a refused flag carries, without its subcommand prefix.
 * The `-file` arm repeats lib/text-flag-file.mjs's wording exactly: the door refuses a bare `--<field>-file` first.
 * `spec` can be absent: a body may validate a flag its row doesn't declare.
 * @param {string} flag @param {{type: string}|undefined} spec @returns {string}
 */
function flagSentence(flag, spec) {
  const type = spec ? spec.type : 'string';
  if (FLAG_SENTENCES[flag]) return FLAG_SENTENCES[flag];
  if (flag.endsWith('-file')) return `needs a path after it: ${flag} <path>`;
  if (type === 'int') return 'needs a non-negative integer';
  return `needs a value after it: ${flag} <value>`;
}

/**
 * Composes the whole refusal detail for the flag the door refused.
 * A flag on the global `'*'` row has no subcommand prefix (`--dir needs a path after it`); others get one.
 * @param {string} key the subcommand key the words resolved to
 * @param {string} flag @returns {string}
 */
function argRefusal(key, flag) {
  const table = CONTRACTS['planning.mjs'];
  const global = table['*'][flag];
  const spec = global || (table[key] || {})[flag];
  return `${global ? '' : `${key} `}${flag} ${flagSentence(flag, spec)}`;
}

/**
 * A regular file's text under a size cap, or why it can't be had (`tooLarge` apart from the rest).
 * @param {string} file @param {number} cap
 * @returns {{text: string|null, why: string, tooLarge?: boolean}}
 */
function readCapped(file, cap) {
  const cannot = (/** @type {any} */ e) => ({ text: null, why: `cannot be read (${(e && e.code) || 'error'})` });
  let st;
  try { st = lstatSync(file); } catch (e) { return cannot(e); }
  if (!st.isFile()) return { text: null, why: 'is not a regular file' };
  if (st.size > cap) return { text: null, why: `is ${st.size} bytes, over the ${cap} byte cap`, tooLarge: true };
  try { return { text: readFileSync(file, 'utf8'), why: '' }; } catch (e) { return cannot(e); }
}

// one export list, so every body above stays byte-identical to what planning.mjs shipped
export {
  ARGV,
  RECORD_TOKEN,
  RISK_DIFF_MAX_BUFFER,
  argRefusal,
  dirFlag,
  fail,
  fireHome,
  fireIdentity,
  firePayload,
  fireRange,
  fireTargetTaken,
  intFlag,
  judgeRepo,
  memoryBackend,
  ok,
  planKey,
  read,
  readCapped,
  readQueue,
  realChain,
  resolveIndex,
  resolveRange,
  resolveRef,
  riskRef,
  routeLadder,
  taskPhase,
};
