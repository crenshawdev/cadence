// @ts-check
// agile-retro-write.mjs - writes one sprint's retrospective and its Change next items in one locked, journaled write (D-18, D-19)
// agile.mjs only dispatches here; retro.json and backlog.json go down together through the record library's journal, so a stop leaves a journal the next locked call finishes
// sprint promote is the standing rule's write (D-14, D-15): a lesson passes two tests, and only then is a rule written to rules.json, under the same lock and journal
// the model's payload holds What went well, What could we do better and Change next and never Evidence, which this script works out inside the lock (D-09)
'use strict';

import { lstatSync, readFileSync } from 'node:fs';
import { addItem } from './agile-backlog.mjs';
import { backlogFile, landingFile, rulesFile, sprintRetroFile, validSprintNumber } from './agile-paths.mjs';
import { readStored, retroEvidence, validLink } from './agile-retro.mjs';
import { moveOldCaptures, readBacklogOrSeed, readLanding, readSprint, readStory, underAgileLock, writeTogether } from './agile-records.mjs';
import { reviewStanding } from './agile-step.mjs';
import { isPlainObject } from './text-util.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint?: string}} Refused */

const KEYS = ['went_well', 'do_better', 'change_next'];

/** @param {string} detail @param {string} [reason] @returns {Refused} */
const no = (detail, reason = 'invalid') => ({ ok: false, reason, detail });

/** What a payload holds wrong, or null: Evidence, an unknown or missing key, or a list of the wrong kind. @param {unknown} input */
function payloadProblem(input) {
  if (!isPlainObject(input)) return 'the payload is not a JSON object';
  const top = /** @type {Record<string, any>} */ (input);
  if ('evidence' in top) return 'the payload holds evidence, and the script writes Evidence, so leave it out';
  for (const k of Object.keys(top)) if (!KEYS.includes(k)) return `the payload has a field that isn't set here: ${k}`;
  for (const k of KEYS) if (!(k in top)) return `the payload lacks the field ${k}`;
  for (const k of ['went_well', 'do_better']) if (!Array.isArray(top[k]) || !top[k].every((/** @type {unknown} */ x) => typeof x === 'string')) return `${k} must be a list of text`;
  if (!Array.isArray(top.change_next)) return 'change_next must be a list of entries';
  for (const [i, e] of top.change_next.entries()) {
    if (!isPlainObject(e) || !('line' in e) || Object.keys(e).some((k) => k !== 'line' && k !== 'repeats')) return `change_next entry ${i + 1} must be an object holding a line and, if it repeats one, repeats`;
    if (typeof e.line !== 'string' || e.line.trim() === '') return `change_next entry ${i + 1} must hold a line of text that is not empty`;
    if ('repeats' in e && !validLink(e.repeats)) return `change_next entry ${i + 1}'s repeats must be an object holding only sprint, a sprint number, and lesson, a position counted from 1`;
  }
  return null;
}

/**
 * Write sprint `id`'s retrospective: `retro.json` holding the sprint's number, the Evidence worked out here, the two lists, and each Change next line with the ID of the backlog item made from it.
 * A line may carry `repeats`, the link to the earlier lesson it repeats (D-14), stored beside it. Each line becomes a rough item named by its text, with no epic and no "done when" lines, at the bottom of the backlog in payload order (D-11, D-19). Every check comes before the first write: the sprint's review has
 * finished by the rule `step` answers from, and no `retro.json` is there, whatever a file at that path holds, so a retrospective is never written twice and no item is added twice (D-16, D-18).
 * @param {string} agile @param {string} id @param {unknown} input
 * @param {() => any} gitFor the git reads `reviewStanding` makes @param {import('./agile-retro.mjs').Reads} reads
 */
export function writeRetro(agile, id, input, gitFor, reads) {
  const bad = payloadProblem(input);
  if (bad) return no(bad);
  const given = /** @type {{went_well: string[], do_better: string[], change_next: {line: string, repeats?: {sprint: number, lesson: number}}[]}} */ (input);
  return underAgileLock(agile, () => {
    const had = readSprint(agile, id);
    if (had.ok === false) return had;
    const n = had.record.number;
    const held = reviewStanding(n, had.record, gitFor);
    if (held.ok === false) return held;
    if (held.standing !== 'finished') return no(`sprint ${n}'s review has not finished (${held.standing}), so it has no retrospective yet`, 'review-not-finished');
    const file = sprintRetroFile(agile, n);
    try { lstatSync(file); return no(`sprint ${n} already has ${file}, and a retrospective is never rewritten`, 'already-written'); } catch (e) {
      if (/** @type {any} */ (e)?.code !== 'ENOENT') return no(`${file} can't be read: ${/** @type {any} */ (e)?.message}`, 'invalid-record');
    }
    const got = retroEvidence(agile, id, reads);
    if (got.ok === false) return got;
    const migrated = moveOldCaptures(agile);
    if (migrated) return migrated;
    const read = readBacklogOrSeed(agile);
    if (read.ok === false) return read;
    let backlog = read.backlog;
    /** @type {Record<string, any>[]} */
    const items = [];
    for (const { line } of given.change_next) {
      const made = addItem(backlog, { name: line, epic: '', done_when: [] });
      if ('reason' in made) return made;
      backlog = made.backlog;
      items.push(made.item);
    }
    const record = { sprint: n, evidence: got.evidence, went_well: given.went_well, do_better: given.do_better,
      change_next: given.change_next.map((e, i) => ({ line: e.line, item: items[i].id, ...(e.repeats ? { repeats: { sprint: e.repeats.sprint, lesson: e.repeats.lesson } } : {}) })) };
    const text = (/** @type {unknown} */ v) => `${JSON.stringify(v, null, 2)}\n`;
    const written = writeTogether(agile, [{ path: file, text: text(record) }, ...(items.length ? [{ path: backlogFile(agile), text: text(backlog) }] : [])]);
    return written.ok === false ? written : { ok: /** @type {const} */ (true), record, items };
  });
}

const RULE_KEYS = ['text', 'sprint', 'lesson', 'repeats', 'commit'];

/** What a rules file holds wrong, or null: `{rules: [...]}`, each rule exactly its five fields and none twice for one lesson. @param {unknown} rec */
function rulesProblem(rec) {
  if (!isPlainObject(rec) || Object.keys(rec).length !== 1 || !Array.isArray(rec.rules)) return 'is not {rules: [...]}';
  /** @type {Set<string>} */
  const seen = new Set();
  for (const [i, r] of rec.rules.entries()) {
    const at = `rule ${i + 1}`;
    if (!isPlainObject(r) || Object.keys(r).length !== RULE_KEYS.length || !RULE_KEYS.every((k) => k in r)) return `${at} is not an object of exactly ${RULE_KEYS.join(', ')}`;
    if (typeof r.text !== 'string' || r.text.trim() === '') return `${at} holds no text`;
    if (typeof r.sprint !== 'number' || !validSprintNumber(r.sprint) || !Number.isSafeInteger(r.lesson) || r.lesson < 1) return `${at} names no sprint and position`;
    if (!validLink(r.repeats)) return `${at} holds no link to the lesson it repeats`;
    if (typeof r.commit !== 'string' || !/^[0-9a-f]{40,64}$/.test(r.commit)) return `${at} holds no full commit ID`;
    const lesson = `${r.sprint}/${r.lesson}`;
    if (seen.has(lesson)) return `${at} is a second rule for sprint ${r.sprint} lesson ${r.lesson}`;
    seen.add(lesson);
  }
  return null;
}

/** The rules file read and checked, none yet when it isn't there. A link, a folder or a file that doesn't read valid is refused naming it. @param {string} agile @returns {{ok: true, rules: Record<string, any>[]} | Refused} */
function readRules(agile) {
  const file = rulesFile(agile);
  let st;
  try { st = lstatSync(file); } catch (e) {
    return /** @type {any} */ (e)?.code === 'ENOENT' ? { ok: true, rules: [] } : no(`${file} can't be read: ${/** @type {any} */ (e)?.message}`, 'invalid-record');
  }
  if (!st.isFile()) return no(`${file} is a link or folder, not a record`, 'invalid-record');
  let rec;
  try { rec = JSON.parse(readFileSync(file, 'utf8')); } catch (e) { return no(`${file} isn't JSON: ${/** @type {any} */ (e)?.message}`, 'invalid-record'); }
  const bad = rulesProblem(rec);
  return bad ? no(`${file} ${bad}`, 'invalid-record') : { ok: true, rules: rec.rules };
}

/**
 * The git reads a promotion makes, handed over so this file runs no git child (D-15): `commit` answers `{ok: true, sha}` for the commit a value names, `{ok: false, why}` when it names none and a refusal when git can't answer;
 * `own` answers `{ok: true, picks}` for the commits a closed range holds past its first, with the same two failures, and `copies` answers `{ok: true, copies: {copy, originals}[]}` for the commits a landing branch
 * holds past its base, each with the originals it is the copy of, or a refusal when git can't answer.
 * @typedef {{commit: (value: string) => any, own: (range: {first: string, last: string}) => any, copies: (landing: {base: string, tip: string, picks: string[]}) => any}} PromoteReads
 */

/**
 * Why a lesson's link fails the "happened twice" test (D-14), or null: it must name a lesson that is in the stored retrospective of a sprint other than `n`.
 * @param {string} agile @param {number} n @param {{sprint: number, lesson: number} | undefined} link
 */
function linkProblem(agile, n, link) {
  if (link === undefined) return `the lesson has no link: it names no earlier lesson it repeats`;
  if (link.sprint === n) return `its link names sprint ${n}, the sprint's own retrospective, not another sprint's`;
  const there = readStored(agile, link.sprint);
  if (there.ok === false) return there.reason === 'no-record' ? `its link names sprint ${link.sprint}, which has no retrospective` : `its link names sprint ${link.sprint}, whose retrospective doesn't read: ${there.detail}`;
  const held = there.record.change_next.length;
  return link.lesson > held ? `its link names lesson ${link.lesson} of sprint ${link.sprint}, whose retrospective holds ${held}` : null;
}

/**
 * Whether `sha` is one of the own commits of a closed range of a story sprint `sprintRec` lists (D-15): an open range counts as absent, and a range git can't read counts for nothing and is named.
 * @param {string} agile @param {Record<string, any>} sprintRec @param {string} sha @param {PromoteReads} reads
 * @returns {{ok: true, held: boolean, unread: string[]} | Refused}
 */
function inRanges(agile, sprintRec, sha, reads) {
  /** @type {string[]} */
  const unread = [];
  for (const story of sprintRec.stories) {
    const got = readStory(agile, story);
    if (got.ok === false) return got;
    for (const [i, range] of got.record.range.entries()) {
      if (range.last === '') continue;
      const picks = reads.own(range);
      if (picks.ok === true) { if (picks.picks.includes(sha)) return { ok: true, held: true, unread }; continue; }
      if ('why' in picks) unread.push(`${story} range ${i + 1}: ${picks.why}`);
      else return picks;
    }
  }
  return { ok: true, held: false, unread };
}

/**
 * Whether `sha` is the landed copy of an own commit of the sent-back sprint's stories (D-15), told by the landing's working file and the landing branch's commits. A file that isn't there or doesn't read tells nothing, so the answer
 * says the file is what is missing and never passes the commit unchecked.
 * @param {string} agile @param {Record<string, any>} sprintRec @param {string} sha @param {PromoteReads} reads
 * @returns {{ok: true, held: boolean, why: string} | Refused}
 */
function copyHeld(agile, sprintRec, sha, reads) {
  const landing = readLanding(agile, sprintRec.number);
  if (landing.ok === false) {
    const file = landingFile(agile, sprintRec.number);
    return { ok: true, held: false, why: landing.reason === 'no-record' ? `, and the landing's file ${file} is missing, so a landed copy can't be told from any other commit`
      : `, and the landing's file ${file} doesn't read, so a landed copy can't be told from any other commit: ${landing.detail}` };
  }
  const { landing_base: base, picked_tip: tip, accepted } = landing.record;
  if (tip === '' || base === '') return { ok: true, held: false, why: '' };
  const got = reads.copies({ base, tip, picks: accepted.flatMap((/** @type {{picks: string[]}} */ a) => a.picks) });
  if (got.ok === false) return got;
  const copy = got.copies.find((/** @type {{copy: string}} */ c) => c.copy === sha);
  if (copy === undefined) return { ok: true, held: false, why: '' };
  for (const original of copy.originals) {
    const held = inRanges(agile, sprintRec, original, reads);
    if (held.ok === false || held.held) return held.ok === false ? held : { ok: true, held: true, why: '' };
  }
  return { ok: true, held: false, why: '' };
}

/**
 * Promote lesson `lesson` of sprint `id`'s stored retrospective to a standing rule in `rules.json`, citing `commit` (D-14, D-15). Both tests are made before anything is written: the lesson's link names a lesson in another sprint's retrospective,
 * and the commit is one of the own commits of a closed range of the sprint's stories. A promotion that fails either is refused naming which, and one that fails both names both. A lesson already promoted answers ok and leaves the file as it is.
 * @param {string} agile @param {string} id @param {string} lesson the position counted from 1 @param {string} commit @param {PromoteReads} reads
 */
export function promoteLesson(agile, id, lesson, commit, reads) {
  if (!/^[1-9][0-9]{0,8}$/.test(lesson)) return no(`${JSON.stringify(lesson)} is not a lesson position like 1`, 'bad-lesson');
  const position = Number(lesson);
  return underAgileLock(agile, () => {
    const had = readSprint(agile, id);
    if (had.ok === false) return had;
    const n = had.record.number;
    const stored = readStored(agile, n);
    if (stored.ok === false) return stored;
    /** @type {{line: string, repeats?: {sprint: number, lesson: number}}} */
    const entry = stored.record.change_next[position - 1];
    if (entry === undefined) return no(`sprint ${n}'s retrospective holds ${stored.record.change_next.length} lessons, and none at position ${position}`, 'no-lesson');
    const rules = readRules(agile);
    if (rules.ok === false) return rules;
    const link = linkProblem(agile, n, entry.repeats);
    /** @type {string | null} */
    let diff = null;
    const named = reads.commit(commit);
    if (named.ok === false) {
      if (!('why' in named)) return named;
      diff = named.why;
    } else {
      const held = inRanges(agile, had.record, named.sha, reads);
      if (held.ok === false) return held;
      if (!held.held) {
        // a sent-back sprint's accepted stories reached the release branch as copies the landing picked, and the ranges still name the originals (D-15)
        const copy = had.record.review === 'sent-back' ? copyHeld(agile, had.record, named.sha, reads) : { ok: /** @type {const} */ (true), held: false, why: '' };
        if (copy.ok === false) return copy;
        if (!copy.held) diff = `commit ${named.sha.slice(0, 10)} is none of the own commits of a closed range recorded for sprint ${n}'s stories${held.unread.length ? ` (unread: ${held.unread.join('; ')})` : ''}${copy.why}`;
      }
    }
    if (link !== null || diff !== null) {
      const reason = link !== null && diff !== null ? 'no-link-commit-outside' : link !== null ? 'no-link' : 'commit-outside';
      return { ok: false, reason, detail: [link, diff].filter((x) => x !== null).join('; and '),
        hint: 'a lesson becomes a standing rule once its retrospective links it to a lesson in another sprint\'s retrospective and the commit it cites is one of the sprint\'s stories\'; nothing was written' };
    }
    const sha = /** @type {{sha: string}} */ (named).sha;
    const already = rules.rules.find((r) => r.sprint === n && r.lesson === position);
    if (already) return { ok: /** @type {const} */ (true), added: false, rule: already };
    const rule = { text: entry.line, sprint: n, lesson: position, repeats: { sprint: /** @type {any} */ (entry.repeats).sprint, lesson: /** @type {any} */ (entry.repeats).lesson }, commit: sha };
    const written = writeTogether(agile, [{ path: rulesFile(agile), text: `${JSON.stringify({ rules: [...rules.rules, rule] }, null, 2)}\n` }]);
    return written.ok === false ? written : { ok: /** @type {const} */ (true), added: /** @type {const} */ (true), rule };
  });
}
