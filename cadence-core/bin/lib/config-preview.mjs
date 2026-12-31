// @ts-check
// config-preview.mjs - the pure parts of `config.mjs preview`: which file a key lands in, what route decides
// differently, and the preview's answer. No fs, env or spawn: config.mjs runs the
// children and hands this the two reads, so every rule here is tested without a process.
'use strict';

import { isDeepStrictEqual } from 'node:util';
import { isPlainObject } from './text-util.mjs';

// route's reason and warnings are prose about the decision, never part of it, so a wording change isn't a change
const DECISION_SKIP = new Set(['ok', 'reason', 'warnings']);

/**
 * The layer a key is written to: the user-global file for `src: global`, the repository file for everything else,
 * `repo_only` keys included.
 * @param {any} spec
 * @returns {'repo'|'global'}
 */
export const targetLayer = (spec) => (spec && spec.src === 'global' ? 'global' : 'repo');

/**
 * The roles route is asked about: a `roles.<role>.*` pair resolves that role, any `review.*` pair resolves the
 * reviewer. Every other key is compared by its value in force alone.
 * @param {string[]} keys
 * @returns {string[]}
 */
export function rolesFor(keys) {
  const roles = [];
  for (const key of keys) {
    const m = /^roles\.([^.]+)\./.exec(key);
    const role = m ? m[1] : key.startsWith('review.') ? 'cad-reviewer' : null;
    if (role && !roles.includes(role)) roles.push(role);
  }
  return roles;
}

/**
 * What route decides differently between the two sides, field by field. An object field (`reviewer_tiers`)
 * is compared one level down so the answer names `reviewer_tiers.plan`, not the whole map.
 * @param {any} before @param {any} after
 * @returns {{field: string, before: any, after: any}[]}
 */
export function diffDecision(before, after) {
  const changes = [];
  const fields = new Set([...Object.keys(before), ...Object.keys(after)]);
  for (const field of fields) {
    if (DECISION_SKIP.has(field)) continue;
    const b = before[field];
    const a = after[field];
    if (isPlainObject(b) || isPlainObject(a)) {
      const subs = new Set([...Object.keys(isPlainObject(b) ? b : {}), ...Object.keys(isPlainObject(a) ? a : {})]);
      for (const sub of subs) {
        const bv = isPlainObject(b) ? b[sub] : undefined;
        const av = isPlainObject(a) ? a[sub] : undefined;
        if (!isDeepStrictEqual(bv, av)) changes.push({ field: `${field}.${sub}`, before: bv ?? null, after: av ?? null });
      }
    } else if (!isDeepStrictEqual(b, a)) changes.push({ field, before: b ?? null, after: a ?? null });
  }
  return changes;
}

/**
 * The preview's answer from the two reads.
 * @param {{
 *   files: {layer: 'repo'|'global', file: string, section?: string, pairs: {key: string, value: any}[]}[],
 *   otherFile: {repo: string, global: string, section?: string},
 *   before: {rows: Record<string, any>, decisions: Record<string, any>},
 *   after: {rows: Record<string, any>, decisions: Record<string, any>},
 * }} read
 */
export function buildPreview({ files, otherFile, before, after }) {
  const outFiles = files.map(({ layer, file, section, pairs }) => ({
    layer,
    file,
    ...(section !== undefined ? { section } : {}),
    pairs: pairs.map(({ key, value }) => {
      const b = before.rows[key];
      const a = after.rows[key];
      const row = { key, value, before: b.value, after: a.value };
      // a revoke reads off then off in force, so the file's stored value is shown beside it
      if (b.both === true) Object.assign(row, { stored: { before: b[layer], after: a[layer] } });
      if (b.both === true && value === true) {
        const other = layer === 'repo' ? 'global' : 'repo';
        const cell = b[other];
        if (!(cell && cell.state === 'set' && cell.value === true)) {
          Object.assign(row, { second_file: { layer: other, file: otherFile[other], ...(other === 'repo' && otherFile.section !== undefined ? { section: otherFile.section } : {}) }, stays_off: true });
        }
      }
      return row;
    }),
  }));
  const roles = Object.keys(after.decisions);
  const resolves = roles.map((role) => {
    const b = before.decisions[role];
    const a = after.decisions[role];
    if (!b || !a || b.ok !== true || a.ok !== true) {
      return { role, changes: [], unresolved: (a && a.reason) || (b && b.reason) || 'unresolved' };
    }
    return { role, changes: diffDecision(b, a) };
  });
  return { files: outFiles, resolves };
}
