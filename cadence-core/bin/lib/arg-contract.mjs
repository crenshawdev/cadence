// @ts-check
// arg-contract.mjs - the one statement of what a seam CLI's flags may be, and the one evaluator that classifies them.
// Every bin wrote its own refusals and they disagreed: `planning.mjs status --dir ''` said ok:true about a tree
// nobody named while `git-branch.mjs tags --dir ''` refused the same spelling.
// A bin runs its row at its dispatch door, and arg-contract-adoption.test.mjs reddens on a refusal nothing carries out.
// Value grammar only: it never refuses an undeclared flag (the prose lint owns that) and owns no wording. Pure, no I/O.
'use strict';

import { flagValue, missingFlagValue } from './seam-input.mjs';
import { requireInt, requireCursorNumber, requirePhaseArg } from './require-int.mjs';
import { requirePlanKey } from './plan-key.mjs';

/**
 * Flattens a classifier's `{ok:true, <key>} | {ok:false}` union into the one flat shape this module speaks.
 * Not a JSDoc discriminated union: with `strict: false` in tsconfig.ci.json that pattern hit a TS2339.
 * @param {{ok: boolean}} r @param {string} [key] the accepted field's name
 * @returns {{ok: boolean, value: any}}
 */
function flat(r, key = 'value') {
  const any = /** @type {any} */ (r);
  return { ok: any.ok === true, value: any.ok === true ? any[key] : undefined };
}

/**
 * type -> the classifier that judges a present value. `boolean` is absent on purpose: its grammar is presence,
 * answered before this map is reached.
 * `phase` yields the caller's own trimmed spelling, not the parsed number, because a phase is a directory component
 * as well as a number and `String(Number('1.10'))` reads a different phase's directory.
 * @type {Record<string, (raw: string) => {ok: boolean, value: any}>}
 */
const CLASSIFIERS = {
  // non-blank, not just non-empty: `--root "   "` used to fall through to a `no-root` ENOENT, so planning.mjs trims too
  string: (raw) => ({ ok: raw.trim() !== '', value: raw }),
  int: (raw) => flat(requireInt(raw)),
  cursor: (raw) => flat(requireCursorNumber(raw)),
  phase: (raw) => flat(requirePhaseArg(raw), 'raw'),
  'plan-key': (raw) => flat(requirePlanKey(raw), 'key'),
};

/**
 * Applies one disposition. `raw` is the caller's own spelling, kept by `warn` and dropped by the other two.
 * The three words (refuse, warn, fallback) are the ones every shipped position already used; making every typed flag
 * refuse would reverse two of them.
 * `fallback` reads as absent without consulting the token: the old permissive reader took the next flag as a value
 * (`decide --branch --dir <p>` answered `--dir` as the branch name). helper-census.test.mjs pins this arm's body here.
 * @param {string} disposition @param {string} flag @param {string|undefined} raw
 * @returns {{ok: boolean, value: any, detail: string}}
 */
function dispose(disposition, flag, raw) {
  if (disposition === 'refuse') return { ok: false, value: undefined, detail: flag };
  // the value survives so the caller can name it in the warning and still resolve; no shipped row declares it today
  if (disposition === 'warn') return { ok: true, value: raw, detail: flag };
  return { ok: true, value: undefined, detail: '' };
}

/**
 * Classifies one occurrence of `flag` against its declaration. `tail` is `argv` sliced so that occurrence sits at
 * index 0, which lets `flagValue`, an indexOf reader that answers about the first spelling it finds, be consulted
 * per occurrence instead of re-spelled here. Absence isn't this function's: `tail` starts at an occurrence, so
 * `flagValue` never answers undefined there.
 * @param {string[]} tail @param {string} flag
 * @param {{required: boolean, type: string, value: string, bare: string}} spec
 * @returns {{ok: boolean, value: any, detail: string}}
 */
function evaluateOccurrence(tail, flag, spec) {
  let raw;
  try {
    raw = flagValue(tail, flag);
  } catch {
    return dispose(spec.bare, flag, undefined);
  }
  const parsed = CLASSIFIERS[spec.type](raw);
  if (!parsed.ok) return dispose(spec.value, flag, raw);
  return { ok: true, value: parsed.value, detail: '' };
}

/**
 * Classifies `flag`'s value in `argv` against its declaration. Absent and present-with-nothing-usable differ:
 * `flagValue` answers undefined only for an absent flag and throws for the missing, empty and flag-shaped spellings.
 * Here that throw becomes a classification, so this never throws; `requireFlag` is the throwing half.
 * Every occurrence is judged: `flagValue` reads the first but `parseArgs` keeps the last, so a repeated flag
 * (`cursor set ... --name valid --name`) once slipped past a `refuse` row. A refusal wins wherever it sits,
 * then a warning beats a clean one.
 * @param {string[]} argv the argument list, subcommand words included
 * @param {string} flag the flag as it is spelled on the command line (`--dir`)
 * @param {{required: boolean, type: string, value: string, bare: string}} spec
 * @returns {{ok: boolean, value: any, detail: string}} `ok:false` refuses; `detail` on `ok:true` is a warning
 */
export function evaluateFlag(argv, flag, spec) {
  // a boolean flag's grammar is presence: neither disposition can fire, and an absent one is false, not undefined
  if (spec.type === 'boolean') return { ok: true, value: argv.includes(flag), detail: '' };

  /** @type {{ok: boolean, value: any, detail: string}|undefined} */
  let first;
  /** @type {{ok: boolean, value: any, detail: string}|undefined} */
  let warned;
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] !== flag) continue;
    const r = evaluateOccurrence(argv.slice(i), flag, spec);
    if (!r.ok) return r;
    if (r.detail && warned === undefined) warned = r;
    if (first === undefined) first = r;
  }
  if (warned !== undefined) return warned;
  if (first !== undefined) return first;
  return spec.required
    ? { ok: false, value: undefined, detail: flag }
    : { ok: true, value: undefined, detail: '' };
}

/**
 * The same classification raised, not returned, for the seven bins whose dispatch ends in an `e.seam` catch arm.
 * They already read `--dir` through `flagValue`, so a declared row adds no control flow and no reason code.
 * planning.mjs, route.mjs and config.mjs hold no such arm: a throw there would surface as reason "internal", so
 * they use `evaluateFlag`. A `fallback` row never reaches the throw; a `warn` row would drop its diagnostic here.
 * @param {string[]} argv
 * @param {string} flag
 * @param {{required: boolean, type: string, value: string, bare: string}} spec
 * @returns {any} the accepted value, or `undefined` for an absent or
 *   fallback-dispositioned flag. Never returns on the refusing path.
 */
export function requireFlag(argv, flag, spec) {
  const r = evaluateFlag(argv, flag, spec);
  if (!r.ok) throw missingFlagValue(r.detail);
  return r.value;
}

/**
 * Binds a script's row table to `requireFlag` and hands back the lookup every dispatch reads its flags through:
 * the subcommand's own row first, then the `'*'` row. Pure, so it never emits; the refusal is the catch arm's.
 * @param {string[]} argv
 * @param {Record<string, Record<string, any>>} table one script's `CONTRACTS` row
 * @returns {(sub: string, name: string) => any}
 */
export function rowReader(argv, table) {
  return (sub, name) => requireFlag(argv, name, table[sub][name] || table['*'][name]);
}

/**
 * Resolves a script's leading positional words to the subcommand key its table is filed under.
 * The bare form (no words, or a first flag) is `''`, or `weight.mjs --root <path>` reports `unknown-subcommand`.
 * A second word counts only if the table declares the pair: `cursor set` is one key, `recall some query` is `recall`.
 * An undeclared key comes back as the first word, and the caller decides whether that's a refusal or a report.
 * @param {string[]} words the positional words, subcommand first
 * @param {Record<string, unknown>} table the script's `CONTRACTS` row
 * @returns {string} the table key, `''` for the bare form
 */
export function subcommandKey(words, table) {
  const [w1, w2] = words || [];
  if (!w1 || w1.startsWith('-')) return '';
  return w2 && table && Object.prototype.hasOwnProperty.call(table, `${w1} ${w2}`) ? `${w1} ${w2}` : w1;
}

/**
 * Applies a whole resolved row's value grammar to one argument list: the first refusal, or the accepted values.
 * A value door, not a presence door: it judges only the flags present and leaves a missing required one to the
 * bin that owns the wording, as review-provider.mjs does. So `required` is a fact the table states for bins that
 * read it, not a rule enforced here.
 * The `'*'` row goes first because planning.mjs refused a valueless `--dir` before it looked at its subcommand.
 * @param {string[]} argv the whole argument list, subcommand words included
 * @param {Record<string, Record<string, any>>} table one script's table
 * @param {string} key the subcommand key `subcommandKey` resolved
 * @returns {{ok: boolean, detail: string, values: Record<string, any>,
 *   warned: string[]}} `ok:false` refuses naming the flag; `values` are accepted flags, `warned` the raw `warn` ones
 */
export function evaluateRow(argv, table, key) {
  /** @type {Record<string, any>} */
  const values = {};
  /** @type {string[]} */
  const warned = [];
  const seen = new Set();
  for (const row of [table['*'], table[key]]) {
    for (const flag of flagNames(row)) {
      if (seen.has(flag)) continue;
      seen.add(flag);
      if (!argv.includes(flag)) continue;
      const r = evaluateFlag(argv, flag, row[flag]);
      if (!r.ok) return { ok: false, detail: r.detail, values, warned };
      if (r.detail) warned.push(r.detail);
      if (r.value !== undefined) values[flag] = r.value;
    }
  }
  return { ok: true, detail: '', values, warned };
}

/**
 * Answers the one presence question a `CONTRACTS` row can't state: does a flag's value oblige one of a set of others.
 * `evaluateRow` stays a value door; a conditional rule's diagnostic is exactly the flags it names.
 * Every occurrence of the conditioning flag is judged, since `parseArgs` keeps the last: `--event rearm --event
 * gate_pass` would walk a settle event past a door that decided on `rearm`.
 * Values compare untrimmed, and any one required flag satisfies the rule, not all.
 * @param {string[]} argv the whole argument list, subcommand words included
 * @param {Record<string, {when: string, is: string[], requires: string[]}>|undefined} table
 *   one script's presence rules
 * @param {string} key the subcommand key `subcommandKey` resolved
 * @returns {{ok: boolean, flag: string, value: string, requires: string[]}}
 *   `ok:false` names the flag, its value and the flags owed
 */
export function evaluatePresence(argv, table, key) {
  const pass = { ok: true, flag: '', value: '', requires: [] };
  const rule = (table || {})[key];
  if (!rule) return pass;
  /** @type {string|undefined} */
  let value;
  for (let i = 0; i < argv.length && value === undefined; i++) {
    if (argv[i] === rule.when && rule.is.includes(argv[i + 1])) value = argv[i + 1];
  }
  if (value === undefined) return pass;
  if (rule.requires.some((flag) => argv.includes(flag))) return pass;
  return { ok: false, flag: rule.when, value, requires: [...rule.requires] };
}

// --- the contract table: script -> subcommand -> flag -> grammar ------------
// Global flags allowed everywhere on a script sit under '*'.
// Every entry declares `required`, `type`, `value` and `bare`, none defaulted, so a missing field reddens in the test.
// The dispositions reproduce what ships and don't tidy it. A `boolean` row's are inert but declared `fallback` anyway.
// Every top-level script under cadence-core/bin needs a row, or the prose lint skips it.
export const CONTRACTS = {
  'planning.mjs': {
    '*': {
      // an empty --dir used to read as ./.planning, a tree nobody named, so --dir and --root refuse it everywhere
      '--dir': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    status: {},
    'cursor get': {},
    // --next-file carries --next's path for the two sites that compose a resume pointer, not a literal command
    'cursor set': {
      '--phase': { required: true, type: 'phase', value: 'refuse', bare: 'refuse' },
      '--status': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--next': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--next-file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--name': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--total': { required: false, type: 'cursor', value: 'refuse', bare: 'refuse' },
    },
    'phase-done': {
      '--n': { required: true, type: 'phase', value: 'refuse', bare: 'refuse' },
      '--reqs': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--undo': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
    'uat init': {
      '--phase': { required: true, type: 'phase', value: 'refuse', bare: 'refuse' },
      '--sources': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    'uat refresh': {
      '--phase': { required: true, type: 'phase', value: 'refuse', bare: 'refuse' },
    },
    // --fields-file carries the seven free-text fields as one JSON object; enum-validated flags get no file form
    'uat record': {
      '--phase': { required: true, type: 'phase', value: 'refuse', bare: 'refuse' },
      '--item': { required: true, type: 'int', value: 'refuse', bare: 'refuse' },
      '--result': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--reason': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--reported': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--severity': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--cause': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--fix': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--evidence': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--fields-file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--source': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--origin': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--criterion': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--job': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--commit': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    'uat merge': {
      '--phase': { required: true, type: 'phase', value: 'refuse', bare: 'refuse' },
      '--payload': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    'uat status': {
      '--phase': { required: true, type: 'phase', value: 'refuse', bare: 'refuse' },
    },
    audit: {},
    'criteria-coverage': {},
    // four bounds, not two: the context and roadmap criteria grammars have different ceilings
    'criteria-size': {
      '--phase': { required: false, type: 'phase', value: 'refuse', bare: 'refuse' },
      '--context-min': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      '--context-max': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      '--roadmap-min': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      '--roadmap-max': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
    },
    'plan-overlap': {
      '--phase': { required: true, type: 'phase', value: 'refuse', bare: 'refuse' },
    },
    // one phase's spine decisions as the D-NN lines /cad-context locks; a reader, so --phase is its only flag
    'spine-decisions': {
      '--phase': { required: true, type: 'phase', value: 'refuse', bare: 'refuse' },
    },
    // --rerun is the caller's override; presence is its whole grammar, so boolean plus fallback like every bare flag
    'replay-check': {
      '--phase': { required: true, type: 'phase', value: 'refuse', bare: 'refuse' },
      '--rerun': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
    'plan-size': {
      '--phase': { required: true, type: 'phase', value: 'refuse', bare: 'refuse' },
      '--max-reqs': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      '--max-tasks': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      '--max-bytes': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
    },
    // The read-back count: what retrieval put in front of the planner against what the produced plan cites. --payload
    // is a file, never inline JSON: a retrieval envelope carries verbatim prose with arbitrary quoting. Optional
    // because `memory.backend: none` leaves no envelope, and the seam qualifies the refusal by backend. --point is an
    // enum the declaration can't express, so the seam refuses other values in its own bad-args vocabulary.
    'cite-count': {
      '--phase': { required: true, type: 'phase', value: 'refuse', bare: 'refuse' },
      '--payload': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--point': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // --label-file is --label's path transport: an untagged close labels from the milestone name, which is repo content
    'milestone-prune': {
      '--label': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--label-file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--mode': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    'seed-reqs': {
      '--phase': { required: true, type: 'phase', value: 'refuse', bare: 'refuse' },
    },
    // no flags of its own: it rebuilds the state file of the planning directory --dir names
    'state-rebuild': {},
    // --plan-time is the same operation asked before an executor runs, against the plan's declared lease and the
    // census registry, not after the fact against the staged set. A flag, not a second word.
    'lease-check': {
      // --phase and --plan are `required: false` because exactly one of them and --sprint <file> with --story <file> names the
      // lease; the handler refuses neither, as it always has
      '--phase': { required: false, type: 'phase', value: 'refuse', bare: 'refuse' },
      '--plan': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      // the agile path's sprint and story, a file in the agile folder each: the lease is the story file's `files:`. The seam
      // refuses either with --phase or --plan, a sprint with no story, a story with no sprint, and a file the agile judge turns away
      '--sprint': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--story': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--plan-time': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
    // --out-dir is an existing directory: with it the brief is written there, without it the brief is composed and checked only;
    // --main-root is the main tree's root, an existing directory, which makes the head's plan, PROJECT.md and CONTEXT.md paths absolute;
    // --role names whose narrowed input to compose instead of the executor brief (phase: the planner, plan checker and a
    // whole-phase plan reviewer). Only the executor brief is one plan's, so --plan is not required here and the handler refuses its absence
    brief: {
      '--phase': { required: true, type: 'phase', value: 'refuse', bare: 'refuse' },
      '--plan': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      '--out-dir': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--main-root': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--role': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // a Seldon design folder read and mapped onto phases, never written; --first-phase is the number its first epic's phase takes.
    // --design is required and the handler refuses its absence, since this row only judges a value that is there.
    // --first-phase is `required: false` because exactly one of --first-phase <N> and --add names the first phase number,
    // an either-or the four fields can't state: --add reads it from the project's state, and the handler refuses both-or-neither.
    // --add is boolean, so both axes are fallback
    'design-read': {
      '--design': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--first-phase': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      '--add': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
    'detect-commands': {
      '--root': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the accepted testing policy's committed form; --root is the project root and copies detect-commands's row
    'test-policy render': {
      '--root': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // --base is read after --end-of-options so it can't act as a git option; a flag-shaped value is refused here too
    'test-policy check': {
      '--root': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--base': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // a valueless --commit, --wait or --phase refuses, or it would silently read as the flag being absent
    'test-policy ci-status': {
      '--root': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--commit': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--wait': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      '--phase': { required: false, type: 'phase', value: 'refuse', bare: 'refuse' },
    },
    // --answered carries the set a layer already holds, so /cad-config --surfaces reaches the same option rule
    'detect-surfaces': {
      '--root': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--answered': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    recall: {
      '--top': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
    },
    // The record a /cad-task run leaves under .planning/tasks/<slug>/, so recall and /cad-why can both reach it.
    // --slug is joined onto a directory path, so it's one path segment or nothing written. No declared type states
    // that, so the seam refuses in its own bad-args vocabulary through lib/task-record.mjs's predicate. --base and
    // --head are both required, as on risk-check run: a defaulted head is a range the caller never stated.
    'task-record': {
      '--slug': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--base': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--head': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--text': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--text-file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // --join ties each record to its dispatch bracket in trace.jsonl; off by default so existing envelopes don't change
    reads: {
      '--join': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
    // The detection the blocking risk_surface gate fires on, and the record that proves it ran. --surfaces narrows to
    // the project's set and refuses any token outside the eight. --base is required; a defaulted head is a range
    // nobody stated. --head is `required: false` because exactly one of --head <ref> and --staged names the scope, an
    // either-or the four fields can't state. risk-check run refuses both-or-neither. --staged is boolean, so both
    // axes are fallback.
    'risk-check run': {
      // --phase is `required: false` because exactly one of --phase <N> and --sprint <file> names the work; the seam refuses neither
      '--phase': { required: false, type: 'phase', value: 'refuse', bare: 'refuse' },
      // the agile path's sprint and story, a file in the agile folder each, standing where --phase and --plan do. The seam
      // refuses either with --phase or --plan, a story without its sprint, and a file the agile judge turns away
      '--sprint': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--story': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--plan': { required: false, type: 'plan-key', value: 'refuse', bare: 'refuse' },
      '--base': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--head': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--staged': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
      '--surfaces': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      // the ignored nested clone the range was made in, as `story range --repo` names it: the seam reads both refs and the diff there and refuses any other directory
      '--repo': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // The completion gate. --phase alone keeps plan-level matching; the optional named range (--plan --base plus
    // exactly one of --head and --staged) needs a record for that scope, so an earlier narrower range can't satisfy a
    // later one. --staged mirrors the run row; exactly-one is the seam's check.
    'risk-check status': {
      // --phase is `required: false` for the reason it is on `risk-check run`: a sprint stands in its place
      '--phase': { required: false, type: 'phase', value: 'refuse', bare: 'refuse' },
      // the sprint and story, as on `risk-check run`; the story takes --plan's place in the named range
      '--sprint': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--story': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--plan': { required: false, type: 'plan-key', value: 'refuse', bare: 'refuse' },
      // optional here, required on run: the named range is all-or-none and the seam owns that rule
      '--base': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--head': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--staged': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
      // the ignored nested clone the named range is read in, as on the run row; it goes with the named range, never the phase-wide answer
      '--repo': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // The adjudication record a blocking or adjudicated fire leaves beside its REVIEW-<trigger>-<discriminator>.md.
    adjudication: {
      // --phase is `required: false` because exactly one of --phase <N> and --sprint <file> names the fire; the seam refuses neither
      '--phase': { required: false, type: 'phase', value: 'refuse', bare: 'refuse' },
      // the agile path's sprint and story, a file each, standing where --phase and --task do: the record lands in the
      // story's own records folder. The seam refuses either with --phase or --task, a sprint with no story, and a file the judge turns away
      '--sprint': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--story': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--trigger': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--discriminator': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      // --base and --head are both required, as on risk-check run; the seam stores full ids, not the caller's spelling
      '--base': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--head': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      // --payload is a file, never inline JSON: it's verbatim reviewer text, and one unescaped quote in a heredoc
      // makes it unparseable after the adjudication is done
      '--payload': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      // --round is the blocking re-arm's round (capped at one). A re-arm reuses the discriminator, so without it
      // round two's record would replace round one's rulings. Optional, default 1, so an ordinary fire keeps the
      // REVIEW file's name.
      '--round': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      // --task names the task slug when a task fires, so the record lands in .planning/tasks/<slug>/, not in a
      // phase directory a task doesn't have (/cad-task has no phase). Optional: a phase fire passes nothing.
      '--task': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      // the ignored nested clone the range was made in: both refs, the citations and fix_file are read there, and the record still lands in the project
      '--repo': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // The adjudicated gate's REVIEW-<trigger>-<discriminator>.md: Markdown, six headings per survivor. --base and
    // --head ride the file's header; fireIdentity requires both, as it does for the record and the queue member.
    'review-file': {
      // --phase is `required: false` for the reason it is on `adjudication`: a sprint and a story stand in its place
      '--phase': { required: false, type: 'phase', value: 'refuse', bare: 'refuse' },
      '--sprint': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--story': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--trigger': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--discriminator': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--base': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--head': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      // a file, never inline: reviewer text carries arbitrary quoting
      '--payload': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--round': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      '--task': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      // the correction face: marks survivor <n> re-ruled, the payload then being {ruling, found} and not the survivors
      '--mark': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
    },
    // makes phases/<N>/records/ (or the carried queue's) when absent; nothing else, and a linked folder is refused
    'records-dir': {
      '--phase': { required: true, type: 'phase', value: 'refuse', bare: 'refuse' },
    },
    // A finished review-panel run to the record's payload and the review file's input. --run-file is the host's
    // `<session>/workflows/<run id>.json`, read whole because the completion notice cuts a long result short. --out-dir is
    // this run's scratch directory and must exist; the payload, the survivors and the kept answers land in it.
    // --answers-file is the main session's answers (voice, index, then a ruling and/or fix_commit, fix_file or overridden); each
    // call keeps what earlier ones were given in the out-dir, so a later answer replaces only its own finding's.
    'workflow-run': {
      // --phase is `required: false` because exactly one of --phase <N> and --sprint <file> names the run; the seam refuses neither
      '--phase': { required: false, type: 'phase', value: 'refuse', bare: 'refuse' },
      // the agile path's sprint, a file in the agile folder standing where --phase does; --plans and --plan-reads then take story keys
      '--sprint': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--run-file': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--out-dir': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--answers-file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      // --payload-ref is the fire's payload reference (step 2's), the read set every bracket carries: never empty.
      // The three --notice-* flags are the completion notice's run totals, billed as one bracket only when the run
      // file gives no per-agent rows. Whole numbers as the notice prints them, ungrouped.
      '--payload-ref': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--notice-tokens': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      '--notice-turns': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      '--notice-duration-ms': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      // --plans is an execute wave's plan numbers, comma-separated (1,2,3). With it the run is a wave however its file reads, and
      // every listed plan the file has no row for is closed as a checkpoint under its own key. Without it a wave is told by its file.
      '--plans': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      // --plan-reads is each per-plan reviewer's read set, `<k>=<path>,<input>` joined by `;`: that plan's reviewer and its
      // checkers bill those paths and every other bracket the payload reference. A malformed value refuses before any write.
      '--plan-reads': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // takes no flag beyond --dir: the root is its parent, so there is no second path to name
    'codemap scan': {},
    // --out-dir is an existing directory: with it, status also writes the launch file and one item file per module to read
    'codemap status': {
      '--out-dir': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // at least one is owed, which the handler enforces: a row can't state that, and a bare flag is no list
    'codemap slice': {
      '--files': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--symbols': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--terms': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // A finished code map run to the map's entries. --run-file is the host's `<session>/workflows/<run id>.json`, read whole.
    // --launch-file is the file `codemap status --out-dir` wrote, which the write compares each module's built_from with. The
    // three --notice-* flags are `workflow-run`'s, billed as one bracket only when the run file gives no per-agent rows. The
    // phase is always 0 and the read set is the index, so neither is a flag.
    'codemap write': {
      '--run-file': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--launch-file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--notice-tokens': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      '--notice-turns': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      '--notice-duration-ms': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
    },
    // the queue member a deferred gate leaves beside its REVIEW file: findings on disk, nothing ruled yet
    'deferred record': {
      // --phase is `required: false` for the reason it is on `adjudication`: a sprint and a story stand in its place
      '--phase': { required: false, type: 'phase', value: 'refuse', bare: 'refuse' },
      '--sprint': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--story': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--trigger': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--discriminator': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--base': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--head': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--payload': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--round': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      // --task is 4.5.1's story form, whose member sits beside its REVIEW file for the land there to read; the old path's
      // land walks the two phase homes only, so the handler refuses it on an old-path project
      '--task': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      // the ignored nested clone the range was made in: both refs resolve there, and the member still lands in the project
      '--repo': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // The queue as a whole: every member with no ADJUDICATION sibling, across both homes. --phase is optional here
    // because the writers name one fire and this reader answers about the tree. Present, it takes the phase type so
    // `2` and `2.1` hit the spelled directory.
    'deferred list': {
      '--phase': { required: false, type: 'phase', value: 'refuse', bare: 'refuse' },
    },
    // The carry a milestone close runs before milestone-prune deletes the phase directory. --phase is required with no
    // whole-tree form: a mistyped or absent flag that carried every phase would look like the one meant.
    'deferred carry': {
      '--phase': { required: true, type: 'phase', value: 'refuse', bare: 'refuse' },
    },
    // The risk_surface rulings a milestone close carries out before milestone-prune deletes the phase directory, so
    // land-cleanup.mjs gate still has records to derive its verdict from. --phase is required, as on `deferred carry`.
    'risk-carry': {
      '--phase': { required: true, type: 'phase', value: 'refuse', bare: 'refuse' },
    },
    'trace append': {
      // --phase is `required: false` because exactly one of --phase <N> and --sprint <file> names the work; the seam refuses neither
      '--phase': { required: false, type: 'phase', value: 'refuse', bare: 'refuse' },
      // the agile path's sprint and story, a file in the agile folder each, standing where --phase and --plan do. The seam
      // refuses either with --phase or --plan, a story without its sprint, and a file the agile judge turns away
      '--sprint': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--story': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--family': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--event': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      // --plan, --sha, --base and --detail fall back on both axes, the drop the shared body already performs. --step,
      // --reviewer, --trigger and --role refuse a bare flag: a bare --role once wrote a record that `trace render`
      // aggregated under the empty-string key.
      '--plan': { required: false, type: 'string', value: 'fallback', bare: 'fallback' },
      '--base': { required: false, type: 'string', value: 'fallback', bare: 'fallback' },
      '--sha': { required: false, type: 'string', value: 'fallback', bare: 'fallback' },
      '--detail': { required: false, type: 'string', value: 'fallback', bare: 'fallback' },
      // --detail-file is --detail's path transport: inline, $(...) runs inside a double-quoted shell word
      '--detail-file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--role': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      // --tokens falls back on the value axis alone, on both trace rows: the body takes a comma-grouped integer
      // (146,405, the form this plugin prints) and refuses a negative one, which is wider than `int`. Refusing
      // 146,405 once stranded a worker unpaired after the dispatch half was written. The bare axis refuses.
      '--tokens': { required: false, type: 'int', value: 'fallback', bare: 'refuse' },
      // --raised is the adjudicated arm's raised-finding count, so a 0-of-0 fire and a 0-of-9 one stop reading alike
      '--raised': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      // --survivors, --downgraded and --refuted are a fire's settled figures. --detail isn't a machine-join surface
      // (one trigger was spelled four ways), so this is the only structured route. The seam derives them from the
      // record's rulings, which is how it can recount and refuse a disagreeing receipt.
      '--survivors': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      '--downgraded': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      '--refuted': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      // --round names which round of a capped re-arm a receipt settles, so the recount reads that round's record
      '--round': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      // --read is one comma-separated value, never a repeated flag (parseArgs keeps the last); elements are verbatim
      '--read': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      // --read-file is --read's path transport, same comma grammar; not on close, since --read isn't either
      '--read-file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      // --step names the workflow step a coordinator marker marks; it stays off a worker bracket
      '--step': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      // --reviewer names the reviewer that ran a fire, so a cross-model and a subagent fire of one trigger differ
      '--reviewer': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      // --trigger names the trigger an event belongs to so a receipt joins its fire; risk-check status needs one
      '--trigger': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      // --anchor names the window a receipt settles, as the sha its own phase_start carried. lib/trace.mjs derives a
      // run's id off the phase's newest anchor, so a settlement after a re-anchor got the new window and could never
      // settle the old fire (GH-227). The value is the sha, never a whole correlation id. Refuses on both axes: a
      // blank anchor reads as "no anchor" while the caller believes the receipt was bound. risk-check status's range
      // check is what objects.
      '--anchor': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      // --authorization-id is the id of the human answer a receipt descends from, minted when the engineer answers. One
      // answer applied to two ranges is two receipts, and nothing said they came from one decision (GH-220). Refuses on
      // both axes, like --agent-id: a blank id reads as "no id" while the caller believes it was labelled.
      '--authorization-id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // The close half of a worker bracket. No --family or --event: the family is fixed to lifecycle in the seam and
    // the arm is inferred from --detail (present -> checkpoint, absent -> return). The inference reads the resolved
    // detail, so --detail-file selects checkpoint exactly as the inline form does.
    'trace close': {
      // --phase is `required: false` for the reason it is on `trace append`: a sprint stands in its place
      '--phase': { required: false, type: 'phase', value: 'refuse', bare: 'refuse' },
      // the agile path's sprint and story, a file in the agile folder each, standing where --phase and --plan do. The seam
      // refuses either with --phase or --plan, a story without its sprint, and a file the agile judge turns away
      '--sprint': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--story': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--plan': { required: false, type: 'string', value: 'fallback', bare: 'fallback' },
      '--role': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--tokens': { required: false, type: 'int', value: 'fallback', bare: 'refuse' },
      // --turns is the tool-call count off the same return as --tokens; close row only, like --raised on append
      '--turns': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      // --duration-ms is string, not int, like --tokens: the host prints "Done (N tool uses - X tokens - Ys)", so the
      // only copyable spelling is `1m 23s`. The real grammar (plain ms, or number-plus-unit terms) lives in the
      // shared body, which refuses anything outside it, so a typo appends nothing.
      '--duration-ms': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--detail': { required: false, type: 'string', value: 'fallback', bare: 'fallback' },
      '--detail-file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--reviewer': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      // the host's id for the worker this close belongs to; refuses like every join key, since a blank reads as "no id"
      '--agent-id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      // this dispatch did no work because it was already in HEAD. Structured, not a --detail: the close arm infers
      // checkpoint vs return from --detail being non-blank, so a replay note there would bill a finished dispatch as
      // unusable. It rides the event only when true, so an ordinary close writes the bytes it always did.
      '--replay': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
    // --events asks for the raw event array; the default is paired brackets plus the outcome events, in fewer bytes
    'trace render': {
      '--phase': { required: false, type: 'phase', value: 'refuse', bare: 'refuse' },
      '--events': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
    'trace suggest': {
      '--phase': { required: false, type: 'phase', value: 'refuse', bare: 'refuse' },
    },
    // The dispatch-window report: --phase alone, and the absence of every other flag is the point. The ceilings are
    // config (the six workflow.max_dispatch_tokens.<role> keys), so a flag naming a role or number would be a second,
    // un-layered way to set one and the report would disagree with the project's own bound. --phase only scopes which
    // brackets are read.
    'trace window': {
      '--phase': { required: false, type: 'phase', value: 'refuse', bare: 'refuse' },
    },
    'trace ignore': {
      '--root': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--check': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
    // --file overrides <dir>/CAPTURE.md for the global queue; no --section, or bullets land outside the recall walk
    capture: {
      '--kind': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--text': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--text-file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--phase': { required: false, type: 'phase', value: 'refuse', bare: 'refuse' },
      '--file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the read side of the same file, same --file override; no flag can hide a section, which is what lost five bullets
    'capture-sections': {
      '--file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the health verdict over the same file; no flag names the bound, it's planning.max_capture_bullets
    'capture-check': {
      '--file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    'debt-harvest': {
      '--root': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    'renumber insert': {
      '--at': { required: true, type: 'int', value: 'refuse', bare: 'refuse' },
      '--dry-run': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
    'renumber remove': {
      '--n': { required: true, type: 'int', value: 'refuse', bare: 'refuse' },
      '--dry-run': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
    // name and description are caller text, so each has a -file form; add needs both, edit at least one, the seam says which
    'phase-entry add': {
      '--phase': { required: true, type: 'phase', value: 'refuse', bare: 'refuse' },
      '--name': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--name-file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--description': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--description-file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    'phase-entry edit': {
      '--phase': { required: true, type: 'phase', value: 'refuse', bare: 'refuse' },
      '--name': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--name-file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--description': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--description-file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // exactly one of --phase and --defer per call, which a row can't state, so the seam refuses neither-or-both
    'req-row': {
      '--id': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--phase': { required: false, type: 'phase', value: 'refuse', bare: 'refuse' },
      '--defer': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
  },
  'config.mjs': {
    '*': {},
    validate: {
      '--file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--global': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
    // check takes --global to inspect the write-time refusal; no --file row, since the question is the global layer
    check: {
      '--global': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
    set: {
      '--file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--global': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
    // unset picks its layer as set does and needs a row because optFile reads it; its keys are positional words
    unset: {
      '--file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--global': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
    // --global is on every face that takes a file; it was live on get but undeclared, and no prose spelled it
    get: {
      '--file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--global': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
    // --walk narrows the read to the keys that hold a `question`; bare `keys` still returns the whole map
    keys: {
      '--walk': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
    // read-only: takes the key=value tokens `set` takes and no flag, since each key's own target decides the file
    preview: {},
    // the sentence match's read of every setting's text and value in force; no flag, the repo is the cwd
    catalog: {},
    // the menu's read of where each setting's value comes from; the repo is the cwd, a group name or a dotted key narrows it
    layers: {
      '--group': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--advanced': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
      '--key': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
  },
  'git-branch.mjs': {
    '*': {
      '--dir': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    decide: {
      // --branch, --base, --remote, --merged and --version fall back on the bare form: their seams answer `|| fallback`
      '--branch': { required: false, type: 'string', value: 'fallback', bare: 'fallback' },
    },
    // The read-only tags arm. No flags of its own: --dir is both where the question is asked from and the project
    // root the answer must belong to, so a second flag would ask one without the other.
    tags: {},
  },
  'git-publish.mjs': {
    '*': {
      '--dir': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    publish: {
      '--remote': { required: false, type: 'string', value: 'fallback', bare: 'fallback' },
    },
    'verify-publish': {
      '--remote': { required: false, type: 'string', value: 'fallback', bare: 'fallback' },
    },
    reap: {
      '--branch': { required: false, type: 'string', value: 'fallback', bare: 'fallback' },
    },
    authorized: {},
    // a valueless flag refuses here by name; a missing one or a wrong shape is decideRequest's, with its gate's hint
    open: {
      '--forge': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--base': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    merge: {
      '--forge': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--sha': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--index': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
  },
  'land-cleanup.mjs': {
    '*': {
      '--dir': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    cleanup: {
      '--branch': { required: false, type: 'string', value: 'fallback', bare: 'fallback' },
      '--base': { required: false, type: 'string', value: 'fallback', bare: 'fallback' },
      '--merged': { required: false, type: 'string', value: 'fallback', bare: 'fallback' },
    },
    gate: {},
  },
  // forge.mjs decides where issue writes go and issue-check.mjs reads that back at land; --dir is spelled alike on both
  'forge.mjs': {
    '*': {
      '--dir': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // detect stays the first non-'*' key: arg-contract-adoption.test.mjs tests the global --dir through it
    detect: {},
    // The create face. Both selectors refuse on both axes: a valueless --provider would look up undefined, a
    // valueless --repo would name no repository, and this is the one subcommand here that mutates a forge.
    // --confirmed is `required: false` here and enforced in the seam, whose refusal names the confirmation the caller
    // owes the user. --remote-url is required by the provider, not the row, so the seam says which arm; a valueless
    // one would point origin at nothing.
    create: {
      '--provider': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--repo': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--confirmed': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
      '--remote-url': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
  },
  'issue-check.mjs': {
    '*': {
      '--dir': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    check: {
      '--base': { required: false, type: 'string', value: 'fallback', bare: 'fallback' },
      // --timeout-ms falls back on a malformed value too: that seam never fails a land or makes an unbounded call
      '--timeout-ms': { required: false, type: 'int', value: 'fallback', bare: 'fallback' },
    },
  },
  // The filing seam. Both faces take the same flag with the same grammar, and the row is written twice, not hoisted
  // into '*': a third face without --payload would have to un-declare it. --payload refuses on both axes: it names
  // the file the whole answer is read from, and no fallback could be right.
  'issue-filing.mjs': {
    '*': {
      '--dir': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    unfixed: {
      '--payload': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    file: {
      '--payload': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
    },
  },
  'release-bump.mjs': {
    '*': {
      '--dir': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    bump: {
      // --version falls back on a bare spelling; --date refuses it, or a valueless --date would silently date today
      '--version': { required: false, type: 'string', value: 'refuse', bare: 'fallback' },
      '--date': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
  },
  'route.mjs': {
    '*': {},
    resolve: {
      '--role': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--attempt': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
      '--file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      // refuses on both axes, reversed from warn when this flag became a risk-floor input: the old disposition
      // answered a typo by flooring off the cursor's phase, a different phase's files, with nothing in the bundle to
      // notice it. An absent flag still falls to the cursor: this is a value door.
      '--phase': { required: false, type: 'phase', value: 'refuse', bare: 'refuse' },
      '--bracket-read': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--bracket-plan': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      // --plan narrows the risk floor's scope from the phase's union to one plan, which is what an executor dispatch
      // floors on. It refuses on both axes, unlike --bracket-plan: a valueless one would silently take the phase
      // union for a caller asking about one plan. It's a separate flag because --bracket-plan is the trace worker
      // key, the role name for every non-executor dispatch, which can't tell a phase-scoped role from a plan key
      // naming no file.
      '--plan': { required: false, type: 'plan-key', value: 'refuse', bare: 'refuse' },
      // the config preview resolves twice over a scratch copy: --no-record keeps both trace appends out of the real
      // run record, and --planning-root keeps the phase, plans and floor on the real tree while --file names the copy
      '--no-record': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
      '--planning-root': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      // the agile path's phase and plan: a file in the agile folder each. They refuse on both axes, as --phase and --plan do, and
      // a story needs its sprint; the bin refuses either with --phase or --plan, and a story with --bracket-plan
      '--sprint': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--story': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the prefixed name for the two reviews that resolve no routing: they dispatch the base cad-reviewer
    'agent-type': {
      '--stem': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
    },
  },
  'worktree-base.mjs': {
    '*': {
      '--dir': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    resolve: {},
  },
  'review-provider.mjs': {
    '*': {
      '--key-file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // --trigger rides the provider trace event so a cross-model fire joins its trigger. Review-only: consults have none
    // --sprint and --story are route.mjs resolve's: the files an agile call records under, and a story needs its sprint
    review: {
      '--provider': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--model': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--effort': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--payload': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--trigger': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--sprint': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--story': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    consult: {
      '--provider': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--model': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--effort': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--payload': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--sprint': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--story': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    'detect-models': {
      '--provider': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
    },
  },
  'weight.mjs': {
    '*': {
      '--root': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // '' is the bare form, `weight.mjs --root <path>`: without it the prose lint reads the first flag as the subcommand
    '': {},
    resident: {
      '--command': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--role': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // no flags of its own, `--root` is the '*' row's; the row is here so the prose lint knows the word
    paths: {},
  },
  // self-verify.mjs has no subcommand, so it carries a bare row like the hooks below; the prose lint checks its flags
  'self-verify.mjs': {
    '*': {
      '--root': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    '': {},
  },
  // git-guard.mjs is the commit hook: input on stdin, no flags, so the bare form allows none
  'git-guard.mjs': {
    '*': {},
    '': {},
  },

  // read-trace.mjs is the PostToolUse recorder: stdin input, no flags and no subcommand, like git-guard.mjs
  'read-trace.mjs': {
    '*': {},
    '': {},
  },
  // subagent-trace.mjs is the SubagentStop hook that closes a bracket the orchestrator opened; empty like the others
  'subagent-trace.mjs': {
    '*': {},
    '': {},
  },
  // skim.mjs takes a file as its positional argument, never a subcommand, so the bare row carries the whole flag set
  'skim.mjs': {
    '*': {},
    '': {
      '--stats': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
      '--no-numbers': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
  },
  // clear-point.mjs takes the next command as its positional argument, never a subcommand, or --agile alone
  'clear-point.mjs': {
    '*': {},
    '': {
      '--agile': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
  },
  // check takes only --dir, and start adds --expect: a start needs no design, and it writes no release; the epic, story and sprint calls add their payload, id and story
  'agile.mjs': {
    '*': {
      '--dir': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    check: {},
    // --expect is the digest check answered: a start refuses a project that has changed since
    start: {
      '--expect': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    'stage-switch': {},
    // converts a project the 4.5.x agile path made (layout 2), once; a stopped run is finished by the next
    convert: {},
    // the setup questions still open, read-only, so /cad-agile can ask them before it writes anything
    setup: {},
    // the next step /cad-next takes, read-only, and a refusal while a setup question is open
    step: {},
    // makes the release branch from main, or reuses it; writes nothing under the planning folder
    'release-branch': {},
    // what a release cut now would ship (D-13) and the requirements it ships and leaves open, read-only
    'release gather': {},
    // a release's notes (D-11), read-only, rendered from its stored record; the version is --version
    'release notes': {
      '--version': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the release's record (D-11), written on the release branch; the version is --version, exactly as typed
    'release write': {
      '--version': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the release's merge into main (D-16); the version is --version, exactly as typed, and nothing is pushed
    'release merge': {
      '--version': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the release's annotated tag on its merge commit (D-17); the version is --version
    'release tag': {
      '--version': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the release branch's move to the tagged commit (D-12); the version is --version
    'release forward': {
      '--version': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the record calls: a payload is the JSON file holding the record's content fields, an id the record named. Not required
    // here: a call with two of these would refuse on whichever is read first, so agile.mjs names the missing one itself
    'epic add': {
      '--payload': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the epic intake: one epic and its rough items, from a payload of the epic's name, outcome and items or from a Seldon design folder (--brief);
    // exactly one of the two, which agile.mjs checks itself since a row can't say "one of"; the new epic's ID is the script's pick
    'epic intake': {
      '--payload': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--brief': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    'epic show': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the user's close of an epic: the one call that moves it from open to done
    'epic close': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    'story add': {
      '--payload': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    'story edit': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--payload': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    'story show': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // --sprint is a sprint's number (1, 2, ...), not the sprint file planning.mjs's seams take under that name; only a send-back to ready reads it
    'story move': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--to': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--sprint': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the verifier's result for a story in review (D-27): --payload is one JSON object {"built", "lines": [{"line", "ruling", "showed"}]}. "built" is the story's last
    // commit as the dispatch gave it (the last of its last range, "" when it has none), so a result written for an earlier build is refused. "lines" holds one entry
    // for each acceptance line in the record's order. "line" is the acceptance line's text as the verifier was given it, "ruling" is "pass" or "fail", "showed" is
    // what the check showed. The call writes the story's result and moves it: to done when every ruling is pass, back to in-progress when one is fail
    'story result': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--payload': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the hold (D-31): --id is a ready story of an open sprint and --why the reason it is held for the sprint's review, as text; the story stays ready
    'story hold': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--why': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      // --why's path transport: a reason drawn from agent output rides a file, since $(...) inside a double-quoted shell word runs before Node starts
      '--why-file': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the hold's lift: --id is a held story whose fix needed no split; held is emptied and nothing else changes
    'story unhold': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // what one role reads for a story (D-19): --id the story, --sprint the sprint that lists it, --role story, executor or verifier; --out-dir is where the file is written
    // (outside the agile folder, none means compose and check only) and --main-root the main tree's root, which makes the paths it names absolute there
    'story brief': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--sprint': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--role': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--out-dir': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--main-root': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the story's plan size (D-19): --max-tasks and --max-bytes are the ceilings the caller already resolved, whole numbers; a ceiling left out is not compared
    'story size': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--max-tasks': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--max-bytes': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the split names the story as --id and holds its parts, and the rev its show gave, in the payload
    'story split': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--payload': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the story's commits: --first and --last are the commits a build started from and ended at, --start opens a main-tree build's range at the sprint branch's tip, --expect-first and --expect-token make a close refuse when the open range starts elsewhere or is another start's, --repo names the ignored nested clone the commits were made in
    'story range': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--first': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--last': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--start': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
      '--expect-first': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--expect-token': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--repo': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // a sprint's number is --id, and the story it takes is --story
    'sprint add': {
      '--payload': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    'sprint add-story': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--story': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    'sprint show': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // fix-inside in one write (D-39): the sprint's number is --id and --payload the fix story, as `story add` takes it without an epic
    'sprint fix-story': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--payload': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    'sprint move': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--to': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the review's outcome, accepted or sent-back, written to the sprint's file; the sprint's number is --id
    'sprint outcome': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--to': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the ready stories in backlog order with their sizes, epics and builds-on, read-only; sprint planning shows them. --set is story IDs, comma separated: the call then checks that set against the pick rules and writes nothing
    'sprint ready': {
      '--set': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the stories the sprint builds now (D-20), read-only; the sprint's number is --id
    'sprint wave': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // what the sprint delivered (D-16), read-only; the sprint's number is --id
    'sprint review': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the sprint's retrospective (D-22), read-only: the Evidence a write would store, or the stored record once written; the sprint's number is --id
    'sprint retro': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the retrospective's write (D-18): the sprint's number is --id and --payload the three lists the model writes
    'sprint retro-write': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--payload': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the lessons of every other sprint's retrospective (D-14), read-only; the sprint's number is --id
    'sprint lessons': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the standing rule's write (D-14, D-15): the sprint's number is --id, the lesson's position in its retrospective --lesson and the commit that shows it in a diff --commit
    'sprint promote': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--lesson': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--commit': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // where the sprint's review stands (D-26), read-only; the sprint's number is --id
    'sprint standing': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // makes the sprint's branch at the release branch's commit and records its name; the sprint's number is --id
    'sprint branch': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // merges an accepted sprint's branch into the release branch, HEAD on the release branch; the sprint's number is --id
    'sprint merge-back': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // D-37: brings the release branch into an accepted sprint's branch, HEAD on the sprint's branch, with the backlog combined; the sprint's number is --id
    'sprint catch-up': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // a sent-back sprint's landing, in four calls with the caller switching branches between them: the start settles what lands (--back names the stories
    // going back, comma separated) and makes cadence/sprint-<n>-landing; the pick cherry-picks onto it; the suite call runs the user-global test command on its tip; the finish merges it
    'sprint landing-start': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--back': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // --settled takes the landing branch's tip as the pick's tip, for a branch whose collided picks were cherry-picked and settled by hand (D-28)
    'sprint landing-pick': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--settled': { required: false, type: 'boolean', value: 'fallback', bare: 'fallback' },
    },
    'sprint landing-suite': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the landing's finish, HEAD on the release branch: merges the commit the suite passed on, sends the stories back and deletes the sprint's branch; it takes the sprint's number and nothing else
    'sprint landing-finish': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // D-35: drops a started landing, its branch and its working files and nothing else, so it can be started again; it takes the sprint's number and nothing else
    'sprint landing-drop': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // makes a fix's branch cadence/fix-<slug> at main's commit, without checking it out
    'fix-branch': {
      '--slug': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // merges main into the release branch, HEAD on the release branch; takes no branch
    'pull-in': {},
    // the backlog: show takes nothing, add takes a payload, and a move names its entry as --id and one placement - --to (top or a position), --before or --after
    'backlog show': {},
    'backlog add': {
      '--payload': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    'backlog move': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--to': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--before': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--after': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    // the cut names the item as --id and holds its stories in the payload
    'backlog cut': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
      '--payload': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    'backlog drop': {
      '--id': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
  },
  // why.mjs takes a query (<path>[:<line>]) as its positional argument, never a subcommand, so the bare row carries
  // the whole flag set, as skim.mjs does. --dir is the repository root and sits on '*' like every seam's
  // --dir/--root; --top is its entry cap.
  'why.mjs': {
    '*': {
      '--dir': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
    '': {
      '--top': { required: false, type: 'int', value: 'refuse', bare: 'refuse' },
    },
  },
  // skill-preload-proof.mjs takes no subcommand; --out is the only way it writes a result, the stored file included
  'skill-preload-proof.mjs': {
    '*': {},
    '': {
      '--out': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
  },
  // agent-files.mjs takes no subcommand; --root points it at another tree, which the tests need
  'agent-files.mjs': {
    '*': {},
    '': {
      '--root': { required: false, type: 'string', value: 'refuse', bare: 'refuse' },
    },
  },
  // executor-counts.mjs takes no subcommand and reads the two files these name; neither has a default
  'executor-counts.mjs': {
    '*': {},
    '': {
      '--transcript': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
      '--trace': { required: true, type: 'string', value: 'refuse', bare: 'refuse' },
    },
  },
};

// --- the conditional presence rules: script -> subcommand -> one rule --------
// The second declared structure, read by `evaluatePresence` alone, and never a fifth field in a row, since the prose
// lint reads a row's keys as flag names.
// The one rule: a review fire is settled by an adjudication, gate_pass or override receipt, and trace.mjs recounts the
// figures against the committed record. A gate_pass carrying none once cleared a blocking range asserting nothing.
// It lives at the argument door because trace.mjs has no runtime refusal keyed to an event name.
export const PRESENCE_RULES = {
  'planning.mjs': {
    'trace append': {
      when: '--event',
      is: ['adjudication', 'gate_pass', 'override'],
      requires: ['--survivors', '--downgraded', '--refuted'],
    },
  },
};

/**
 * The flag names a row declares, for the prose lint that reads this table from the other side. It asks twice per
 * invocation it finds in prose, once for the subcommand's row and once for `'*'`, and unions them. Asking for names is
 * what lets one table serve the lint and the CLI refusals: a row is a value-grammar object, and a check that spread one
 * would read its four grammar fields as flag names.
 * @param {Record<string, any>|undefined} row
 * @returns {string[]}
 */
export function flagNames(row) {
  return row ? Object.keys(row) : [];
}
