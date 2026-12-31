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

/**
 * The row all eight `risk.override.<surface>` bools share. Only the surface differs, and the detail names it as the
 * value to add to the waiver list. `replacement` stays null: the old keys were per-surface bools and the new one is an
 * `array_enum`, so `use "<key>" instead` would read as a drop-in and `set ...=true` on it is refused. The pointer rides `detail`.
 * @param {string} surface
 * @returns {RetiredKey}
 */
const retiredRiskOverride = (surface) => Object.freeze({
  replacement: null,
  since: 'v2.7.0',
  detail: 'removed with the dispatch-time risk floor - the plan-time floor replaced it, so to waive it '
    + `for \`${surface}\`, add \`${surface}\` to the list at review.triggers.risk_surface.waive_routing_floor; `
    + 'the commit-time risk_surface review still judges the actual diff',
});

/**
 * The row the four workflow switches share. Each one's on path became the only path, so the detail says what runs now.
 * @param {string} key
 * @param {string} now what Cadence does in place of the switch
 * @returns {RetiredKey}
 */
const retiredWorkflowSwitch = (key, now) => Object.freeze({
  replacement: null,
  since: 'v4.4.0',
  detail: `its on path is now the only path, so ${now}. Nothing reads this key; `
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
    replacement: 'model.escalate_on_failure',
    detail: 'escalation is no longer gated behind the retired `auto` mode; it is '
      + 'honoured on every dispatch, for every role',
  }),
  'model.auto.ceiling': Object.freeze({
    replacement: null,
    detail: 'removed with the `auto` mode - escalation no longer steps a spend '
      + 'ladder, so there is no ceiling for it to stop at',
  }),
  'model.auto.max_escalations': Object.freeze({
    replacement: null,
    detail: 'removed with the `auto` mode - a role escalates to exactly one rung, '
      + "the retry rung its own routing cell names, so there is no second step to cap",
  }),
  'workflow.subagent_timeout': Object.freeze({
    replacement: null,
    since: 'v2.7.0',
    detail: 'removed because nothing could enforce it - no code read the key, '
      + 'and the host spawn seam takes no timeout and offers no cancel, so a '
      + 'dispatch runs until it returns; size plans with workflow.max_plan_tasks '
      + 'instead, which is the real lever on what one dispatch costs',
  }),
  'risk.override.auth': retiredRiskOverride('auth'),
  'risk.override.migrations': retiredRiskOverride('migrations'),
  'risk.override.billing': retiredRiskOverride('billing'),
  'risk.override.concurrency': retiredRiskOverride('concurrency'),
  'risk.override.destructive': retiredRiskOverride('destructive'),
  'risk.override.secrets': retiredRiskOverride('secrets'),
  'risk.override.api_contract': retiredRiskOverride('api_contract'),
  'risk.override.untrusted_input': retiredRiskOverride('untrusted_input'),
  'git.release_branch_name': quietRetirement('The release branch is recorded in local Git config as cadence.releaseBranch.')('git.release_branch_name'),
  'review.mode': quietRetirement("Each reviewer's findings are checked separately.")('review.mode'),
  'review.triggers.pre_ship.gate': Object.freeze({
    replacement: null,
    since: 'v3.2.0',
    detail: 'the pre-ship trigger was removed - it was a fourth adversarial '
      + 'pass over work risk_surface, diff and plan had already cleared, at the '
      + 'one point where acting on a finding means committing on top of what is '
      + 'being published; /cad-land now fires no review and its unattended '
      + 'close halts on the risk_surface survivors the phase already recorded',
  }),
  'review.triggers.pre_ship.tier': Object.freeze({
    replacement: null,
    since: 'v3.2.0',
    detail: 'removed with the pre-ship trigger - there is no fire left for a '
      + 'model tier to select; set review.triggers.risk_surface.tier for the '
      + 'gate that still runs on this branch\'s work',
  }),
  'review.triggers.pre_ship.effort': Object.freeze({
    replacement: null,
    since: 'v3.2.0',
    detail: 'removed with the pre-ship trigger - there is no fire left for a '
      + 'reasoning effort to reach; set review.triggers.risk_surface.effort for '
      + 'the gate that still runs on this branch\'s work',
  }),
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
  'planning.workflow_plans': retiredWorkflowSwitch('planning.workflow_plans',
    'plans always carry what a workflow needs, and each agent reads its composed input'),
  'workflow.use_workflows': retiredWorkflowSwitch('workflow.use_workflows',
    'an adjudicated review runs as a workflow whenever the Workflow tool is available'),
  'workflow.multi_workflow': retiredWorkflowSwitch('workflow.multi_workflow',
    'workflows can run at the same time, and none waits for another'),
  'workflow.execute_workflows': retiredWorkflowSwitch('workflow.execute_workflows',
    '/cad-next runs a wave of more than one story as a workflow whenever the Workflow tool is available'),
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
  'review.triggers.risk_surface.gate': quietRetirement('The risky code review always blocks, so there is no gate to pick.', 'v6.0.1')('review.triggers.risk_surface.gate'),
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
