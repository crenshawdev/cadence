// @ts-check
// the shared guard for numeric flags: only a clean integer string passes, so a bad `--total` (#42) or `--attempt`
// (#45.2) never coerces to NaN or to a wrong-but-valid int like Number(true)===1
// the range is part of the grammar: `--total 9007199254740993` would arrive as `9007199254740992` with ok:true, so the
// predicate is isSafeInteger, not isInteger
// no emit, no I/O: callers own their reason string (`bad-args` vs `usage`) and this only classifies
'use strict';

/**
 * @param {unknown} raw
 * @returns {{ok: true, value: number} | {ok: false}}
 */
export function requireInt(raw) {
  if (typeof raw !== 'string') return { ok: false };
  const trimmed = raw.trim();
  if (trimmed === '') return { ok: false };
  const n = Number(trimmed);
  if (Number.isNaN(n) || !Number.isSafeInteger(n)) return { ok: false };
  return { ok: true, value: n };
}
