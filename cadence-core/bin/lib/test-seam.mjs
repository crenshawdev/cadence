// @ts-check
// the one sentinel that opens the test-only overrides (schema, plugin manifest, detect-commands reachability, the landing suite's time bound)
// each one changes an enforced answer, so a repo's .envrc can't set one without this
// read by presence, never ||: an empty CADENCE_DETECT_REACHABLE means nothing is on PATH, not "probe for real"
// not a privilege boundary, just a named surface; CADENCE_GLOBAL_CONFIG stays ungated, it's a documented relocation
// pure lib: no fs, no emit, no imports, reads of process.env and no writes; callers pass their shipped path in
'use strict';

/**
 * True only when `CADENCE_TEST_SEAM` is exactly `1`. Anything else - unset,
 * empty, `true`, `0`, `01`, ` 1 ` - reads as closed, so the gate can never be
 * opened by an accidental spelling.
 * @returns {boolean}
 */
export function testSeamOpen() {
  return process.env.CADENCE_TEST_SEAM === '1';
}

/**
 * Where a script reads config.schema.json: `CADENCE_CONFIG_SCHEMA` when the seam is open and it is set, else the
 * caller's shipped path.
 * @param {string} shipped
 * @returns {string}
 */
export function schemaPath(shipped) {
  return (testSeamOpen() && process.env.CADENCE_CONFIG_SCHEMA) || shipped;
}

/**
 * Where a script reads plugin.json: `CADENCE_PLUGIN_MANIFEST` when the seam is open and it is set, else the
 * caller's shipped path.
 * @param {string} shipped
 * @returns {string}
 */
export function manifestPath(shipped) {
  return (testSeamOpen() && process.env.CADENCE_PLUGIN_MANIFEST) || shipped;
}

/**
 * The landing suite's time bound and the grace before its SIGKILL, in ms: `CADENCE_SUITE_TIMEOUT_MS` and `CADENCE_SUITE_GRACE_MS`
 * when the seam is open and the value is a positive whole number, else the caller's. A repository's environment can't shorten either.
 * @param {number} bound @param {number} grace
 * @returns {{bound: number, grace: number}}
 */
export function suiteBounds(bound, grace) {
  if (!testSeamOpen()) return { bound, grace };
  const read = (/** @type {string} */ name, /** @type {number} */ shipped) => {
    const n = Number(process.env[name]);
    return Number.isSafeInteger(n) && n > 0 ? n : shipped;
  };
  return { bound: read('CADENCE_SUITE_TIMEOUT_MS', bound), grace: read('CADENCE_SUITE_GRACE_MS', grace) };
}
