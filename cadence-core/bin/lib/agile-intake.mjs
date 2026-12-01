// @ts-check
// agile-intake.mjs - adds one epic and its rough backlog items in one locked, all-or-nothing write (D-18, D-19, D-20, D-27)
// agile.mjs only dispatches here; the epic file and backlog.json go down together through the record library's journal
'use strict';

import { createHash } from 'node:crypto';
import { readdirSync } from 'node:fs';
import { addItem, decisionsProblem, requirementsProblem } from './agile-backlog.mjs';
import { backlogFile, epicFile, epicsDir } from './agile-paths.mjs';
import { EPIC_FIELDS, moveOldCaptures, readBacklogOrSeed, readEpic, recordProblem, underAgileLock, writeTogether } from './agile-records.mjs';
import { DESIGN_FILES } from './seldon-design.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint?: string}} Refused */

const EPIC_KEYS = ['name', 'outcome', 'items'];
const ITEM_KEYS = ['name', 'done_when', 'outcome', 'requirements', 'spine_decisions'];
const ITEM_REQUIRED = ['name', 'done_when'];
// case-blind: on a case-insensitive volume a folder spelled e-01 is E-01's folder, so numbering has to count it
const EPIC_FOLDER = /^E-(\d{2,})$/i;

/** @param {string} detail @returns {Refused} */
const no = (detail) => ({ ok: false, reason: 'invalid', detail });

/** @param {unknown} v */
const plain = (v) => typeof v === 'object' && v !== null && !Array.isArray(v);

/** @param {unknown} v */
const text = (v) => typeof v === 'string';

/**
 * What a payload holds wrong, or null: an unknown or missing field, an empty name, no item, or a field of the wrong kind.
 * @param {unknown} input @returns {string | null}
 */
function payloadProblem(input) {
  if (!plain(input)) return 'the payload is not a JSON object';
  const top = /** @type {Record<string, any>} */ (input);
  for (const k of Object.keys(top)) if (!EPIC_KEYS.includes(k)) return `the payload has a field that isn't set here: ${k}`;
  for (const k of EPIC_KEYS) if (!(k in top)) return `the payload lacks the field ${k}`;
  if (!text(top.name) || top.name.trim() === '') return 'the epic name must be text that is not empty';
  if (!text(top.outcome)) return 'the epic outcome must be text';
  if (!Array.isArray(top.items) || top.items.length === 0) return 'the payload needs at least one item';
  for (const [i, it] of top.items.entries()) {
    const at = `item ${i + 1}`;
    if (!plain(it)) return `${at} is not a JSON object`;
    for (const k of Object.keys(it)) if (!ITEM_KEYS.includes(k)) return `${at} has a field that isn't set here: ${k}`;
    for (const k of ITEM_REQUIRED) if (!(k in it)) return `${at} lacks the field ${k}`;
    if (!text(it.name) || it.name.trim() === '') return `${at} name must be text that is not empty`;
    if (!Array.isArray(it.done_when) || !it.done_when.every(text)) return `${at} field done_when must be a list of text`;
    if ('outcome' in it && !text(it.outcome)) return `${at} field outcome must be text`;
    if ('requirements' in it && requirementsProblem(it.requirements)) return `${at} field requirements ${requirementsProblem(it.requirements)}`;
    if ('spine_decisions' in it && decisionsProblem(it.spine_decisions)) return `${at} field spine_decisions ${decisionsProblem(it.spine_decisions)}`;
  }
  return null;
}

/** The E-NN folders under the epics folder, any letter case, none when it isn't there. @param {string} agile @returns {{ok: true, ids: string[]} | Refused} */
function epicFolders(agile) {
  try {
    return { ok: true, ids: readdirSync(epicsDir(agile)).filter((name) => EPIC_FOLDER.test(name)) };
  } catch (e) {
    return /** @type {any} */ (e)?.code === 'ENOENT' ? { ok: true, ids: [] } : no(`${epicsDir(agile)} can't be read: ${/** @type {any} */ (e)?.message}`);
  }
}

/** The next free epic ID: one past the highest E-NN folder, two digits at least (D-18); refused when the number can't advance. @param {string[]} ids @returns {{ok: true, id: string} | Refused} */
function nextEpicId(ids) {
  let top = 0;
  for (const name of ids) top = Math.max(top, Number(/** @type {RegExpExecArray} */ (EPIC_FOLDER.exec(name))[1]));
  if (!Number.isSafeInteger(top + 1)) return no('the epics folder holds an epic number too large to count past, so no new epic can be numbered');
  return { ok: true, id: `E-${String(top + 1).padStart(2, '0')}` };
}

/**
 * Add one epic and its items, all or nothing. The items go at the bottom of the backlog in payload order, each naming the new epic; the epic
 * keeps the items' requirement IDs and spine decisions, each once, in the order first seen. Nothing refuses because other work is open (D-21).
 * A non-empty `source` is the design's hash: an epic already holding it refuses the call before anything is written (D-09).
 * @param {string} agile @param {unknown} input @param {string} [source]
 * @returns {{ok: true, record: Record<string, any>, items: Record<string, any>[]} | Refused}
 */
export function addEpic(agile, input, source = '') {
  const bad = payloadProblem(input);
  if (bad) return no(bad);
  const given = /** @type {{name: string, outcome: string, items: Record<string, any>[]}} */ (input);
  return underAgileLock(agile, () => {
    const held = epicFolders(agile);
    if (held.ok === false) return held;
    if (source !== '') {
      // an epic that doesn't read valid refuses too, since the check can't be made without it
      for (const id of held.ids.filter((name) => name === name.toUpperCase())) {
        const had = readEpic(agile, id);
        if (had.ok === false) return { ok: /** @type {const} */ (false), reason: 'invalid-record', detail: `${id} doesn't read valid, so whether this design is already added can't be told: ${had.detail}` };
        if (had.record.source === source) return { ok: /** @type {const} */ (false), reason: 'already-added', detail: `this design is already added as ${id} (${had.record.name})`, hint: 'nothing to add; change the design and re-run if it has moved on; nothing was written' };
      }
    }
    const migrated = moveOldCaptures(agile);
    if (migrated) return migrated;
    const made = nextEpicId(held.ids);
    if (made.ok === false) return made;
    const had = readBacklogOrSeed(agile);
    if (had.ok === false) return had;
    let backlog = had.backlog;
    /** @type {Record<string, any>[]} */
    const items = [];
    for (const it of given.items) {
      const added = addItem(backlog, { ...it, name: it.name, epic: made.id, done_when: it.done_when });
      if ('reason' in added) return added;
      backlog = added.backlog;
      items.push(added.item);
    }
    const requirements = [...new Set(items.flatMap((it) => it.requirements))];
    const decisions = new Map();
    for (const d of items.flatMap((it) => it.spine_decisions)) if (!decisions.has(d.id)) decisions.set(d.id, d);
    const epic = { id: made.id, name: given.name, outcome: given.outcome, status: 'open', requirements, spine_decisions: [...decisions.values()], source };
    const wrong = recordProblem(epic, EPIC_FIELDS);
    if (wrong) return no(`the epic ${wrong}`);
    const written = writeTogether(agile, [
      { path: epicFile(agile, made.id), text: `${JSON.stringify(epic, null, 2)}\n` },
      { path: backlogFile(agile), text: `${JSON.stringify(backlog, null, 2)}\n` },
    ]);
    return written.ok === false ? written : { ok: /** @type {const} */ (true), record: epic, items };
  });
}

/** The source a design's epic records: sha256 over the four documents in order, each its name and exact text, so any change to any of them is a different design. @param {Record<string, string | null>} texts */
export function designSource(texts) {
  const hash = createHash('sha256');
  for (const name of DESIGN_FILES) hash.update(`${name}\0${texts[name]}\0`);
  return `sha256:${hash.digest('hex')}`;
}

/** A section's lines as one: the lines Seldon quotes from the user's own words are dropped, the rest trimmed and joined by a space. @param {string} body */
const oneLine = (body) => body.split('\n').filter((l) => !/^\s*>(?:\s|$)/.test(l)).map((l) => l.trim()).filter((l) => l !== '').join(' ');

/**
 * Add the epic a Seldon design describes: its title is the epic's name, the brief's Solution its outcome, and each section of epics.md, in
 * file order, one item (D-15, D-16, D-17). The design's own E- IDs aren't reused. A design with any issue, or a "done when" line the read
 * would drop (D-07 keeps the lines whole), is refused with every problem and nothing written.
 * @param {string} agile
 * @param {{read: {lost: {epic: string, line: string}[], design: any}, issues: object[], texts: Record<string, string | null>}} folder what `readDesignFolder` gives
 */
export function addEpicFromDesign(agile, folder) {
  const { read, issues, texts } = folder;
  const all = [...issues, ...read.lost.map(({ epic, line }) => ({ file: 'epics.md', id: epic, field: 'Done when',
    problem: `the line ${JSON.stringify(line)} is not a "- " item, so its text would be lost` }))];
  if (all.length) {
    return { ok: /** @type {const} */ (false), reason: 'design-refused', issues: all,
      detail: `the design has ${all.length} problem${all.length === 1 ? '' : 's'} - the issues list names each`,
      hint: 'fix each issue in the design folder, by a Seldon rerun of that document or by hand, then re-run; nothing was written' };
  }
  const { design } = read;
  return addEpic(agile, {
    name: design.title, outcome: oneLine(design.brief.Solution ?? ''),
    items: design.phases.map((/** @type {any} */ p) => ({
      name: p.name, done_when: p.success_criteria, outcome: p.description, requirements: p.requirements, spine_decisions: p.spine_decisions,
    })),
  }, designSource(texts));
}
