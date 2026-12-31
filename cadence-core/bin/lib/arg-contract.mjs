// @ts-check
// arg-contract.mjs - the one statement of what a seam CLI's flags may be, and the one evaluator that classifies them.
// A bin runs its row at its dispatch door, and arg-contract-adoption.test.mjs reddens on a refusal nothing carries out.
// Value grammar only: it never refuses an undeclared flag (the prose lint owns that) and owns no wording. Pure, no I/O.
'use strict';

import { flagValue, missingFlagValue } from './seam-input.mjs';

/**
 * type -> the classifier that judges a present value. `boolean` is absent on purpose: its grammar is presence,
 * answered before this map is reached.
 * @type {Record<string, (raw: string) => {ok: boolean, value: any}>}
 */
const CLASSIFIERS = {
  // non-blank, not just non-empty: `--root "   "` used to fall through to a `no-root` ENOENT, so planning.mjs trims too
  string: (raw) => ({ ok: raw.trim() !== '', value: raw }),
};

/**
 * Classifies one occurrence of `flag` against its declaration: a missing, an empty, a flag-shaped and a blank value
 * are all refused. `tail` is `argv` sliced so that occurrence sits at index 0, which lets `flagValue`, an indexOf
 * reader that answers about the first spelling it finds, be consulted per occurrence instead of re-spelled here.
 * Absence isn't this function's: `tail` starts at an occurrence, so `flagValue` never answers undefined there.
 * @param {string[]} tail @param {string} flag
 * @param {{required: boolean, type: string}} spec
 * @returns {{ok: boolean, value: any, detail: string}}
 */
function evaluateOccurrence(tail, flag, spec) {
  const refused = { ok: false, value: undefined, detail: flag };
  let raw;
  try {
    raw = flagValue(tail, flag);
  } catch {
    return refused;
  }
  const parsed = CLASSIFIERS[spec.type](raw);
  return parsed.ok ? { ok: true, value: parsed.value, detail: '' } : refused;
}

/**
 * Classifies `flag`'s value in `argv` against its declaration. Absent and present-with-nothing-usable differ:
 * `flagValue` answers undefined only for an absent flag and throws for the missing, empty and flag-shaped spellings.
 * Here that throw becomes a classification, so this never throws; `requireFlag` is the throwing half.
 * Check each occurrence of a repeated flag.
 * @param {string[]} argv the argument list, subcommand words included
 * @param {string} flag the flag as it is spelled on the command line (`--dir`)
 * @param {{required: boolean, type: string}} spec
 * @returns {{ok: boolean, value: any, detail: string}} `ok:false` refuses, and `detail` names the flag
 */
export function evaluateFlag(argv, flag, spec) {
  // a boolean flag's grammar is presence: nothing to refuse, and an absent one is false, not undefined
  if (spec.type === 'boolean') return { ok: true, value: argv.includes(flag), detail: '' };

  /** @type {{ok: boolean, value: any, detail: string}|undefined} */
  let first;
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] !== flag) continue;
    const r = evaluateOccurrence(argv.slice(i), flag, spec);
    if (!r.ok) return r;
    if (first === undefined) first = r;
  }
  if (first !== undefined) return first;
  return spec.required
    ? { ok: false, value: undefined, detail: flag }
    : { ok: true, value: undefined, detail: '' };
}

/**
 * The same classification raised, not returned, for the seven bins whose dispatch ends in an `e.seam` catch arm.
 * They already read `--dir` through `flagValue`, so a declared row adds no control flow and no reason code.
 * planning.mjs, route.mjs and config.mjs hold no such arm: a throw there would surface as reason "internal", so
 * they use `evaluateFlag`.
 * @param {string[]} argv
 * @param {string} flag
 * @param {{required: boolean, type: string}} spec
 * @returns {any} the accepted value, or `undefined` for an absent flag. Never returns on the refusing path.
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
 * Resolves a script's leading positional word to the subcommand key its table is filed under.
 * The bare form (no words, or a first flag) is `''`, or `weight.mjs --root <path>` reports `unknown-subcommand`.
 * An undeclared key comes back as the word, and the caller decides whether that's a refusal or a report.
 * @param {string[]} words the positional words, subcommand first
 * @returns {string} the table key, `''` for the bare form
 */
export function subcommandKey(words) {
  const [word] = words || [];
  return !word || word.startsWith('-') ? '' : word;
}

/**
 * Applies a whole resolved row's value grammar to one argument list: the first refusal, or the accepted values.
 * A value door, not a presence door: it judges only the flags present and leaves a missing required one to the
 * bin that owns the wording, as review-provider.mjs does. So `required` is a fact the table states for bins that
 * read it, not a rule enforced here.
 * The `'*'` row goes first, so a bad flag every subcommand takes is refused before the subcommand's own.
 * @param {string[]} argv the whole argument list, subcommand words included
 * @param {Record<string, Record<string, any>>} table one script's table
 * @param {string} key the subcommand key `subcommandKey` resolved
 * @returns {{ok: boolean, detail: string, values: Record<string, any>}} `ok:false` refuses naming the flag;
 *   `values` are the accepted flags
 */
export function evaluateRow(argv, table, key) {
  /** @type {Record<string, any>} */
  const values = {};
  const seen = new Set();
  for (const row of [table['*'], table[key]]) {
    for (const flag of flagNames(row)) {
      if (seen.has(flag)) continue;
      seen.add(flag);
      if (!argv.includes(flag)) continue;
      const r = evaluateFlag(argv, flag, row[flag]);
      if (!r.ok) return { ok: false, detail: r.detail, values };
      if (r.value !== undefined) values[flag] = r.value;
    }
  }
  return { ok: true, detail: '', values };
}

// --- the contract table: script -> subcommand -> flag -> grammar ------------
// Global flags allowed everywhere on a script sit under '*'.
// Every entry declares `required` and `type`, neither defaulted, so a missing field reddens in the test.
// Every top-level script under cadence-core/bin needs a row, or the prose lint skips it.
export const CONTRACTS = {
  'planning.mjs': {
    '*': {},
    'detect-commands': {
      // an empty --root would read as the cwd, a tree nobody named, so it is refused
      '--root': { required: false, type: 'string' },
    },
    // --answered carries the set a layer already holds, so /cad-config --surfaces reaches the same option rule
    'detect-surfaces': {
      '--root': { required: false, type: 'string' },
      '--answered': { required: false, type: 'string' },
    },
  },
  'config.mjs': {
    '*': {},
    validate: {
      '--file': { required: false, type: 'string' },
      '--global': { required: false, type: 'boolean' },
    },
    // check takes --global to inspect the write-time refusal; no --file row, since the question is the global layer
    check: {
      '--global': { required: false, type: 'boolean' },
    },
    set: {
      '--file': { required: false, type: 'string' },
      '--global': { required: false, type: 'boolean' },
    },
    // unset picks its layer as set does and needs a row because optFile reads it; its keys are positional words
    unset: {
      '--file': { required: false, type: 'string' },
      '--global': { required: false, type: 'boolean' },
    },
    // --global is on every face that takes a file; it was live on get but undeclared, and no prose spelled it
    get: {
      '--file': { required: false, type: 'string' },
      '--global': { required: false, type: 'boolean' },
    },
    // --walk narrows the read to the keys that hold a `question`; bare `keys` still returns the whole map
    keys: {
      '--walk': { required: false, type: 'boolean' },
    },
    // read-only: takes the key=value tokens `set` takes and no flag, since each key's own target decides the file
    preview: {},
    // the sentence match's read of every setting's text and value in force; no flag, the repo is the cwd
    catalog: {},
    // the menu's read of where each setting's value comes from; the repo is the cwd, a group name or a dotted key narrows it
    layers: {
      '--group': { required: false, type: 'string' },
      '--advanced': { required: false, type: 'boolean' },
      '--key': { required: false, type: 'string' },
    },
  },
  // the version in the project's files and the date on its changelog, for /cad-release
  'release-files.mjs': {
    '*': {},
    '': {
      '--version': { required: true, type: 'string' },
    },
  },
  'route.mjs': {
    '*': {},
    resolve: {
      '--role': { required: true, type: 'string' },
      '--file': { required: false, type: 'string' },
    },
  },
  'worktree-base.mjs': {
    '*': {
      '--dir': { required: false, type: 'string' },
    },
    resolve: {},
  },
  'review-provider.mjs': {
    '*': {
      '--key-file': { required: false, type: 'string' },
    },
    review: {
      '--provider': { required: true, type: 'string' },
      '--model': { required: true, type: 'string' },
      '--effort': { required: false, type: 'string' },
      '--payload': { required: false, type: 'string' },
    },
    'key-check': {
      '--provider': { required: true, type: 'string' },
    },
    'detect-models': {
      '--provider': { required: true, type: 'string' },
    },
  },
  'weight.mjs': {
    '*': {
      '--root': { required: false, type: 'string' },
    },
    // '' is the bare form, `weight.mjs --root <path>`: without it the prose lint reads the first flag as the subcommand
    '': {},
    resident: {
      '--command': { required: false, type: 'string' },
      '--role': { required: false, type: 'string' },
    },
    // no flags of its own, `--root` is the '*' row's; the row is here so the prose lint knows the word
    paths: {},
  },
  // self-verify.mjs has no subcommand, so it carries a bare row like the hooks below; the prose lint checks its flags
  'self-verify.mjs': {
    '*': {
      '--root': { required: false, type: 'string' },
    },
    '': {},
  },
  // git-guard.mjs is the commit hook: input on stdin, no flags, so the bare form allows none
  'git-guard.mjs': {
    '*': {},
    '': {},
  },
  // welcome.mjs is the session-start hook, no flags either
  'welcome.mjs': {
    '*': {},
    '': {},
  },

  // skim.mjs takes a file as its positional argument, never a subcommand, so the bare row carries the whole flag set
  'skim.mjs': {
    '*': {},
    '': {
      '--stats': { required: false, type: 'boolean' },
      '--no-numbers': { required: false, type: 'boolean' },
    },
  },
  // skill-preload-proof.mjs takes no subcommand; --out is the only way it writes a result, the stored file included
  'skill-preload-proof.mjs': {
    '*': {},
    '': {
      '--out': { required: false, type: 'string' },
    },
  },
  // agent-files.mjs takes no subcommand; --root points it at another tree, which the tests need
  'agent-files.mjs': {
    '*': {},
    '': {
      '--root': { required: false, type: 'string' },
    },
  },
};

/**
 * The flag names a row declares, for the prose lint that reads this table from the other side. It asks twice per
 * invocation it finds in prose, once for the subcommand's row and once for `'*'`, and unions them. Asking for names is
 * what lets one table serve the lint and the CLI refusals: a row is a value-grammar object, and a check that spread one
 * would read its grammar fields as flag names.
 * @param {Record<string, any>|undefined} row
 * @returns {string[]}
 */
export function flagNames(row) {
  return row ? Object.keys(row) : [];
}
