// @ts-check
// retired-keys.mjs - the one record of retired config keys and what replaced them; config.mjs and route.mjs import it.
// Hand-kept on purpose: the schema no longer holds a retired key, so a list derived from it would name nothing.
// Pure: no fs, no emit, no process, no Date, no randomness. Callers wrap the strings in their own envelopes.
'use strict';

/**
 * @typedef {object} RetiredKey
 * @property {string|null} replacement the key that took its place, or null when the key was removed outright
 * @property {string} detail one clause a user can act on without a lookup
 * @property {string} [since] the version that retired it, default 'v2.0.0' - the map spans more than one
 *   milestone, and naming the wrong one sends a user at the wrong changelog entry
 * @property {boolean} [quiet] the read face never warns about it, whatever it holds
 * @property {unknown} [quietAt] a value the read face lets pass without a warning, the one an old template wrote
 */

/**
 * The row all four legacy test switches share. Only the key differs, and the detail names that key's own unset commands.
 * @param {string} key
 * @returns {RetiredKey}
 */
const legacyTestSwitch = (key) => Object.freeze({
  replacement: null,
  since: 'v3.11.1',
  detail: 'the four legacy test switches went with their evidence, inspection '
    + 'and re-run steps, and nothing reads this key; '
    + `\`config.mjs unset ${key}\` and \`config.mjs unset --global ${key}\` drop it`,
});

/**
 * The row all ten per-role `model.*` fallbacks share. Only the key and its `roles.<role>.*` replacement differ.
 * @param {string} key
 * @param {string} replacement
 * @returns {RetiredKey}
 */
const retiredModelKey = (key, replacement) => Object.freeze({
  replacement,
  since: 'v4.0.0',
  detail: 'routing reads nothing from this key now, only the roles key does. Set it there, '
    + `then \`config.mjs unset ${key}\` and `
    + `\`config.mjs unset --global ${key}\` to drop this one`,
});

/** The row all eight `risk.override.<surface>` bools share. @type {RetiredKey} */
const retiredRiskOverride = Object.freeze({
  replacement: null,
  since: 'v2.7.0',
  detail: 'removed with the dispatch-time risk floor, and the risky code review is gone too, so there is nothing to waive',
});

/**
 * The row the four workflow switches share. Only the key differs.
 * @param {string} key
 * @returns {RetiredKey}
 */
const retiredWorkflowSwitch = (key) => Object.freeze({
  replacement: null,
  since: 'v4.4.0',
  detail: 'Cadence runs no workflows anymore, so nothing reads this key; '
    + `\`config.mjs unset ${key}\` and \`config.mjs unset --global ${key}\` drop it`,
});

/**
 * The row all six per-role dispatch-window ceilings share. Only the key differs.
 * @param {string} key
 * @returns {RetiredKey}
 */
const retiredWindowCeiling = (key) => Object.freeze({
  replacement: null,
  since: 'v5.1.0',
  detail: 'Cadence no longer records what each agent spent, so there is no dispatch window to bound and nothing '
    + `reads this key; \`config.mjs unset ${key}\` and \`config.mjs unset --global ${key}\` drop it`,
});

// A config file that still holds one of these gets a warning, and a write is refused. Both name the unset commands.
const warnedRetirement = (/** @type {string} */ detail, since = 'v7.0.0') => (/** @type {string} */ key) => Object.freeze({
  replacement: null,
  since,
  detail: `${detail} \`config.mjs unset ${key}\` and \`config.mjs unset --global ${key}\` drop it`,
});

// These keys read quietly and give unset instructions on write.
const quietRetirement = (/** @type {string} */ detail, since = 'v6.0.0') => (/** @type {string} */ key) => Object.freeze({
  ...warnedRetirement(detail, since)(key),
  quiet: true,
});

const retiredReviewerKey = warnedRetirement('/cad-next uses the outside models picked when the project was set up;');
const retiredPreShipKey = (/** @type {string} */ key) => Object.freeze({
  replacement: null,
  since: 'v3.2.0',
  detail: 'the pre-ship review was removed, and /cad-next reviews every plan and everything built, so there is nothing to set; '
    + `\`config.mjs unset ${key}\` and \`config.mjs unset --global ${key}\` drop it`,
});

const retiredPhaseKey = quietRetirement('it belonged to projects planned in phases, which Cadence no longer runs, and nothing reads it;');
const retiredMapKey = quietRetirement('it belonged to the code map, which Cadence no longer builds.');
const retiredPolicyKey = warnedRetirement('Cadence has no testing policy anymore;');
const retiredHostKey = warnedRetirement('Cadence takes the code host from the project\'s setup;');

/**
 * Every retired config key, keyed by the exact dotted token a user writes at the CLI: `checkPairs` looks a key
 * up by that token, so the spelling here is the matched string. `since` names the milestone that retired it.
 * @type {Readonly<Record<string, RetiredKey>>}
 */
export const RETIRED_KEYS = Object.freeze({
  // `replacement` is null for the next two rows even though something did take their place: it renders as
  // `use "<key>" instead`, so it may only name a key `config.mjs set` will accept. Nothing one-to-one replaces a
  // level that answered for six roles, and `roles.<role>.model` is a placeholder, not a settable key; naming it
  // would send a user to a write the seam refuses as unknown. The pointer rides `detail`, which both faces print verbatim.
  'stakes': Object.freeze({
    replacement: null,
    since: 'v3.7.12',
    detail: 'the single level that decided every role\'s model and effort is '
      + 'gone - each role now carries its own `roles.<role>.model` and '
      + '`roles.<role>.effort`, and routing reads nothing from this key. Run '
      + '`/cad-config --roles` to be asked what each role should cost and have '
      + 'those keys written, then `config.mjs unset stakes` to drop this one',
  }),
  'model.profile': Object.freeze({
    replacement: null,
    detail: 'the spend profile went with the `auto` mode, and the level that '
      + 'replaced it is retired too - name the model and the reasoning effort '
      + 'per role instead, as `roles.<role>.model` and `roles.<role>.effort`, '
      + 'which `/cad-config --roles` asks for and writes',
  }),
  'model.auto.escalate_on_failure': Object.freeze({
    replacement: null,
    detail: "removed with the `auto` mode - a failed try isn't retried at a harder effort anymore",
  }),
  'model.auto.ceiling': Object.freeze({
    replacement: null,
    detail: "removed with the `auto` mode - a failed try isn't retried at a harder effort anymore, so there is no ceiling to stop at",
  }),
  'model.auto.max_escalations': Object.freeze({
    replacement: null,
    detail: "removed with the `auto` mode - a failed try isn't retried at a harder effort anymore, so there is nothing to cap",
  }),
  'workflow.subagent_timeout': Object.freeze({
    replacement: null,
    since: 'v2.7.0',
    detail: 'removed because nothing could enforce it - no code read the key, '
      + 'and the host spawn seam takes no timeout and offers no cancel, so a '
      + 'dispatch runs until it returns; size plans with workflow.max_plan_tasks '
      + 'instead, which is the real lever on what one dispatch costs',
  }),
  'risk.override.auth': retiredRiskOverride,
  'risk.override.migrations': retiredRiskOverride,
  'risk.override.billing': retiredRiskOverride,
  'risk.override.concurrency': retiredRiskOverride,
  'risk.override.destructive': retiredRiskOverride,
  'risk.override.secrets': retiredRiskOverride,
  'risk.override.api_contract': retiredRiskOverride,
  'risk.override.untrusted_input': retiredRiskOverride,
  'git.release_branch_name': quietRetirement('Cadence no longer keeps a release branch name.')('git.release_branch_name'),
  'review.mode': quietRetirement("Each reviewer's findings are checked separately.")('review.mode'),
  'review.triggers.pre_ship.gate': retiredPreShipKey('review.triggers.pre_ship.gate'),
  'review.triggers.pre_ship.tier': retiredPreShipKey('review.triggers.pre_ship.tier'),
  'review.triggers.pre_ship.effort': retiredPreShipKey('review.triggers.pre_ship.effort'),
  'roles.cad-executor.codex.enabled': Object.freeze({
    replacement: null,
    since: 'v3.9.0',
    detail: 'the Codex executor was dropped before 3.9.0 shipped - every plan '
      + 'task is written by the Claude executor, and nothing reads this key; '
      + '`config.mjs unset roles.cad-executor.codex.enabled` drops it',
  }),
  'roles.cad-executor.codex.wrapper_model': Object.freeze({
    replacement: null,
    since: 'v3.9.0',
    detail: 'the Codex executor was dropped before 3.9.0 shipped - every plan '
      + 'task is written by the Claude executor, and nothing reads this key; '
      + '`config.mjs unset roles.cad-executor.codex.wrapper_model` drops it',
  }),
  'roles.cad-executor.codex.wrapper_effort': Object.freeze({
    replacement: null,
    since: 'v3.9.0',
    detail: 'the Codex executor was dropped before 3.9.0 shipped - every plan '
      + 'task is written by the Claude executor, and nothing reads this key; '
      + '`config.mjs unset roles.cad-executor.codex.wrapper_effort` drops it',
  }),
  'roles.cad-executor.codex.sandbox': Object.freeze({
    replacement: null,
    since: 'v3.9.0',
    detail: 'the Codex executor was dropped before 3.9.0 shipped - every plan '
      + 'task is written by the Claude executor, and nothing reads this key; '
      + '`config.mjs unset --global roles.cad-executor.codex.sandbox` drops it',
  }),
  'roles.cad-executor.codex.timeout_ms': Object.freeze({
    replacement: null,
    since: 'v3.9.0',
    detail: 'the Codex executor was dropped before 3.9.0 shipped - every plan '
      + 'task is written by the Claude executor, and nothing reads this key; '
      + '`config.mjs unset roles.cad-executor.codex.timeout_ms` drops it',
  }),
  'review.providers.openai.transport': Object.freeze({
    replacement: null,
    since: 'v3.9.0',
    detail: 'the codex exec review transport was dropped before 3.9.0 shipped - '
      + 'an openai review is always an API call on OPENAI_API_KEY, and nothing '
      + 'reads this key; `config.mjs unset review.providers.openai.transport` '
      + 'drops it',
  }),
  'workflow.test_attack': legacyTestSwitch('workflow.test_attack'),
  'workflow.test_evidence': legacyTestSwitch('workflow.test_evidence'),
  'workflow.check_inspection': legacyTestSwitch('workflow.check_inspection'),
  'workflow.independent_rerun': legacyTestSwitch('workflow.independent_rerun'),
  'model.overrides.cad-planner': retiredModelKey('model.overrides.cad-planner', 'roles.cad-planner.model'),
  'model.overrides.cad-assumptions-analyzer': retiredPhaseKey('model.overrides.cad-assumptions-analyzer'),
  'model.overrides.cad-verifier': retiredModelKey('model.overrides.cad-verifier', 'roles.cad-verifier.model'),
  'model.overrides.cad-reviewer': retiredModelKey('model.overrides.cad-reviewer', 'roles.cad-reviewer.model'),
  'model.overrides.cad-executor': retiredModelKey('model.overrides.cad-executor', 'roles.cad-executor.model'),
  'model.overrides.cad-plan-checker': retiredModelKey('model.overrides.cad-plan-checker', 'roles.cad-plan-checker.model'),
  'model.effort.cad-planner': retiredModelKey('model.effort.cad-planner', 'roles.cad-planner.effort'),
  'model.effort.cad-assumptions-analyzer': retiredPhaseKey('model.effort.cad-assumptions-analyzer'),
  'model.effort.cad-verifier': retiredModelKey('model.effort.cad-verifier', 'roles.cad-verifier.effort'),
  'model.effort.cad-reviewer': retiredModelKey('model.effort.cad-reviewer', 'roles.cad-reviewer.effort'),
  'model.effort.cad-executor': retiredModelKey('model.effort.cad-executor', 'roles.cad-executor.effort'),
  'model.effort.cad-plan-checker': retiredModelKey('model.effort.cad-plan-checker', 'roles.cad-plan-checker.effort'),
  'planning.workflow_plans': retiredWorkflowSwitch('planning.workflow_plans'),
  'workflow.use_workflows': retiredWorkflowSwitch('workflow.use_workflows'),
  'workflow.multi_workflow': retiredWorkflowSwitch('workflow.multi_workflow'),
  'workflow.execute_workflows': retiredWorkflowSwitch('workflow.execute_workflows'),
  'workflow.max_dispatch_tokens.cad-planner': retiredWindowCeiling('workflow.max_dispatch_tokens.cad-planner'),
  'workflow.max_dispatch_tokens.cad-assumptions-analyzer': retiredWindowCeiling('workflow.max_dispatch_tokens.cad-assumptions-analyzer'),
  'workflow.max_dispatch_tokens.cad-verifier': retiredWindowCeiling('workflow.max_dispatch_tokens.cad-verifier'),
  'workflow.max_dispatch_tokens.cad-reviewer': retiredWindowCeiling('workflow.max_dispatch_tokens.cad-reviewer'),
  'workflow.max_dispatch_tokens.cad-executor': retiredWindowCeiling('workflow.max_dispatch_tokens.cad-executor'),
  'workflow.max_dispatch_tokens.cad-plan-checker': retiredWindowCeiling('workflow.max_dispatch_tokens.cad-plan-checker'),
  'granularity': retiredPhaseKey('granularity'),
  'workflow.research': retiredPhaseKey('workflow.research'),
  'workflow.skip_discuss': retiredPhaseKey('workflow.skip_discuss'),
  'workflow.verifier': retiredPhaseKey('workflow.verifier'),
  'parallelization.min_plans_for_parallel': retiredPhaseKey('parallelization.min_plans_for_parallel'),
  'git.integration_branch': retiredPhaseKey('git.integration_branch'),
  'git.integration_branch_name': retiredPhaseKey('git.integration_branch_name'),
  'planning.max_capture_bullets': retiredPhaseKey('planning.max_capture_bullets'),
  'review.triggers.phase_diff.gate': retiredPhaseKey('review.triggers.phase_diff.gate'),
  'review.triggers.phase_diff.tier': retiredPhaseKey('review.triggers.phase_diff.tier'),
  'review.triggers.phase_diff.effort': retiredPhaseKey('review.triggers.phase_diff.effort'),
  'review.triggers.risk_surface.gate': quietRetirement('The risky code review is gone, so there is no gate to pick.', 'v6.0.1')('review.triggers.risk_surface.gate'),
  'roles.cad-assumptions-analyzer.model': retiredPhaseKey('roles.cad-assumptions-analyzer.model'),
  'roles.cad-assumptions-analyzer.effort': retiredPhaseKey('roles.cad-assumptions-analyzer.effort'),
  'planning.code_map': retiredMapKey('planning.code_map'),
  'roles.cad-mapper.model': retiredMapKey('roles.cad-mapper.model'),
  'roles.cad-mapper.effort': retiredMapKey('roles.cad-mapper.effort'),
  'testing.scope': retiredPolicyKey('testing.scope'),
  'testing.coverage.lines': retiredPolicyKey('testing.coverage.lines'),
  'testing.coverage.branches': retiredPolicyKey('testing.coverage.branches'),
  'testing.coverage.statements': retiredPolicyKey('testing.coverage.statements'),
  'testing.coverage.include': retiredPolicyKey('testing.coverage.include'),
  'testing.coverage.exclude': retiredPolicyKey('testing.coverage.exclude'),
  'testing.coverage.commands': retiredPolicyKey('testing.coverage.commands'),
  'testing.strong_areas': retiredPolicyKey('testing.strong_areas'),
  'testing.required_jobs': retiredPolicyKey('testing.required_jobs'),
  'git.forge_provider': retiredHostKey('git.forge_provider'),
  'git.forge_repo': retiredHostKey('git.forge_repo'),
  'git.forge_host': retiredHostKey('git.forge_host'),
  'model.escalate_on_failure': warnedRetirement('It retried a failed try at a harder effort, and went with that retry;')('model.escalate_on_failure'),
  'git.auto_branch': warnedRetirement('It branched for commands that are gone, and went with them;')('git.auto_branch'),
  'git.create_tag': warnedRetirement('It tagged a land, and went with landing;')('git.create_tag'),
  'git.on_land_cleanup': warnedRetirement('It cleaned up after a land, and went with landing;')('git.on_land_cleanup'),
  'git.issue_check': warnedRetirement('It listed open issues at a land, and went with landing;')('git.issue_check'),
  'git.auto_close': warnedRetirement('It let a land merge by itself, and went with landing;')('git.auto_close'),
  'planning.commit_docs': warnedRetirement('It committed planning records, and Cadence commits none;')('planning.commit_docs'),
  'memory.backend': warnedRetirement('It searched old planning notes, and went with that search;')('memory.backend'),
  'review.triggers.plan.gate': warnedRetirement('It said what a plan review\'s findings did, and /cad-next decides that now;')('review.triggers.plan.gate'),
  'review.triggers.diff.gate': warnedRetirement('It said what a commit review\'s findings did, and /cad-next decides that now;')('review.triggers.diff.gate'),
  'review.triggers.diff.when': warnedRetirement('It said when the commit review ran, and /cad-next decides that now;')('review.triggers.diff.when'),
  'review.triggers.risk_surface.tier': warnedRetirement('It picked the model for the risky code review, and went with that review;')('review.triggers.risk_surface.tier'),
  'review.triggers.risk_surface.effort': warnedRetirement('It set the effort of the risky code review, and went with that review;')('review.triggers.risk_surface.effort'),
  'review.consult.enabled': warnedRetirement('It offered a second-model consult, and went with the consult;')('review.consult.enabled'),
  'review.consult.tier': warnedRetirement('It picked the consult\'s model, and went with the consult;')('review.consult.tier'),
  'review.consult.effort': warnedRetirement('It set the consult\'s effort, and went with the consult;')('review.consult.effort'),
  'review.consult.attempt_threshold': warnedRetirement('It said when to offer a consult, and went with the consult;')('review.consult.attempt_threshold'),
  'review.decision_review.tier': warnedRetirement('It picked the model that reviewed a decision, and went with the decision review;')('review.decision_review.tier'),
  'review.decision_review.effort': warnedRetirement('It set the effort of a decision review, and went with the decision review;')('review.decision_review.effort'),
  'review.triggers.risk_surface.surfaces': warnedRetirement('It said which areas the risky code review watched, and went with that review;')('review.triggers.risk_surface.surfaces'),
  'review.triggers.risk_surface.waive_routing_floor': warnedRetirement('It kept a risky area from making a plan review stricter, and nothing does that anymore;')('review.triggers.risk_surface.waive_routing_floor'),
  'review.reviewers': retiredReviewerKey('review.reviewers'),
  'review.providers.openai.tiers.flagship': retiredReviewerKey('review.providers.openai.tiers.flagship'),
  'review.providers.openai.tiers.balanced': retiredReviewerKey('review.providers.openai.tiers.balanced'),
  'review.providers.openai.tiers.cheap': retiredReviewerKey('review.providers.openai.tiers.cheap'),
  'review.providers.gemini.tiers.flagship': retiredReviewerKey('review.providers.gemini.tiers.flagship'),
  'review.providers.gemini.tiers.balanced': retiredReviewerKey('review.providers.gemini.tiers.balanced'),
  'review.providers.gemini.tiers.cheap': retiredReviewerKey('review.providers.gemini.tiers.cheap'),
  'review.providers.deepseek.tiers.flagship': retiredReviewerKey('review.providers.deepseek.tiers.flagship'),
  'review.providers.deepseek.tiers.balanced': retiredReviewerKey('review.providers.deepseek.tiers.balanced'),
  'review.providers.deepseek.tiers.cheap': retiredReviewerKey('review.providers.deepseek.tiers.cheap'),
  'review.providers.deepinfra.tiers.flagship': retiredReviewerKey('review.providers.deepinfra.tiers.flagship'),
  'review.providers.deepinfra.tiers.balanced': retiredReviewerKey('review.providers.deepinfra.tiers.balanced'),
  'review.providers.deepinfra.tiers.cheap': retiredReviewerKey('review.providers.deepinfra.tiers.cheap'),
  // The old template wrote 3 into every project, so that value is nobody's choice and warns no one; `set` still refuses it.
  'workflow.inline_plan_threshold': Object.freeze({
    replacement: null,
    since: 'v5.1.0',
    quietAt: 3,
    detail: 'the planner agent writes every plan now, so no plan is written in the main session and nothing reads this key; '
      + '`config.mjs unset workflow.inline_plan_threshold` and `config.mjs unset --global workflow.inline_plan_threshold` drop it',
  }),
});

/**
 * The write-face error string for a retired key, or null when it isn't retired. Phrased to name its own fix,
 * like config.mjs's `cannot set through "..."`, so the remediation needs no second lookup.
 * @param {string} key
 * @returns {string|null}
 */
export function retiredKeyError(key) {
  // hasOwn, not a bare `RETIRED_KEYS[key]`: on a plain frozen object, `__proto__`, `constructor` or `toString`
  // resolved to Object.prototype, a truthy "spec" with no since, replacement or detail. That's how
  // `config.mjs check '__proto__=1'` answered `retired in v2.0.0: undefined`, a wrong diagnostic naming a
  // retirement that never happened. It lives here so every caller inherits it, and it's hasOwn and not a check
  // on the spec's shape because a null replacement is a legitimate row, so filtering by value would delete most of the vocabulary.
  const spec = typeof key === 'string' && Object.hasOwn(RETIRED_KEYS, key)
    ? RETIRED_KEYS[key] : undefined;
  if (!spec) return null;
  const since = spec.since || 'v2.0.0';
  return spec.replacement
    ? `retired in ${since}: use "${spec.replacement}" instead (${spec.detail})`
    : `retired in ${since}: ${spec.detail}`;
}

const ABSENT = Symbol('absent');

/**
 * Walks a dotted path through a merged config and returns the final segment's value, or ABSENT when it isn't there.
 * The key being there is the fault, so a null or false value still counts as present. Defensive at every segment:
 * a scalar, array or null where an object was expected is no match, not a throw, because this runs on whatever
 * a user's config holds.
 * @param {any} config
 * @param {string} dotted
 * @returns {unknown}
 */
function valueAt(config, dotted) {
  const parts = dotted.split('.');
  let node = config;
  for (let i = 0; i < parts.length; i++) {
    if (node === null || typeof node !== 'object' || Array.isArray(node)) return ABSENT;
    if (!Object.prototype.hasOwnProperty.call(node, parts[i])) return ABSENT;
    node = node[parts[i]];
  }
  return node;
}

/**
 * One warning string per retired key present in a merged config, in RETIRED_KEYS order, skipping a `quiet` row and a key that holds
 * its row's `quietAt`. The ordinary case is an empty array, so a caller can spread it onto its `warnings` list unconditionally.
 * @param {any} config a MERGED config object (never a file path)
 * @returns {string[]}
 */
export function retiredKeysIn(config) {
  if (config === null || typeof config !== 'object' || Array.isArray(config)) return [];
  const out = [];
  for (const [key, spec] of Object.entries(RETIRED_KEYS)) {
    const value = valueAt(config, key);
    if (value === ABSENT) continue;
    if (spec.quiet || (Object.hasOwn(spec, 'quietAt') && value === spec.quietAt)) continue;
    const since = spec.since || 'v2.0.0';
    out.push(spec.replacement
      ? `config key "${key}" was retired in ${since} and is ignored: use "${spec.replacement}" instead (${spec.detail})`
      : `config key "${key}" was retired in ${since} and is ignored: ${spec.detail}`);
  }
  return out;
}
