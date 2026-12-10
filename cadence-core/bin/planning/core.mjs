// @ts-check
// planning/core.mjs - shared core of the planning seam: envelope helpers, shared readers and the refusal composers
// ok, fail and read live here once; planning.mjs can't export them because importing it runs the dispatch
// a helper moves here once two handler families reach it; a second copy elsewhere is what helper-census.test.mjs stops
'use strict';

import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync, existsSync, lstatSync } from 'node:fs';
import { basename, dirname, join, relative, resolve as resolvePath, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { recordName } from '../lib/adjudication-record.mjs';
import { CONTRACTS } from '../lib/arg-contract.mjs';
import { readFacts } from '../lib/codemap-facts.mjs';
import { entryFile, moduleState, partition } from '../lib/codemap-partition.mjs';
import { mergeLayers } from '../lib/config-merge.mjs';
import { nestedRepoOf } from '../lib/nested-repos.mjs';
import { isQueueName, queueIdentity } from '../lib/deferred-queue.mjs';
import { PLAN_FILE, planFilesIn, planFilesOf, planNumber } from '../lib/phase-plans.mjs';
import { classifyPhaseList, parseRequirements, parseUat, uatComplete } from '../lib/planning-files.mjs';
import { codemapDir, deferredDir, phaseRecordsDir, phaseReportsDir, recordsPath } from '../lib/planning-store.mjs';
import { agileDir, storyRecordsDir, storyRecordsDirs } from '../lib/agile-paths.mjs';
import { agileFileJudge, fromRoot, judgeSprintStory, onAgilePath, tasksHome } from '../lib/project-homes.mjs';
import { READS_FILE, isReadsRotationMarker } from '../lib/read-trace.mjs';
import { redactUrl } from '../lib/redact-url.mjs';
import { requirePhaseArg, requireInt } from '../lib/require-int.mjs';
import { parseCursor } from '../lib/state-cursor.mjs';
import { emit } from '../lib/seam-io.mjs';
import { manifestPath } from '../lib/test-seam.mjs';
import { isPlainObject } from '../lib/text-util.mjs';
import { appendEvent, renderTrace, TERMINAL } from '../lib/trace.mjs';

// raw argument list: arg-contract flags need the spelling, and parseArgs collapses bare, empty and flag-shaped into one
const ARGV = process.argv.slice(2);

const ok = (o) => emit({ ok: true, ...o });

const fail = (reason, detail, hint) =>
  emit({ ok: false, reason, ...(detail ? { detail } : {}), ...(hint ? { hint } : {}) });

/**
 * The detail for a carry or prune path that exists and is not a real directory, the symlink note included.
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
 * Refusal detail for a `--phase` spelling the two write faces can't honour, or null.
 * `cursor set` and `seed-reqs` write the numeric half, so with both `phases/1.1/` and `phases/1.10/`, 1.10 hit 1.1.
 * The rule is the round trip `String(value) === raw`: `1.10`, `1.0` and `01` are refused, `2`, `2.1` and `10` pass.
 * Neither face can name `phases/1.10/` any more, and that's the price.
 * @param {{raw: string, value: number}} parsed a `requirePhaseArg` success
 * @returns {string|null}
 */
function phaseSpellingRefusal(parsed) {
  const canonical = String(parsed.value);
  if (canonical === parsed.raw) return null;
  return `--phase "${parsed.raw}" is written here as phase ${canonical}, a different phase`
    + ` - send --phase "${canonical}", or rename phases/${parsed.raw}/ to phases/${canonical}/`;
}


// the phase-directory grammar: a bare integer or an `N.M` sub-phase, neither part zero-padded, no slug suffix
// checked and reported here, never resolved, so the seams don't have to learn `08-meteogram-legend`
// the fraction gets the same `[1-9]` lead: `1.01` is a padded `1.1` and `2.0` isn't a fraction at all
// not the `String(Number(x)) === x` round trip, which passes `1.01` and fails `1.10`, legalizing the wrong one
// lives in core because status and recall use it too; their looser `/^\d+(\.\d+)?$/` let `phases/08/` land under 8
const PHASE_DIR_NAME = /^[1-9]\d*(?:\.[1-9]\d*)?$/;

/**
 * Refusal detail for a `--phase` spelling a path-resolving face can't honour on this tree, or null.
 * The harm is the mixed callsite: asking for 1.10 reads `phases/1.10/` but the envelope says `phase: 1.1`.
 * Unlike `phaseSpellingRefusal` it's tree-aware: it refuses only when the canonical spelling already exists on disk.
 * A symlink at the canonical path counts as present, since a reader would find something there.
 * @param {string} dir the planning directory (`--dir`)
 * @param {{raw: string, value: number}} parsed a `requirePhaseArg` success
 * @returns {string|null}
 */
function phaseSpellingCollision(dir, parsed) {
  const canonical = String(parsed.value);
  if (canonical === parsed.raw) return null;
  let stat = null;
  try { stat = lstatSync(join(dir, 'phases', canonical)); }
  catch { /* absent is the answer, never a throw */ }
  if (!stat || !(stat.isDirectory() || stat.isSymbolicLink())) return null;
  return `--phase "${parsed.raw}" is written here as phase ${canonical}, and phases/${canonical}/`
    + ` already exists on this tree - two different phases - send --phase "${canonical}" for that`
    + ` one, or rename phases/${parsed.raw}/ to a spelling that does not normalize onto ${canonical}`;
}
/**
 * The one `--phase` check every path-resolving face runs first: parse it, then refuse a spelling that collides on this tree.
 * It emits its own refusal and answers null, like fireIdentity, so the caller's arm is `if (!parsed) return;`.
 * Each face keeps its own wording, passed in; the reason stays a literal here because the reason census reads it.
 * @param {string} face the subcommand's spelling, which opens the collision detail
 * @param {string} dir the planning directory (`--dir`)
 * @param {unknown} phase `opts.phase`, as the caller sent it
 * @param {string} needs the refusal detail for a missing or malformed phase
 * @param {string} needsHint the hint that goes with it
 * @param {string} collisionHint the hint for a spelling that collides
 * @returns {{ok: true, raw: string, value: number} | null}
 */
function phaseGuard(face, dir, phase, needs, needsHint, collisionHint) {
  const parsed = requirePhaseArg(phase);
  if (!parsed.ok) {
    fail('bad-args', needs, needsHint);
    return null;
  }
  const collision = phaseSpellingCollision(dir, parsed);
  if (collision) {
    fail('bad-args', `${face} ${collision}`, collisionHint);
    return null;
  }
  return parsed;
}
// `cadence-core/bin`, not this directory: its consumers swallow read failures, so a wrong level answers ok:true
// resolve and not join, so it stays the same normalized absolute path planning.mjs computed
const HERE = resolvePath(dirname(fileURLToPath(import.meta.url)), '..');

// the one path read outside --dir, resolved from the script and not the cwd, so it names the plugin that's running
// CADENCE_PLUGIN_MANIFEST overrides it only under the test seam, silently: this resolves before a warning can go out
const MANIFEST_PATH = manifestPath(join(HERE, '..', '..', '.claude-plugin', 'plugin.json'));

/**
 * The running plugin's version, or null when the manifest is unreadable, malformed or has none.
 * Never throws: it's provenance, and a statement about the run mustn't be able to sink the run.
 * @returns {string|null}
 */
function pluginVersion() {
  try {
    const v = JSON.parse(readFileSync(MANIFEST_PATH, 'utf8')).version;
    return typeof v === 'string' ? v : null;
  } catch { return null; }
}

// status from artifacts: no PLAN unplanned, PLAN planned, SUMMARY without a fully passed UAT executed, else complete
function derivePhases(dir, roadmapPhases) {
  return roadmapPhases.map((p) => {
    const pdir = join(dir, 'phases', String(p.n));
    // no dir -> unplanned
    const plans = planFilesIn(pdir) ?? [];
    const summary = existsSync(join(pdir, 'SUMMARY.md'));
    const uatText = read(join(pdir, 'UAT.md'));
    const uat = uatText ? parseUat(uatText) : null;
    let status = 'unplanned';
    if (plans.length) status = 'planned';
    if (summary) status = (uat && uatComplete(uat)) ? 'complete' : 'executed';
    return { ...p, plans, status, uat };
  });
}

// uat persistence: the script owns the invariants, the model owns the wording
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
 * One reader so `cmdRecall` and `cmdCiteCount` can't disagree on the off switch; unset means on (`builtin`).
 * Warnings are returned, not surfaced: a torn layer reads as absent and flips a deliberate `none` back to `builtin`.
 */
function memoryBackend(dir) {
  const { config, warnings } = mergeLayers(join(dir, 'config.json'));
  return { backend: config?.memory?.backend ?? 'builtin', warnings };
}

// one phase dir's plan files, conforming (`PLAN.md`, `PLAN-N.md`) apart from other `PLAN*.md`, which once went unseen
// `missing: true` flags an unreadable dir, or plan-overlap would read it as a clean pass and execute would run parallel
function listPlanFiles(pdir) {
  let entries;
  try { entries = readdirSync(pdir); }
  catch { return { plans: [], nonconforming: [], missing: true }; }
  const nonconforming = entries.filter((f) => !PLAN_FILE.test(f) && f.startsWith('PLAN') && f.endsWith('.md'));
  return { plans: planFilesOf(entries), nonconforming: nonconforming.sort() };
}

// one definition of "this plan's report says it is complete", since replay-check and status both decide from it
// `report` is relative to pdir, and the caller owns the `phases/<spelling>/` prefix: replay-check and status differ
/** Only the first line, trimmed: a `PLAN COMPLETE` quoted in a Note is prose about a status, not a claim of one. */
const firstLine = (body) => (body == null ? null
  : body.slice(0, body.indexOf('\n') === -1 ? undefined : body.indexOf('\n')).trim());

/**
 * @param {string} pdir the phase directory
 * @param {string[]} plans that directory's conforming plan filenames
 * @returns {{plan: string, k: number, report: string, exists: boolean,
 *   status: string|null, complete: boolean}[]}
 */
function readPlanReports(pdir, plans) {
  return plans.map((plan) => {
    const k = planNumber(plan);
    // the exact filename, never a plan-*.md glob: report-rotation mints plan-<k>.<n>.md siblings an old one would win
    const report = relative(pdir, join(phaseReportsDir(pdir), `plan-${k}.md`));
    const status = firstLine(read(join(pdir, report)));
    return { plan, k, report, exists: status !== null, status,
      complete: status === 'PLAN COMPLETE' };
  });
}

/**
 * What the Markdown and the phase folders say about a planning directory, read once: the roadmap classified, the phases
 * derived from their artifacts, each phase's plan reports, the requirement rows and the cursor. The state importer is the
 * one caller now: `status` reads the state file, and this is the derivation that builds it. It decides nothing about the directory itself; the caller owns
 * `no-planning-dir`, and a missing ROADMAP.md comes back as `{missing: true}` for each caller to answer its own way.
 * A roadmap that can't be parsed is `{refusal}` carrying the reason, detail, hint and (out of grammar) the issues.
 * `reqRows` is null when there is no REQUIREMENTS.md and `cursor` null when STATE.md is missing or off-grammar.
 * @param {string} dir the planning directory
 */
function readProject(dir) {
  const roadmapText = read(join(dir, 'ROADMAP.md'));
  if (roadmapText === null) return { missing: true };
  // an empty section is a derived closed milestone, not a parse failure
  const classified = classifyPhaseList(roadmapText);
  if (classified.state === 'no-section') {
    return { refusal: { reason: 'unparseable-roadmap', detail: 'no `## Phases` section in ROADMAP.md',
      hint: 'add a `## Phases` heading to ROADMAP.md, outside any code fence - a closed milestone'
        + ' is that heading with nothing under it, never a missing heading' } };
  }
  if (classified.state === 'out-of-grammar') {
    const first = classified.issues[0];
    return { refusal: { reason: 'unparseable-roadmap', detail: `line ${first.line}: ${first.text}`,
      issues: classified.issues,
      hint: 'rewrite each line listed in `issues` as `- [ ] **Phase <n>: <name>** - <description>`'
        + ' under `## Phases`, or move it out of that section' } };
  }
  const derived = derivePhases(dir, classified.phases);
  // each phase's reports are read once; the dir resolves through String(p.n) as derivePhases does
  const reportsOf = derived.map((p) => readPlanReports(join(dir, 'phases', String(p.n)), p.plans));
  const reqText = read(join(dir, 'REQUIREMENTS.md'));
  const cursorText = read(join(dir, 'STATE.md'));
  return {
    closed: classified.state === 'closed', derived, reportsOf,
    reqRows: reqText !== null ? parseRequirements(reqText) : null,
    cursor: cursorText !== null ? parseCursor(cursorText) : null,
  };
}

/**
 * The one `.planning/records/reads.jsonl` parse, shared by `cmdReads` and `trace suggest`, so the partial-tail rule lives once.
 * It reports `absent` and `unreadable` apart and decides nothing: `reads` fails on unreadable, `trace suggest` warns.
 * The rotation marker is dropped and reported as `rotated`, or it bills as a call and shows up as a phantom read.
 * @param {string} dir the planning directory
 * @returns {{status: 'ok'|'absent'|'unreadable', records: any[], file: string,
 *   rotated?: {file: string, ts: string}}}
 */
function readReadsRecords(dir) {
  const file = recordsPath(dir, READS_FILE);
  let text;
  try {
    text = readFileSync(file, 'utf8');
  } catch (e) {
    return { status: e && e.code === 'ENOENT' ? 'absent' : 'unreadable', records: [], file };
  }
  const records = [];
  /** @type {{file: string, ts: string}|null} */
  let rotated = null;
  for (const line of text.split('\n')) {
    const t = line.trim();
    if (!t) continue;
    // a truncated last line is skipped, not fatal: a hook appends this file and can be killed mid-write
    let parsed;
    try { parsed = JSON.parse(t); } catch { continue; /* partial line */ }
    if (isReadsRotationMarker(parsed)) {
      rotated = { file: String(parsed.file || ''), ts: String(parsed.ts || '') };
      continue;
    }
    records.push(parsed);
  }
  return { status: 'ok', records, file, ...(rotated ? { rotated } : {}) };
}

/**
 * Per-role dispatch-window ceilings the `window` arm falls back to when no config layer sets one.
 * `config.schema.json` is the source of truth; this map is here because the seam reads merged config, not the schema.
 * Change one place and not the other and the report disagrees with the row a user reads before setting the key.
 */
const DISPATCH_WINDOW_DEFAULTS = Object.freeze({
  'cad-planner': 200000,
  'cad-assumptions-analyzer': 150000,
  'cad-verifier': 100000,
  'cad-reviewer': 150000,
  'cad-executor': 200000,
  'cad-plan-checker': 75000,
});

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
 * Refused, never sanitized, because both reach a filename: a merely trimmed `--label` once escaped the tree.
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
        'name the fire by its sprint and story files or by --phase (and --task for a task), never both - nothing was written');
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
  // an agile fire names a sprint and a story, each a file, where a phase fire names --phase and a task fire --task
  const agile = fireStory(face, dir, opts);
  if (agile && agile.refused) return null;
  // before the token rails and fireHome, whose `no-phase-dir` names the right directory but neither fix
  const parsedPhase = agile ? { raw: agile.sprint } : phaseGuard(face, dir, opts.phase, `${face} needs --phase <N>`,
    `pass --phase <N> for the phase this fire belongs to, then re-run the ${face}`,
    `re-run the ${face} with one of those two spellings - nothing was written`);
  if (!parsedPhase) return null;
  // the caller's own spelling, as uatFile addresses a phase: only ever a path or a label, never arithmetic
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

  // the task's home gets the same rail because it reaches a path; absent is an ordinary phase fire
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

  // 0 is the task number, not a phase: `/cad-task` fires with it because no roadmap phase carries it
  // without this guard a task fire that forgot --task fell into the phase branch and a `phases/0/` took the record
  if (n === '0' && task === undefined) {
    fail('bad-args',
      `${face} --phase 0 is a TASK's number and resolves no phase home - a task keeps its `
      + `record beside the sibling REVIEW file under .planning/${tasksHome(dir).rel}/<slug>/`,
      'pass --task <slug> naming the task directory');
    return null;
  }

  // the converse: --task with a phase other than 0 filed under the slug and left the phase's REVIEW file unsettled
  // fireHome can't catch it: task is taken as the chosen home, and `0.1` is a phase since it's compared as spelled
  if (n !== '0' && task !== undefined) {
    fail('bad-args',
      `${face} --task is a TASK's home and --phase ${n} is a roadmap phase's - one fire cannot `
      + 'be both, and the record would land under the slug while the sibling REVIEW file under '
      + `phases/${n}/ stayed unsettled`,
      'a task fire passes --phase 0 with --task <slug>, because 0 is the one number no roadmap '
      + `phase carries; a phase fire passes --phase ${n} and no --task at all. Drop whichever of `
      + 'the two names the fire this is not');
    return null;
  }

  return { n, trigger, discriminator, round, base, head, task, ...(agile ? { story: agile.story } : {}) };
}

/**
 * The directory a fire's artifact is written into, or null once the refusal is out.
 * It sits beside the sibling REVIEW file, never in `<plandir>/records/reports/`, where lease-check exempts only one path.
 * A task names its own home (`tasksHome`'s), the only one tried; else `phases/<N>/records/`, then the carried queue's `<N>/`.
 * The phase must exist; its records folder need not, and nothing is created here: the writer makes it on its first write.
 * @param {string} dir @param {string} n the phase as the caller spelled it
 * @param {string} what the artifact, for the refusal's wording
 * @param {string} [task] the task slug, when this fire is a task's
 * @param {string} [story] the story's file as the planning root names it, when this fire is a story's: its own records folder
 * @returns {string|null}
 */
function fireHome(dir, n, what, task, story) {
  // a sprint's own fire names no story or task, and `n` is its sprint's file, which no phase spelling can be on this path
  const file = story || (!task && onAgilePath(dir) && agileFileJudge(dir, join(dir, String(n))).ok ? String(n) : '');
  if (file) {
    // like a phase's records folder: the writer makes it on its first write, and one already there must be real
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
  if (task) {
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
  for (const home of queueHomes(dir)) {
    if (!realChain(dir, home.rel)) continue;
    const hdir = join(home.path, String(n));
    let hstat = null;
    try { hstat = lstatSync(hdir); } catch { /* absent is the answer, never a throw */ }
    if (!hstat || !hstat.isDirectory()) continue;
    if (!home.inner) return hdir;
    // the phase's records folder is made by the writer on its first write; one that is already there must be real,
    // since a link would carry the file out of the tree
    const rdir = phaseRecordsDir(hdir);
    let rstat = null;
    try { rstat = lstatSync(rdir); } catch { /* not made yet */ }
    if (rstat && !rstat.isDirectory()) {
      fail('records-unusable', notRealDirDetail(`${home.rel}/${n}/${home.inner}/`, rstat, 'a write'),
        'clear that path and re-run - nothing was written');
      return null;
    }
    return rdir;
  }
  fail('no-phase-dir',
    `neither phases/${n}/ nor ${DEFERRED_REL}/${n}/ is a directory under ${dir} - the ${what} is `
    + 'written BESIDE the sibling REVIEW file, or beside the queue member a milestone close '
    + 'carried out of that phase, so one of the two has to exist already',
    `check the --phase spelling first - it addresses phases/${n}/ verbatim. If the milestone close `
    + `already carried this phase's queue out, run \`deferred carry --phase ${n}\`, which is what `
    + 'creates the second home');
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

/** A planning-relative path with forward slashes, the way an answer names a directory. */
const posixRel = (/** @type {string} */ p) => relative('.', p).split(sep).join('/');

/** Where the carried queue lives, relative to the planning directory (the write module decides). */
const DEFERRED_REL = posixRel(deferredDir('.'));

/** Where a phase keeps its records, relative to the phase directory (the write module decides). */
const PHASE_RECORDS_REL = posixRel(phaseRecordsDir('.'));

/**
 * The directories a queue member may live in: `rel` is how an answer names it, `path` where it is on disk.
 * Each holds one directory per phase; `inner` is the folder inside a phase's directory that holds its members, empty
 * for the carried queue, whose phase directory holds them directly. On the agile path the tasks folder is one home, one
 * directory per task, and `task` says so; each story's records folder is one more, holding its members directly, and
 * `story` says so, with `fault` set where the agile folder couldn't be listed for them.
 * @param {string} dir the planning directory
 * @returns {{rel: string, path: string, inner: string, task?: boolean, story?: boolean, fault?: string}[]}
 */
function queueHomes(dir) {
  // the agile path has no phases: a task's fire leaves its member in its task's folder, a story's in its records folder
  if (onAgilePath(dir)) {
    const home = tasksHome(dir);
    const stories = storyRecordsDirs(agileDir(dir));
    return [{ rel: home.rel, path: home.path, inner: '', task: true },
      ...stories.dirs.map((path) => ({ rel: fromRoot(dir, path), path, inner: '', story: true })),
      // a folder that couldn't be listed may hold members, so it rides as a home that says why it can't be read
      ...stories.failed.map((f) => ({ rel: fromRoot(dir, f.path), path: f.path, inner: '', story: true, fault: f.error }))];
  }
  return [{ rel: 'phases', path: join(dir, 'phases'), inner: PHASE_RECORDS_REL },
    { rel: DEFERRED_REL, path: deferredDir(dir), inner: '' }];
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
 * Every unadjudicated queue member under dir, and everything in the two homes that couldn't be proven to hold none.
 * One derivation for `deferred list` and `status`, so `/cad-land` and `/cad-progress` can't disagree on what's queued.
 * @param {string} dir the planning directory
 * @param {string|null} wantPhase a phase as the caller spelled it, or null for
 *   the whole tree
 * @returns {{members: {phase: string, trigger: string, discriminator: string,
 *            round: number, path: string, findings: number}[],
 *            findings: number, unreadable: {path: string, detail: string}[]}}
 */
function readQueue(dir, wantPhase) {
  /** @type {{phase: string, trigger: string, discriminator: string, round: number, path: string, findings: number}[]} */
  const members = [];
  /** @type {{path: string, detail: string}[]} */
  const unreadable = [];
  // redactUrl on every message: a land refusal prints these, and they can carry a path nobody wants published
  const why = (/** @type {any} */ e) => redactUrl(e && e.message ? e.message : String(e));

  // one folder's members. `check` answers whether to keep one: true, false to leave it out, or the detail that lists it unreadable
  const readMembers = (/** @type {string} */ pdir, /** @type {string} */ where, /** @type {boolean} */ absentOk,
    /** @type {(id: {phase: string}) => boolean|string} */ check, /** @type {boolean} */ storyHome = false) => {
    /** @type {string[]} */
    let names;
    try { names = readdirSync(pdir); } catch (e) {
      // a phase that wrote no record has no records folder, which is absence and not a fault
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
      if (!kept) continue;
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
    if (home.story) {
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
        return wantPhase === null || id.phase === wantPhase;
      }, true);
      continue;
    }
    let entries;
    try { entries = readdirSync(home.path, { withFileTypes: true }); } catch (e) {
      // ENOENT is absence (the carried queue only exists once a close carried something); anything else might hide one
      if (e && /** @type {any} */ (e).code === 'ENOENT') continue;
      unreadable.push({ path: `${home.rel}/`, detail: why(e) });
      continue;
    }
    for (const ent of entries) {
      if (wantPhase !== null && ent.name !== wantPhase) continue;
      const rel = `${home.rel}/${ent.name}`;
      // withFileTypes classifies the link, not its target: a symlink where a phase directory belongs is refused
      if (ent.isSymbolicLink()) {
        unreadable.push({ path: rel, detail: 'a symlink where a phase directory should be - not followed' });
        continue;
      }
      // a regular file here holds no queue member, only a directory can
      if (!ent.isDirectory()) continue;
      const pdir = home.inner ? join(home.path, ent.name, home.inner) : join(home.path, ent.name);
      const where = home.inner ? `${rel}/${home.inner}` : rel;
      // readdirSync follows a link, so the records folder is asked first: one link there would list files from outside the tree
      if (home.inner) {
        let istat = null;
        try { istat = lstatSync(pdir); } catch (e) {
          // a phase that wrote no record has no records folder, which is absence and not a fault
          if (e && /** @type {any} */ (e).code === 'ENOENT') continue;
          unreadable.push({ path: where, detail: why(e) });
          continue;
        }
        if (!istat.isDirectory()) {
          unreadable.push({ path: where, detail: 'a symlink or file where the records folder should be - not followed' });
          continue;
        }
      }
      // a member's phase must match its directory, or a hand move makes --phase narrow to a phase it doesn't claim;
      // a task's member is a phase 0 fire, in the folder of the task it was fired for
      readMembers(pdir, where, !!home.inner, (id) => (home.task ? id.phase !== '0' : id.phase !== ent.name)
        ? `queue member says phase ${id.phase} but sits in ${where}/` : true);
    }
  }
  // sorted so a refusal prints the same list twice running and the two homes interleave by phase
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
  '--step': 'needs a step name after it: --step <name>',
  '--reviewer': 'needs a reviewer name after it: --reviewer <name>',
  '--trigger': 'needs a trigger name after it: --trigger <name>',
};

/**
 * The sentence a refused flag carries, without its subcommand prefix.
 * The `-file` arm repeats lib/text-flag-file.mjs's wording exactly: the door refuses a bare `--<field>-file` first.
 * `spec` can be absent: the shared `trace append|close` body validates flags `trace close` doesn't declare.
 * @param {string} flag @param {{type: string}|undefined} spec @returns {string}
 */
function flagSentence(flag, spec) {
  const type = spec ? spec.type : 'string';
  if (FLAG_SENTENCES[flag]) return FLAG_SENTENCES[flag];
  if (flag.endsWith('-file')) return `needs a path after it: ${flag} <path>`;
  if (type === 'int' || type === 'cursor') return 'needs a non-negative integer';
  if (type === 'phase') return `needs a phase number: ${flag} <N>`;
  return `needs a value after it: ${flag} <value>`;
}

/**
 * The one refusal whose wording depends on the value, not the flag, so no declaration can state it.
 * `renumber` is integer arithmetic, so a well-formed decimal like 2.1 is a different repair from a bad value.
 * The decimal test is explicit: `requirePhaseArg` accepts `1` as readily as `2.1`, and `--at 1 --at` fired on it.
 * @param {string} key @param {string|undefined} raw @returns {string}
 */
function decimalRefusal(key, raw) {
  if (!key.startsWith('renumber ') || typeof raw !== 'string' || !raw.includes('.') || !requirePhaseArg(raw).ok) return '';
  // no seam removes a decimal phase, so remove names no command - only that it wrote nothing
  return key === 'renumber insert'
    ? 'renumber operates on integer phases; a decimal phase goes in with phase-entry add --phase N.M'
    : 'renumber operates on integer phases; refused, nothing was written';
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
  // every occurrence goes to the domain wording: evaluateRow names only the flag, and the decimal may not be first
  let domain = '';
  for (let i = 0; i < ARGV.length && !domain; i++) {
    if (ARGV[i] === flag) domain = decimalRefusal(key, ARGV[i + 1]);
  }
  if (domain) return domain;
  return `${global ? '' : `${key} `}${flag} ${flagSentence(flag, spec)}`;
}

/** The code map's folder name under the records directory, for the display paths an answer carries. */
const MAP_REL = posixRel(codemapDir('.'));
const INDEX_FILE = 'index.json';

// the index holds a row per tracked path and its symbols, so a big repository writes a big one. Measured on a file of
// `{},` repeated: 64 MiB parsed in 4.1 s at 2,049 MiB RSS, 128 MiB in 17.4 s at 4,044 MiB, and 256 MiB dumped core, an
// abort no catch sees. A scan never writes a larger one: it sheds the edges, then the symbols, and refuses if that is
// not enough. A larger file is a leftover or a clone's, a fresh cut for scan, and status and slice refuse it by name. An
// entry file is one module's, so it keeps the smaller limit
const MAX_INDEX = 128 * 1024 * 1024;
const MAX_ENTRY = 64 * 1024 * 1024;

/**
 * The stored index, or null. The map is derived, so an absent, oversized, torn or non-regular index means a fresh cut;
 * `tooLarge` says which of those it was, for status to name.
 * @param {string} map
 * @returns {{index: any, tooLarge: boolean}}
 */
function storedIndex(map) {
  const r = readCapped(join(map, INDEX_FILE), MAX_INDEX);
  if (r.text === null) return { index: null, tooLarge: r.tooLarge === true };
  try {
    return { index: JSON.parse(r.text), tooLarge: false };
  } catch {
    return { index: null, tooLarge: false };
  }
}

/**
 * One module's entry file, or null when it's absent, not a regular file, too big or won't parse: all of them read as unbuilt.
 * @param {string} map @param {string} entry
 */
function readEntry(map, entry) {
  const r = readCapped(join(map, entry), MAX_ENTRY);
  if (r.text === null) return null;
  try {
    return JSON.parse(r.text);
  } catch {
    return null;
  }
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

/**
 * Write the run's brackets. A worker whose dispatch is on the record gets only its terminal, so a retry after a half-written
 * pair closes it, and one with both is skipped. When the run's `<run id>-notice` bracket is already there, an earlier call
 * billed the run's totals and billing it per agent as well would count it twice, so none are written. The same holds the other
 * way: with any `<run id>-` agent bracket on the record, the notice bracket is not written on top of them.
 * @param {string} dir the planning directory
 * @param {string} phase @param {string} runId @param {{plan: string, dispatch: any, terminal: any}[]} list
 * @returns {{written: number, already: number, failed: {plan: string, reason: string}[]}}
 */
function writeBrackets(dir, phase, runId, list) {
  const events = renderTrace(dir, phase).events.filter((e) => e.family === 'lifecycle');
  const dispatched = new Set(events.filter((e) => e.event === 'dispatch').map((e) => String(e.plan)));
  const closed = new Set(events.filter((e) => TERMINAL.includes(e.event)).map((e) => String(e.plan)));
  const out = { written: 0, already: 0, failed: /** @type {{plan: string, reason: string}[]} */ ([]) };
  const billedAsTotals = dispatched.has(`${runId}-notice`);
  // the run file gone on a retry leaves only the notice's totals, and agents billed earlier already hold that spend
  const billedPerAgent = [...dispatched].some((p) => p.startsWith(`${runId}-`) && p !== `${runId}-notice`);
  for (const b of list) {
    if (closed.has(b.plan) || (billedAsTotals && b.plan !== `${runId}-notice`) || (billedPerAgent && b.plan === `${runId}-notice`)) { out.already += 1; continue; }
    for (const event of dispatched.has(b.plan) ? [b.terminal] : [b.dispatch, b.terminal]) {
      const r = appendEvent(dir, event);
      if (!r.written) { out.failed.push({ plan: b.plan, reason: r.reason || 'not-written' }); break; }
      if (event === b.terminal) out.written += 1;
    }
  }
  return out;
}

/**
 * The completion notice's run totals from the three `--notice-*` flags, or what is wrong with one. `codemap write` takes the same three.
 * @param {any} opts @param {string} seam the command's name, for the message
 * @returns {{ok: true, totals: {tokens?: number, turns?: number, duration_ms?: number}} | {ok: false, detail: string}}
 */
function noticeTotals(opts, seam) {
  /** @type {{tokens?: number, turns?: number, duration_ms?: number}} */
  const totals = {};
  for (const [flag, key] of [['notice-tokens', 'tokens'], ['notice-turns', 'turns'], ['notice-duration-ms', 'duration_ms']]) {
    if (!(flag in opts)) continue;
    const n = requireInt(opts[flag]);
    if (!n.ok || n.value < 0) return { ok: false, detail: `${seam} --${flag} needs a non-negative whole number` };
    totals[key] = n.value;
  }
  return { ok: true, totals };
}

/**
 * The stored map as `slice` reads it: the index with its checks, the current facts, each module's state and entry, and the
 * marks. A failure comes back as `error` instead of a refusal, so a seam that can do without a map reads it as no map.
 * @param {string} dir the planning directory
 * @returns {{error: {reason: string, message: string, hint: string}} | {index: any, states: Map<string, string>, entries: Map<string, any>, entryPath: (name: string) => string, current: Set<string>, marks: {edges_shed?: true, symbols_shed?: true}}}
 */
function readStoredMap(dir) {
  const root = dirname(resolvePath(dir));
  const map = codemapDir(dir);
  let real = false;
  try { real = lstatSync(map).isDirectory(); } catch { /* no map yet */ }
  const { index, tooLarge } = real ? storedIndex(map) : { index: null, tooLarge: false };
  if (tooLarge) {
    return { error: { reason: 'index-too-large', message: `the code map's index at ${join(map, INDEX_FILE)} is over ${MAX_INDEX / 1024 / 1024} MiB, so slice won't read it`,
      hint: 'run `planning.mjs codemap scan` to rebuild the map' } };
  }
  // the index comes from a file a clone can supply: every row has a path, and its symbols are objects
  const wellFormed = index && Array.isArray(index.rows) && Array.isArray(index.modules)
    && index.modules.every((/** @type {any} */ m) => m && typeof m.name === 'string' && Array.isArray(m.paths))
    && index.rows.every((/** @type {any} */ r) => isPlainObject(r) && typeof r.path === 'string'
      && (r.symbols === undefined || (Array.isArray(r.symbols) && r.symbols.every(isPlainObject))));
  if (!wellFormed) {
    return { error: { reason: 'no-index', message: `there is no code map at ${map}`, hint: 'run `planning.mjs codemap scan` first to build the map' } };
  }
  let current;
  try {
    current = readFacts(root);
  } catch {
    return { error: { reason: 'no-git', message: `${root} is not inside a git repository, so there is nothing to compare`,
      hint: 'run from the project\'s repository, or pass --dir naming its .planning directory' } };
  }
  // staleness is the way status takes it: the stored list placed against the files as they are now, each entry's built_from against current hashes
  const { modules } = partition(current, index.modules);
  const byPath = new Map(current.map((r) => [r.path, r]));
  /** @type {Map<string, string>} */
  const states = new Map();
  /** @type {Map<string, any>} */
  const entries = new Map();
  for (const m of modules) {
    const entry = readEntry(map, entryFile(m.name));
    const state = moduleState(m, entry, byPath);
    states.set(m.name, state);
    if (entry && (state === 'built' || state === 'stale')) entries.set(m.name, entry);
  }
  const base = `${basename(resolvePath(dir))}/${MAP_REL}`;
  /** @type {{edges_shed?: true, symbols_shed?: true}} */
  const marks = { ...(index.edges_shed === true ? { edges_shed: true } : {}), ...(index.symbols_shed === true ? { symbols_shed: true } : {}) };
  return { index, states, entries, entryPath: (name) => `${base}/${entryFile(name)}`, current: new Set(current.map((r) => r.path)), marks };
}

// one export list, so every body above stays byte-identical to what planning.mjs shipped
export {
  ARGV,
  DISPATCH_WINDOW_DEFAULTS,
  FLAG_SENTENCES,
  HERE,
  INDEX_FILE,
  MANIFEST_PATH,
  MAP_REL,
  MAX_ENTRY,
  MAX_INDEX,
  PHASE_DIR_NAME,
  RECORD_TOKEN,
  RISK_DIFF_MAX_BUFFER,
  argRefusal,
  decimalRefusal,
  derivePhases,
  dirFlag,
  fail,
  fireHome,
  fireIdentity,
  firePayload,
  fireRange,
  fireTargetTaken,
  flagSentence,
  intFlag,
  judgeRepo,
  listPlanFiles,
  memoryBackend,
  noticeTotals,
  notRealDirDetail,
  ok,
  phaseGuard,
  phaseSpellingCollision,
  phaseSpellingRefusal,
  planKey,
  pluginVersion,
  read,
  readCapped,
  readEntry,
  readJsonPayload,
  readPlanReports,
  readProject,
  readQueue,
  readReadsRecords,
  realChain,
  readStoredMap,
  resolveIndex,
  resolveRange,
  resolveRef,
  riskRef,
  routeLadder,
  storedIndex,
  writeBrackets,
};
