#!/usr/bin/env node
// @ts-check
// cad-backlog.mjs - what /cad-backlog looks up and saves in the Cadence 7 database
// Usage: cad-backlog.mjs panel|box|print|line   the same calls as cad-agile.mjs, which holds everything both commands share
'use strict';

import { realpathSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { DONE, EDIT_NAMES, EPIC_NAMES, NO_SETUP, NUMBER, database, edit, epicLines, epicOf, epicQuestions, isSetupName, main, notEdited, openOne, programOf, readEdit, readFlags, refuse, setUp, settle, stillOpen, whichOf } from './cad-agile.mjs';

/** @typedef {import('./cad-agile.mjs').Row} Row */
/** @typedef {import('./cad-agile.mjs').Round} Round */
/** @typedef {import('./cad-agile.mjs').Asked} Asked */
/** @typedef {import('./cad-agile.mjs').LookUp} LookUp */

// --- item ---

const ITEM_QUESTION = { name: 'Item', ask: "What's the item? One line is enough.", required: true };
const TYPE_QUESTION = {
  name: 'Type',
  ask: 'Is it a story, a bug or a spike?',
  choices: ['Story', 'Bug', 'Spike'],
  reasons: 'Most items are stories.',
  downside: "If it's a bug or a spike, you have to change it later.",
};
const EPIC_QUESTION = { name: 'Epic', ask: 'Which epic? Type its number.', required: true };
const ITEM_NAMES = [ITEM_QUESTION, TYPE_QUESTION, EPIC_QUESTION].map((q) => q.name);

const FLAGS = { '--story': null, '--bug': null, '--spike': null, '--epic': NUMBER };

const flagOf = (/** @type {string} */ type) => `--${type.toLowerCase()}`;

/** What an item's flags say about its type and epic. @param {Record<string, string[]>} found */
const readItemFlags = (found) => settle({
  Type: TYPE_QUESTION.choices.filter((type) => found[flagOf(type)]),
  Epic: found['--epic'] ?? [],
});

/** With one open epic and nothing said about another, the item goes there and there's nothing to ask. @param {{ answers: Record<string, string>, doubts: Record<string, string> }} said @param {Row[]} epics */
const epicQuestion = ({ answers, doubts }, epics) => (epics.length === 1 && !answers.Epic && !doubts.Epic ? [] : [whichOf(EPIC_QUESTION, epics, 'epic')]);

/** @param {Record<string, string>} answers @param {Row[]} epics */
const epicFrom = (answers, epics) => (answers.Epic ? epics.find(({ id }) => String(id) === answers.Epic) : epics[0]);

const typeLine = (/** @type {Record<string, string>} */ answers) => `Saved Type: ${answers.Type}`;

/** @param {Record<string, string>} answers @param {Row} epic */
const epicLine = (answers, { id, title }) => `Saved Epic: ${id}, ${title}${answers.Epic ? '' : ' (the only open one)'}`;

// --- add ---

const isEpicName = (/** @type {string} */ name) => EPIC_NAMES.includes(name);

/** @param {string} dir @param {Asked & { line: string }} asked @param {LookUp} lookUp @returns {Promise<Round>} */
async function add(dir, { line, given: answered, looked }, lookUp) {
  const given = answered ?? {};
  const { found, words } = readFlags(line, FLAGS);
  const { answers: flagged, doubts } = readItemFlags(found);
  /** @type {Record<string, string>} */
  const answers = { ...(words.trim() ? { Item: words } : {}), ...flagged, ...given };
  const { epics, initiatives } = looked;
  // answers about a new epic count even when another session has just added one
  const isNewEpic = !epics.length || Object.keys(given).some(isEpicName);
  const noEpic = isNewEpic && found['--epic']?.length ? { Title: `${found['--epic'].join(' and ')} isn't an open epic of this project, and it has none yet, so this one is new.` } : {};
  const setup = !looked.has_project || Object.keys(given).some(isSetupName) ? await setUp(dir, looked, answered, lookUp) : NO_SETUP;
  const questions = [
    ...(isNewEpic ? stillOpen(epicQuestions(answers, initiatives), answers, noEpic) : []),
    ...stillOpen([ITEM_QUESTION, TYPE_QUESTION, ...(isNewEpic ? [] : epicQuestion({ answers, doubts }, epics))], answers, doubts),
  ];
  const round = { setup, title: isNewEpic ? 'Add an epic and an item' : 'Add an item', questions, isDone: false, saved: [] };
  if (setup.questions.length || questions.length) return round;

  const epic = isNewEpic ? null : epicFrom(answers, epics);
  const added = database('add-item', dir, { item: { title: answers.Item, type: answers.Type.toLowerCase(), epic: epic?.id ?? epicOf(answers) } });
  return {
    ...round,
    isDone: true,
    item: added.item,
    saved: [
      `Saved item ${added.item}: ${answers.Item}`,
      typeLine(answers),
      ...(epic ? [epicLine(answers, epic)] : epicLines(answers, added, initiatives)),
    ],
  };
}

// --- the list ---

/** One item on one line, even when its title has a line break in it. @param {Row} item */
const itemLine = ({ id, type, title, epic }) => `${id}  ${type}  ${title}  ${epic.id} ${epic.title}`.replaceAll(/[\r\n]+/g, ' ');

const EMPTY = 'The backlog is empty. /cad-backlog add and your line adds an item.';

/** @param {string} _ @param {Asked} asked @returns {Promise<Round>} */
const show = async (_, { looked: { items } }) => ({ ...DONE, saved: [], text: items.map(itemLine).join('\n') || EMPTY, items });

// --- move ---

/** @param {string} dir @param {Asked & { id: number, to: Record<string, number> }} asked @returns {Promise<Round>} */
async function move(dir, { id, to, looked }) {
  const { title } = openOne(looked.items, id, 'item');
  const { place } = database('move-item', dir, { id, ...to });
  return { ...DONE, saved: [`Moved item ${id}, "${title}", to place ${place}`], items: database('look', dir).items };
}

// --- drop ---

const DROP_QUESTION = {
  name: 'Drop',
  choices: ['Yes', 'No'],
  reasons: 'You asked to drop it.',
  downside: "It can't be brought back.",
};

/** @param {string} dir @param {Asked & { id: number }} asked @returns {Promise<Round>} */
async function drop(dir, { id, given = {}, looked: { items } }) {
  const { title, has_tasks } = openOne(items, id, 'item');
  if (has_tasks) refuse('has-tasks', `Item ${id}, "${title}", has tasks, so it can't be dropped`, 'drop another one');
  const questions = stillOpen([{ ...DROP_QUESTION, ask: `Drop item ${id}, "${title}"? This deletes it.` }], given);
  if (questions.length) return { ...DONE, title: `Drop item ${id}`, questions, isDone: false, saved: [] };
  if (given.Drop === 'No') return { ...DONE, saved: [`Item ${id}, "${title}", stays in the backlog`], items };
  database('drop-item', dir, { id });
  return { ...DONE, saved: [`Dropped item ${id}, "${title}"`], items: database('look', dir).items };
}

// --- edit ---

/** @type {import('./cad-agile.mjs').Kind} */
const ITEM = {
  kind: 'item',
  list: 'items',
  flags: FLAGS,
  texts: ['title', 'description', 'acceptance_criteria'],
  change(found, row, given, { epics }) {
    const { answers: flagged, doubts } = readItemFlags(found);
    const answers = { ...flagged, ...given };
    const hasType = TYPE_QUESTION.choices.some((type) => found[flagOf(type)]);
    const questions = stillOpen([
      ...(hasType ? [TYPE_QUESTION] : []),
      ...(found['--epic'] ? epicQuestion({ answers, doubts }, epics) : []),
    ], answers, doubts);
    const isOpen = (/** @type {any} */ { name }) => questions.some((question) => question.name === name);
    const type = hasType && !isOpen(TYPE_QUESTION) ? answers.Type.toLowerCase() : row.type;
    const epic = found['--epic'] && !isOpen(EPIC_QUESTION) ? epicFrom(answers, epics) : row.epic;
    const isNewType = type !== row.type;
    const isNewEpic = epic.id !== row.epic.id;
    return {
      questions,
      fields: { ...(isNewType ? { type } : {}), ...(isNewEpic ? { epic: epic.id } : {}) },
      lines: () => [...(isNewType ? [typeLine(answers)] : []), ...(isNewEpic ? [epicLine(answers, epic)] : [])],
    };
  },
};

// --- the line ---

const LINES = `Nothing was changed. These lines work:
/cad-backlog
/cad-backlog add Reset links expire too early, with --story, --bug, --spike or --epic 3 before your line
/cad-backlog 12 to top
/cad-backlog 12 to 5
/cad-backlog 12 before 9
/cad-backlog 12 after 9
/cad-backlog drop 12
/cad-backlog edit 12 --bug --epic 3 and what should change, in your own words`;

const ADD = /^\s*add(?!\S)([^]*)$/;

/** What a typed line asks for. @param {string} typed @returns {{ does: (dir: string, asked: any, lookUp: LookUp) => Promise<Round>, [part: string]: any }} */
function read(typed) {
  // an item keeps its words exactly as typed, so this one is read before the spaces go
  const added = ADD.exec(typed);
  if (added) return { does: add, line: added[1] };
  const change = readEdit(typed);
  if (change) return { does: (dir, asked) => edit(ITEM, dir, asked), ...change };
  const line = typed.trim().replaceAll(/\s+/g, ' ');
  if (line === '') return { does: show };
  const [, id, place, side, other] = /^(\d+) (?:to (top|\d+)|(before|after) (\d+))$/.exec(line) ?? [];
  if (id) return { does: move, id: Number(id), to: side ? { [side]: Number(other) } : { place: place === 'top' ? 1 : Number(place) } };
  const [, dropped] = /^drop (\d+)$/.exec(line) ?? [];
  if (dropped) return { does: drop, id: Number(dropped) };
  return refuse('unreadable', `I can't read "${typed}"`, LINES);
}

/** @param {string} typed @param {Row} [looked] */
function unsaved(typed, looked) {
  const change = readEdit(typed);
  if (change) return notEdited(ITEM, change.line);
  if (!ADD.test(typed)) return 'no change was saved';
  return looked && !looked.epics.length ? 'no epic or item was saved' : 'no item was saved';
}

export const run = programOf({
  names: [...EPIC_NAMES, ...ITEM_NAMES, DROP_QUESTION.name, ...EDIT_NAMES],
  unsaved,
  async round(dir, asked, lookUp) {
    const { does, ...rest } = read(asked.typed);
    return does(dir, { ...asked, ...rest }, lookUp);
  },
});

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) main(run, process.argv[2]);
