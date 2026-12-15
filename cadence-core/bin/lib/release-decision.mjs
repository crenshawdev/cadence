// @ts-check
// release-decision.mjs - how two versions compare, and how a given one is spelled. No I/O, and bad input never throws.

/**
 * Normalize the explicit shipping version into bare semver. Total: a non-string, empty or whitespace-only value returns
 * null, never an invented version, One leading `v` is
 * stripped so the manifest carries `1.1.0-rc.2`, not `v1.1.0-rc.2`.
 *
 * @param {string|null|undefined} argVersion
 * @returns {string | null}
 */
export function normalizeTargetVersion(argVersion) {
  if (typeof argVersion !== 'string') return null;
  const raw = argVersion.trim();
  if (!raw) return null;
  return raw.replace(/^v/, '');
}

// the anchored full-semver grammar (semver.org §2, §9, §10), with one home: `parseVersion` is module-private so no
// second reader can drift. `1.0`, `latest`, `01.2.3` and `''` fail. A leading `v` isn't accepted here, because
// normalizeTargetVersion strips it and accepting it in two places is how the two drift.
const NUM_ID = '0|[1-9]\\d*';
const ALNUM_ID = '\\d*[A-Za-z-][0-9A-Za-z-]*';
const PRE_ID = `(?:${NUM_ID}|${ALNUM_ID})`;
const BUILD_ID = '[0-9A-Za-z-]+';
const SEMVER_RE = new RegExp(
  `^(${NUM_ID})\\.(${NUM_ID})\\.(${NUM_ID})(?:-(${PRE_ID}(?:\\.${PRE_ID})*))?(?:\\+(?:${BUILD_ID}(?:\\.${BUILD_ID})*))?$`,
);

/**
 * Parse a version into its precedence-bearing parts, or null when out of grammar. The numeric parts stay strings, since
 * JS numbers lose precision (see compareNumericIds). Build metadata is dropped: §11 excludes it from precedence.
 * @param {string|null|undefined} v
 * @returns {{ major:string, minor:string, patch:string, pre:string[] } | null}
 */
function parseVersion(v) {
  if (typeof v !== 'string') return null;
  const m = SEMVER_RE.exec(v);
  if (!m) return null;
  return { major: m[1], minor: m[2], patch: m[3], pre: m[4] ? m[4].split('.') : [] };
}

/**
 * Compare two canonical digit runs numerically: length first, then lexicographically. That equals numeric order at any
 * magnitude, where a Number compare calls two distinct versions equal above MAX_SAFE_INTEGER.
 * @param {string} a @param {string} b @returns {-1|0|1}
 */
function compareNumericIds(a, b) {
  if (a.length !== b.length) return a.length < b.length ? -1 : 1;
  if (a === b) return 0;
  return a < b ? -1 : 1;
}

/**
 * Compare two prerelease identifiers (§11): numeric ones numerically, alphanumeric ones by ASCII order, and a numeric
 * one always ranks below an alphanumeric one.
 * @param {string} a @param {string} b @returns {-1|0|1}
 */
function comparePreIds(a, b) {
  const aNum = /^\d+$/.test(a);
  const bNum = /^\d+$/.test(b);
  if (aNum && bNum) return compareNumericIds(a, b);
  if (aNum) return -1;
  if (bNum) return 1;
  if (a === b) return 0;
  return a < b ? -1 : 1;
}

/**
 * Two closed releases, newest first: a semver one by its version and above any that isn't, and the rest by mtime, since a
 * name like release-9 says nothing about order. One order for the start and the land, so the two never pick differently.
 * @param {{version: string, at: number}} a @param {{version: string, at: number}} b @returns {number}
 */
export function newerRelease(a, b) {
  const [x, y] = [normalizeTargetVersion(a.version), normalizeTargetVersion(b.version)];
  const [sa, sb] = [parseVersion(x) !== null, parseVersion(y) !== null];
  if (sa && sb) return -(compareParsed(x, y) ?? 0) || b.at - a.at;
  return sa !== sb ? (sa ? -1 : 1) : b.at - a.at;
}

export function releaseTag(version, tags, workflows) {
  if (!/^\d/.test(version)) return version;
  if (tags.includes('v' + version)) return 'v' + version;
  const trigger = workflows.some((text) => /^\s*tags:\s*(?:\[\s*|\n\s*-\s*)?['"]?v(?:\*|\[|\d)/m.test(text));
  return trigger || tags.some((name) => /^v\d+\.\d+/.test(name)) ? 'v' + version : version;
}

/** @param {string|null|undefined} a @param {string|null|undefined} b @returns {-1|0|1|null} */
function compareParsed(a, b) {
  const x = parseVersion(a);
  const y = parseVersion(b);
  if (!x || !y) return null;

  let c = compareNumericIds(x.major, y.major);
  if (c === 0) c = compareNumericIds(x.minor, y.minor);
  if (c === 0) c = compareNumericIds(x.patch, y.patch);
  if (c !== 0) return c;

  // A prerelease sorts below its own release (1.0.0-rc.1 < 1.0.0).
  if (x.pre.length === 0 && y.pre.length === 0) return 0;
  if (x.pre.length === 0) return 1;
  if (y.pre.length === 0) return -1;

  const shared = Math.min(x.pre.length, y.pre.length);
  for (let i = 0; i < shared; i++) {
    const p = comparePreIds(x.pre[i], y.pre[i]);
    if (p !== 0) return p;
  }
  if (x.pre.length === y.pre.length) return 0;
  return x.pre.length < y.pre.length ? -1 : 1;
}
