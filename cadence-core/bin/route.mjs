#!/usr/bin/env node
// @ts-check
// route.mjs - resolves a role into {model, effort} and the outside reviewers' tier and effort: config layers
// (repo > global), then config.schema.json's defaults. Move that precedence and a key someone set stops doing anything.
// Never blocks the spine: on any problem it returns ok:false and the caller dispatches the base agent at session
// model. One subcommand, `resolve`; its flags are in SYNOPSIS below.

import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { mergeLayers } from './lib/config-merge.mjs';
import { rungFile, RUNG_FILES } from './lib/rung-agent.mjs';
import { gateTriggers } from './lib/gate-agreement.mjs';
import { retiredKeysIn } from './lib/retired-keys.mjs';
import { emit as out, DONE } from './lib/seam-io.mjs';
import { convertFor } from './lib/config-convert.mjs';
import { evaluateFlag, CONTRACTS } from './lib/arg-contract.mjs';
import { manifestPath, schemaPath } from './lib/test-seam.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
// Loaded lazily inside the dispatch try, so a bad shipped file degrades to ok:false instead of crashing at import. An
// unreadable schema is fatal: every default lives there and nowhere else.
// CADENCE_CONFIG_SCHEMA moves the path only when the `CADENCE_TEST_SEAM` sentinel holds, and is ignored silently
// otherwise (no dispatch exists yet to carry a warning). Ungated, it could change every default. lib/test-seam.mjs
// owns the rule, so every reader of the schema agrees on when it can move.
let SCHEMA;
const SCHEMA_PATH = schemaPath(join(HERE, '..', 'config.schema.json'));

// Agent prefix is plugin.json's `name` (not `provider.plugin`), read relative to the script so `cadence-dev` works.
const MANIFEST_PATH = manifestPath(join(HERE, '..', '..', '.claude-plugin', 'plugin.json'));

/**
 * The one answer to "prefix or failure" for `resolve`. Never throws: with
 * no readable manifest `agentType` is the bare stem and `reason` names the path.
 * @param {string} stem
 * @returns {{agentType: string, reason: string|null}}
 */
function prefixedAgentType(stem) {
  try {
    const name = JSON.parse(readFileSync(MANIFEST_PATH, 'utf8')).name;
    if (typeof name === 'string' && name !== '') return { agentType: `${name}:${stem}`, reason: null };
  } catch { /* no manifest, so the bare stem below */ }
  return { agentType: stem,
    reason: `agent_type is the bare agent: no plugin name could be read from ${MANIFEST_PATH}` };
}

// `hint` rides as a conditional key, so an absent one adds no key and no shipped assertion moves.
const fail = (reason, detail, hint) => {
  out({ ok: false, reason, detail, ...(hint ? { hint } : {}) });
  throw DONE;
};

// The host's `model` enum, checked 2026-09-04 and the only copy here; a string outside it resolves `model: null` plus a
// warning.
const HOST_MODELS = Object.freeze(['opus', 'sonnet', 'haiku', 'fable']);

// Every `review.triggers.*` read goes through this pair, so a schema missing a row degrades instead of throwing.
const schemaKeys = () => {
  const keys = SCHEMA && typeof SCHEMA === 'object' && !Array.isArray(SCHEMA)
    ? SCHEMA.keys : null;
  return keys && typeof keys === 'object' && !Array.isArray(keys) ? keys : {};
};
const schemaRow = (key) => {
  const keys = schemaKeys();
  const spec = Object.prototype.hasOwnProperty.call(keys, key) ? keys[key] : null;
  return spec && typeof spec === 'object' && !Array.isArray(spec) ? spec : {};
};
// One key's accepted vocabulary, weakest first in the schema, so "below blocking" reads off the array.
const schemaValues = (key) => {
  const v = schemaRow(key).values;
  return Array.isArray(v) ? v.filter((x) => typeof x === 'string' && x) : [];
};

// Repo over global over the schema's defaults. `_warnings` carries parse failures and retired keys without blocking.
function readConfig(file) {
  const { config: c, source, warnings } = mergeLayers(file);
  return {
    // Own map, so no entry gets two writers. No per-role merge on purpose: config-merge recurses by key, so global
    // `model` composes with repo `effort`.
    roles: rolesIn(c),
    // Layers only: a schema default read here would pass the seam's own answer off as the user's.
    triggerTiers: triggerFieldIn(c, 'tier'),
    // Cross-model effort, same layers-only read. Not the envelope's `effort`, which is the agent rung.
    triggerEfforts: triggerFieldIn(c, 'effort'),
    _source: source,
    _warnings: [...(warnings || []), ...retiredKeysIn(c)],
  };
}

// A field a layer actually wrote, keyed by trigger. mergeLayers never folds in schema defaults, so this is a user
// assertion: read a default here and "the schema says advisory" becomes "the user asked for advisory".
function triggerFieldIn(c, field) {
  const out = {};
  const triggers = (c && typeof c === 'object' ? (c.review || {}) : {}).triggers;
  if (!triggers || typeof triggers !== 'object' || Array.isArray(triggers)) return out;
  for (const [name, spec] of Object.entries(triggers)) {
    if (!spec || typeof spec !== 'object' || Array.isArray(spec)) continue;
    if (spec[field] !== undefined && spec[field] !== null) out[name] = spec[field];
  }
  return out;
}

// The same defensive read for `roles`.
function rolesIn(c) {
  const r = c && typeof c === 'object' ? c.roles : undefined;
  return r && typeof r === 'object' && !Array.isArray(r) ? r : {};
}

// `hasOwn`, not a bare index: the map is user data and a prototype member would read as an entry.
function roleEntryIn(rolesBlock, role) {
  const e = Object.prototype.hasOwnProperty.call(rolesBlock, role) ? rolesBlock[role] : undefined;
  return e && typeof e === 'object' && !Array.isArray(e) ? e : {};
}

function refuseUnknownRole(opts, roles, cfg) {
    const degraded = [...cfg._warnings];
    out({ ok: false, reason: 'unknown-role', role: opts.role,
      detail: `known roles: ${roles.join(', ')}`,
      hint: 'pass --role as one of the roles the detail lists, spelled exactly, and re-run',
      ...(degraded.length ? { warnings: degraded } : {}) });
}

// The agent file carries the effort (route.mjs reports it, can't set it), and the unsuffixed file is one rung among
// others, so the file comes from the map in lib/rung-agent.mjs.
// Fail-open: a rung the map lacks is self-verify's problem, and this dispatches the unsuffixed file and says so.
function agentFor(role, rung, reason) {
  const stem = rungFile(role, rung);
  if (stem) return stem;
  reason.push(`rung "${rung}" maps to no agent file; dispatching ${role}`);
  return role;
}

// The start rung comes from the first of two sources naming a rung this role has a file for: `roles.<role>.effort`,
// then that key's schema default.
// A source naming a rung this role lacks loses its turn with a warning; only a hand-edited config gets there, and
// holding the dispatch would drop the caller to the base agent.
// Never hand an unfiled rung to `agentFor`: it fails open to the unsuffixed file while `effort` still reports the
// rung asked for.
function startRung(opts, roleEntry, reason, warnings) {
  const rolesEffortKey = `roles.${opts.role}.effort`;
  const rolesEffort = roleEntry.effort;
  const rolesEffortSet = rolesEffort !== null && rolesEffort !== undefined;
  const hasRungs = Object.keys(Object.prototype.hasOwnProperty.call(RUNG_FILES, opts.role)
    ? RUNG_FILES[opts.role].rungs : {});
  const schemaEffort = schemaRow(rolesEffortKey).default;
  const rungSources = [
    ...(rolesEffortSet ? [{ key: rolesEffortKey, value: rolesEffort, set: true }] : []),
    { key: `config.schema.json's ${rolesEffortKey}`, value: schemaEffort, set: false },
  ];
  /** @type {string|null} */
  let effort = null;
  for (const src of rungSources) {
    if (typeof src.value === 'string' && rungFile(opts.role, src.value)) {
      effort = src.value;
      reason.push(src.set
        ? `${src.key}="${src.value}" (config${src.value === schemaEffort
          ? ', already the schema default rung' : `, over the schema default "${schemaEffort}"`})`
        : `${src.key} default "${src.value}" (unset in layers)`);
      break;
    }
    warnings.push(`${src.key}=${JSON.stringify(src.value)} names no rung this role has `
      + `(${hasRungs.join(', ')}); the next source down answers`);
  }
  if (effort === null) {
    // The schema's own default is broken. Degrade instead of dispatching: half a bundle read as a whole one is worse
    // than none, and `effort` picks the agent file.
    // self-verify's `effort-default-invalid` stops this reaching a user. This uses the live warnings array.
    out({ ok: false, reason: 'unresolved', role: opts.role,
      hint: `config.schema.json's ${rolesEffortKey} default names no rung this role has `
        + `(${hasRungs.join(', ')}) - restore the shipped schema, a hand-edited default being `
        + 'the usual cause, then re-run',
      ...(warnings.length ? { warnings } : {}) }); return null;
  }
  return effort;
}

// Model comes from `roles.<role>.model`. Unset is `model: null`, the session's model. It never touches effort, which is
// fixed per agent file.
// A string the host won't accept is dropped with a warning: ok:false would lose the rung with the model, and a
// pass-through fails the host's validation on every dispatch.
function resolveModel(opts, roleEntry, reason, warnings) {
  /** @type {string|null} */
  let model = null;
  let modelSource = 'session';
  const rolesModel = roleEntry.model;
  const rolesModelKey = `roles.${opts.role}.model`;
  if (rolesModel !== null && rolesModel !== undefined) {
    if (HOST_MODELS.includes(rolesModel)) {
      reason.push(`${rolesModelKey}=${rolesModel} (config)`);
      model = rolesModel;
      modelSource = rolesModelKey;
    } else {
      warnings.push(`${rolesModelKey}=${JSON.stringify(rolesModel)} is not a model the host `
        + `accepts (${HOST_MODELS.join(', ')}); no model parameter is sent and the dispatch `
        + "runs at the session's model");
      reason.push(`${rolesModelKey} ignored (the host does not accept it); no model parameter`);
    }
  } else {
    reason.push('no model key set; no model parameter, the session\'s model runs');
  }
  return { model, modelSource };
}

// The outside reviewers' tier and effort for each trigger. A layer's value has to be one of the key's own values before
// it can win: review-provider.mjs validates neither, and the OpenAI adapter sends `reasoning.effort` verbatim.
// A repo layer arrives with a clone, so an out-of-vocabulary string or an object would reach the fire site unwarned.
// Name it, schema default stands. Own maps, `reviewer_efforts` and never `efforts`, since `effort` is the agent rung.
function resolveReviewerTiers(cfg, warnings) {
  /** @type {Record<string, any>} */
  const reviewerTiers = {};
  /** @type {Record<string, any>} */
  const reviewerEfforts = {};
  const settle = (key, set) => {
    const names = schemaValues(key);
    const dflt = schemaRow(key).default;
    // `null`, never a dropped key: the fire site indexes these maps, and absent must not look like unresolved.
    if (set === undefined || names.includes(set)) return set ?? dflt ?? null;
    warnings.push(`${key}=${JSON.stringify(set)} is not one of [${names.join(', ')}]; `
      + `the schema default ${JSON.stringify(dflt ?? null)} stands`);
    return dflt ?? null;
  };
  for (const trigger of gateTriggers(schemaKeys())) {
    reviewerTiers[trigger] = settle(`review.triggers.${trigger}.tier`, cfg.triggerTiers[trigger]);
    reviewerEfforts[trigger] = settle(`review.triggers.${trigger}.effort`, cfg.triggerEfforts[trigger]);
  }
  return { reviewerTiers, reviewerEfforts };
}

// `model_source` is always present, so `model: null` unset reads differently from `model: null` rejected.
// `agent_type` is plugin.json's name, `:`, then the final `agent`: a bare stem could be a user's own `cad-reviewer`.
// `agent` stays the bare stem because the rung files name it that way.
function resolve(opts) {
  // Read before the role check so a mistyped role still reports a retired key that is redirecting every other dispatch.
  const cfg = readConfig(opts.file);

  // Routable roles are the ones lib/rung-agent.mjs files rungs for; a second list could say ok:true about an impossible
  // dispatch.
  const roles = Object.keys(RUNG_FILES);
  if (!roles.includes(opts.role)) {
    refuseUnknownRole(opts, roles, cfg);
    return;
  }

  // Which layers were read, nothing more; the only place a resolve says whether the global file was found.
  const reason = [`config layers: ${cfg._source}`];

  // An array like config.mjs get, since several can be true at once.
  const warnings = [...cfg._warnings];

  // This role's roles-block entry, read once for the rung here and the model below.
  const roleEntry = roleEntryIn(cfg.roles, opts.role);

  // these steps run in the order warnings[] is read by position, so none moves
  const effort = startRung(opts, roleEntry, reason, warnings);
  if (effort === null) return;
  const agent = agentFor(opts.role, effort, reason);
  const { reviewerTiers, reviewerEfforts } = resolveReviewerTiers(cfg, warnings);
  const { model, modelSource } = resolveModel(opts, roleEntry, reason, warnings);

  const prefixed = prefixedAgentType(agent);
  if (prefixed.reason) reason.push(prefixed.reason);
  out({ ok: true, role: opts.role, agent, agent_type: prefixed.agentType, model, model_source: modelSource, effort, reviewer_tiers: reviewerTiers, reviewer_efforts: reviewerEfforts, reason, ...(warnings.length ? { warnings } : {}) });
}

// --- arg parsing -------------------------------------------------------------

// The whole synopsis, printed when `--role` is absent rather than valueless: with no role there's no call to describe,
// so the refusal is the help.
// A role with nothing usable after it gets the specific sentence in the table below.
const SYNOPSIS = 'resolve --role <name> [--file <config>]';

// The rows in lib/arg-contract.mjs own each flag's rule and this table owns only the sentence, since route.mjs mints
// no reason code of its own: every refusal is `usage`. Order is load-bearing, the first failing flag names the refusal.
const RESOLVE_FLAGS = {
  '--role': ['role', 'resolve --role needs a role name after it: --role <name>'],
  // `o.file` reaches `dirname()`, so a valueless one used to escape as "internal" with a raw Node type error. Refuses
  // both spellings, like config.mjs: unquoted `$VAR` drops the token, quoted `"$VAR"` passes an empty one, and
  // defaulting either would answer about a file nobody named.
  '--file': ['file', 'resolve --file needs a path after it: --file <config file>'],
};

function parseArgs(a) {
  const rows = CONTRACTS['route.mjs'].resolve;
  const o = { file: '.planning/config.json' };
  for (const [flag, [key, detail]] of Object.entries(RESOLVE_FLAGS)) {
    const parsed = evaluateFlag(a, flag, rows[flag]);
    if (!parsed.ok) {
      o.usage = flag === '--role' && !a.includes(flag) ? SYNOPSIS : detail;
      return o;
    }
    // A `fallback` or absent flag reads undefined and leaves this object's default; no row here declares `warn`.
    if (parsed.value !== undefined) o[key] = parsed.value;
  }
  return o;
}

try {
  // Fatal: every tier, effort and start rung is a schema default, and a hand-kept copy would be a second opinion.
  try {
    SCHEMA = JSON.parse(readFileSync(SCHEMA_PATH, 'utf8'));
  } catch (e) {
    fail('bad-schema', `cannot read/parse ${SCHEMA_PATH}: ${e.message}`,
      'restore config.schema.json at the path the detail names - a partial or damaged plugin install is the usual cause - then re-run');
  }
  const argv = process.argv.slice(2);
  if (argv[0] === 'resolve') {
    // The argument-shape refusal carries no `warnings`: it fails before any config file is named, so no layer was read.
    const o = parseArgs(argv.slice(1));
    if (o.usage) out({ ok: false, reason: 'usage', detail: o.usage });
    else {
      // the project's old config file is moved into the user's file before the settings are read
      convertFor(o.file);
      resolve(o);
    }
  } else {
    out({ ok: false, reason: 'usage', detail: 'subcommand: resolve' });
  }
} catch (e) {
  if (e !== DONE) out({ ok: false, reason: 'internal', detail: e && e.message ? e.message : String(e) });
}
