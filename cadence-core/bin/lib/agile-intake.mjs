// @ts-check
// agile-intake.mjs - adds one epic and its rough backlog items in one locked, all-or-nothing write (D-18, D-19, D-20, D-27)
// agile.mjs only dispatches here; the epic file and backlog.json go down together through the record library's journal
'use strict';

import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { dirname, relative, resolve } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { boundedRun } from './bounded-run.mjs';
import { addItem, decisionsProblem, requirementsProblem } from './agile-backlog.mjs';
import { highestIds, readHighest } from './agile-carry.mjs';
import { backlogFile, epicFile, epicsDir, oldCaptureFile, requirementsFile } from './agile-paths.mjs';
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
 * Which of `ids` sit at or below the highest a switch or a conversion carried for their prefix, by number: XX-5, XX-05 and XX-03 all sit under a carried
 * XX-05. A prefix with nothing carried never refuses (D-13). An agile/REQUIREMENTS.md that isn't there carries nothing; one that can't be read refuses.
 * @param {string} agile @param {string[]} ids @returns {{ok: true, used: {id: string, top: string}[]} | Refused}
 */
function usedIds(agile, ids) {
  let text = '';
  try {
    text = readFileSync(requirementsFile(agile), 'utf8');
  } catch (e) {
    if (/** @type {any} */ (e)?.code !== 'ENOENT') return no(`${requirementsFile(agile)} can't be read, so the carried requirement numbers can't be known: ${/** @type {any} */ (e)?.message}`);
  }
  const split = (/** @type {string} */ id) => { const m = /^(.+-|#)(\d+)$/.exec(id); return m === null ? null : { prefix: m[1], n: Number(m[2]) }; };
  const top = new Map(highestIds(readHighest(text)).map((id) => [split(id)?.prefix, id]));
  const used = [];
  for (const id of new Set(ids)) {
    const got = split(id);
    const carried = got === null ? undefined : top.get(got.prefix);
    if (got !== null && carried !== undefined && got.n <= /** @type {{n: number}} */ (split(carried)).n) used.push({ id, top: carried });
  }
  return { ok: true, used };
}

/**
 * Add one epic and its items, all or nothing. The items go at the bottom of the backlog in payload order, or at its top with `at` 'top', each naming the new epic; the epic
 * keeps the items' requirement IDs and spine decisions, each once, in the order first seen. Nothing refuses because other work is open (D-21).
 * A non-empty `source` is the design's hash: an epic already holding it refuses the call before anything is written (D-09). `design` are the
 * requirement IDs that design declares and names; any at or below a carried highest refuses it, under the same lock as the write (D-13).
 * @param {string} agile @param {unknown} input @param {string} [source] @param {string[]} [design] @param {'top' | 'bottom'} [at]
 * @returns {{ok: true, record: Record<string, any>, items: Record<string, any>[], resumed: boolean, paths: string[]} | Refused}
 */
export function addEpic(agile, input, source = '', design = [], at = 'bottom') {
  const bad = payloadProblem(input);
  if (bad) return no(bad);
  const given = /** @type {{name: string, outcome: string, items: Record<string, any>[]}} */ (input);
  return underAgileLock(agile, () => {
    const held = epicFolders(agile);
    if (held.ok === false) return held;
    const root = dirname(dirname(resolve(agile)));
    const status = (file) => boundedRun('git', ['--no-optional-locks', '--literal-pathspecs', 'status', '--porcelain',
      '--untracked-files=all', '--', relative(root, resolve(file))], { cwd: root, timeout: 10000 });
    const uncommitted = (id) => /^(?:\?\?|A[ M]) /.test(status(epicFile(agile, id)).stdout);
    const receipt = (record, items, resumed) => {
      const paths = [epicFile(agile, record.id), backlogFile(agile)];
      // the backlog names the epics of a run that stopped before its commit, so their records go with it
      for (const id of held.ids) if (id !== record.id && uncommitted(id)) paths.push(epicFile(agile, id));
      if (/^(?: D|D ) /.test(status(oldCaptureFile(agile)).stdout)) paths.push(oldCaptureFile(agile));
      return { ok: /** @type {const} */ (true), record, items, resumed, paths: paths.map((p) => relative(root, resolve(p))) };
    };
    if (held.ids.length) {
      // an epic that doesn't read valid refuses too, since the check can't be made without it
      for (const id of held.ids.filter((name) => name === name.toUpperCase())) {
        const had = readEpic(agile, id);
        if (had.ok === false) return { ok: /** @type {const} */ (false), reason: 'invalid-record', detail: `${id} doesn't read valid, so whether this design is already added can't be told: ${had.detail}` };
        if (had.record.source !== source) continue;
        if (had.record.name === given.name && had.record.outcome === given.outcome) {
          const prior = readBacklogOrSeed(agile);
          if (prior.ok === false) return prior;
          const items = prior.backlog.items.filter((it) => it.epic === id);
          const same = items.length === given.items.length && items.every((it, i) =>
            isDeepStrictEqual(it, { id: it.id, epic: id, outcome: '', requirements: [], spine_decisions: [], ...given.items[i] }));
          const pending = status(epicFile(agile, id));
          if (same && (/^(?:\?\?|A ) /.test(pending.stdout) || (!source && !pending.ok))) return receipt(had.record, items, true);
        }
        if (source) return { ok: /** @type {const} */ (false), reason: 'already-added', detail: `this design is already added as ${id} (${had.record.name})`, hint: 'nothing to add; change the design and re-run if it has moved on; nothing was written' };
      }
    }
    if (design.length) {
      const carried = usedIds(agile, design);
      if (carried.ok === false) return carried;
      if (carried.used.length) {
        return { ok: /** @type {const} */ (false), reason: 'requirement-ids-used',
          detail: `${carried.used.map((u) => `${u.id} (${u.top} is the highest carried for its prefix)`).join(', ')} ${carried.used.length === 1 ? 'is' : 'are'} used already, and an ID names one requirement for good`,
          hint: "renumber each past the highest carried for its prefix, in the design's prd.md and in every epics.md Requirements line that names it, by a Seldon rerun or by hand, then re-run; nothing was written" };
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
    if (at === 'top') {
      const fresh = items.map((it) => it.id);
      backlog = { ...backlog, order: [...fresh, ...backlog.order.filter((e) => !fresh.includes(e))] };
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
    return written.ok === false ? written : receipt(epic, items, false);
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
 * @param {'top' | 'bottom'} [at] where in the backlog the items go
 */
export function addEpicFromDesign(agile, folder, at = 'bottom') {
  const { read, issues, texts } = folder;
  const all = [...issues, ...read.lost.map(({ epic, line }) => ({ file: 'epics.md', id: epic, field: 'Done when',
    problem: `the line ${JSON.stringify(line)} is not a "- " item, so its text would be lost` }))];
  if (all.length) {
    return { ok: /** @type {const} */ (false), reason: 'design-refused', issues: all,
      detail: `the design has ${all.length} problem${all.length === 1 ? '' : 's'} - the issues list names each`,
      hint: 'fix each issue in the design folder, by a Seldon rerun of that document or by hand, then re-run; nothing was written' };
  }
  const { design } = read;
  const names = new Map(design.phases.map((p) => [p.epic, p.name]));
  const scope = (p) => {
    const dependencies = p.builds_on.map((id) => `${id} (${names.get(id)})`).join(', ') || 'None';
    return `${p.epic} (${p.name})\nBoundaries: ${p.boundaries}\nDepends on: ${dependencies}`;
  };
  return addEpic(agile, {
    name: design.title, outcome: [oneLine(design.brief.Solution ?? ''), ...design.phases.map(scope)].join('\n\n'),
    items: design.phases.map((/** @type {any} */ p) => ({
      name: p.name, done_when: p.success_criteria, outcome: `${p.description}\n\n${scope(p)}`, requirements: p.requirements, spine_decisions: p.spine_decisions,
    })),
  }, designSource(texts), [...design.requirements.map((/** @type {any} */ q) => q.id), ...design.phases.flatMap((/** @type {any} */ p) => p.requirements)], at);
}
