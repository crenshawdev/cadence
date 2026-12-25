#!/usr/bin/env node
// @ts-check
// cad-agile.mjs - what /cad-agile looks up and saves in the Cadence 7 database
// Usage: cad-agile.mjs panel   one round of the command, its questions in the panel's shape
//        cad-agile.mjs box     the same, ready for AskUserQuestion
//        cad-agile.mjs print   the same, as finished text
//        cad-agile.mjs line    a line that was just typed: done, or whether it needs questions or Claude
// Each reads one JSON object on stdin: what was typed after the command and every answer so far. An answer saves.
// cad-backlog.mjs shares everything exported here.
'use strict';

import { execFile, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync, realpathSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { ADAPTERS } from './review-provider.mjs';
import { GLOBAL_CONFIG, projectNames, readLayer } from './lib/config-merge.mjs';
import { originDefaults, splitForgeHost } from './lib/forge-decision.mjs';
import { classifyOrigin } from './lib/issue-decision.mjs';
import { isModelId } from './lib/model-id.mjs';
import { emit, emitCaught } from './lib/seam-io.mjs';
import { isPlainObject } from './lib/text-util.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const DATABASE = join(HERE, '..', '..', 'database');
const PROGRAM = join(DATABASE, 'target', 'release', process.platform === 'win32' ? 'cadence-database.exe' : 'cadence-database');

/** @param {string} reason @param {string} detail @param {string} hint @returns {never} */
export function refuse(reason, detail, hint) {
  throw Object.assign(new Error(detail), { refusal: { ok: false, reason, detail, hint } });
}

/** Run git here and keep what it says. LC_ALL=C keeps its messages in English. @param {string} dir @param {string[]} args */
const git = (dir, ...args) => spawnSync('git', args, { cwd: dir, encoding: 'utf8', env: { ...process.env, LC_ALL: 'C' } });

/** @param {string} folder */
function placeOf(folder) {
  const { repo, path } = projectNames(folder);
  return { repository: repo, folder: path };
}

/** @param {string} dir @returns {string[]} the folder and every one above it */
const upFrom = (dir) => (dirname(dir) === dir ? [dir] : [dir, ...upFrom(dirname(dir))]);

/** @param {string} call @param {string} dir @param {Record<string, any>} [request] @returns {any} */
export function database(call, dir, request = {}) {
  const here = realpathSync(dir);
  const top = git(here, 'rev-parse', '--show-toplevel');
  const run = spawnSync(PROGRAM, [call], {
    encoding: 'utf8',
    input: JSON.stringify({
      ...request,
      places: upFrom(here).map(placeOf),
      new_project: placeOf(top.status === 0 ? top.stdout.trim() : here),
    }),
  });
  if (/** @type {any} */ (run.error)?.code === 'ENOENT') {
    refuse('no-database-program', `${PROGRAM} isn't there`, `run cargo build --release in ${DATABASE}, then try again`);
  }
  if (run.status !== 0) {
    refuse('database', run.error?.message ?? run.stderr.trim().replace(/^cadence-database: /, ''), 'fix what the detail names, then try again');
  }
  return JSON.parse(run.stdout);
}

/** @returns {Record<string, any>} */
function answersFromStdin() {
  let answers;
  try { answers = JSON.parse(readFileSync(0, 'utf8')); } catch { /* refused below */ }
  if (!isPlainObject(answers)) refuse('bad-answers', "the answers aren't a JSON object", 'send them as one line of JSON on standard input; nothing was saved');
  return answers;
}

// --- reviewers ---

const REVIEWERS = Object.keys(ADAPTERS);
const TIERS = ['flagship', 'balanced', 'cheap'];
const ALONE = 'Claude alone';
const LOOKUP_MS = 30000;

/** Ask review-provider.mjs one thing about every reviewer at once. @param {string} dir @param {string} call @returns {Promise<Record<string, any>>} */
async function askProviders(dir, call) {
  const keyFile = readLayer(GLOBAL_CONFIG).value?.review?.key_file;
  const ask = (/** @type {string} */ name) => new Promise((done) => {
    const args = [join(HERE, 'review-provider.mjs'), call, '--provider', name, ...(keyFile ? ['--key-file', keyFile] : [])];
    execFile(process.execPath, args, { cwd: dir, timeout: LOOKUP_MS }, (error, stdout) => {
      if (error?.killed) return done({ ok: false, reason: 'transport' });
      try { done(JSON.parse(stdout)); } catch { done({ ok: false, reason: 'internal', detail: 'the lookup gave no answer' }); }
    });
  });
  return Object.fromEntries(await Promise.all(REVIEWERS.map(async (name) => [name, await ask(name)])));
}

/** @param {any} lookup one failed detect-models answer */
function whyMissing({ ok, reason, detail }) {
  if (ok) return 'it offers no model Cadence knows';
  if (reason === 'no-key') return 'no key';
  if (reason === 'transport') return 'no connection';
  if (reason !== 'http') return String(detail);
  const isRefused = [401, 403].includes(detail.status) || (detail.status === 400 && detail.body.includes('API_KEY_INVALID'));
  return isRefused ? 'the key was refused' : `it answered ${detail.status}: ${detail.body}`;
}

/** The first model of each tier, and the first flagship that takes high effort when there is one. @param {any[]} models */
function chooseModels(models) {
  return TIERS.flatMap((tier) => {
    const fits = models.filter((m) => m.tier === tier);
    const model = (tier === 'flagship' && fits.find((m) => m.high_effort)) || fits[0];
    return model ? [`${tier} ${model.id}`] : [];
  });
}

/** @param {Record<string, any>} lookups each reviewer's detect-models answer */
function reviewersFrom(lookups) {
  const choices = [], failures = [];
  for (const [name, lookup] of Object.entries(lookups)) {
    const models = lookup.ok ? chooseModels(lookup.models) : [];
    if (models.length) choices.push(`${name} - ${models.join(', ')}`);
    else failures.push({ reviewer: name, why: whyMissing(lookup) });
  }
  const question = {
    name: 'Reviewers',
    ask: 'Which outside models should review your work beside Claude?',
    choices: [...choices, ALONE],
    several: true,
    none: ALONE,
    recommended: choices,
    reasons: 'You set up a key for each of these, and a model from another company can catch what Claude misses.',
    downside: 'Every review costs money on your account there, and your code goes to that company.',
  };
  return { failures, questions: choices.length ? [question] : [] };
}

/** @param {string} answer */
function readReviewers(answer) {
  const changes = { 'review.reviewers': ['claude-subagent'] };
  for (const pick of picksOf(answer, ALONE)) {
    const [name, models = ''] = pick.split(' - ');
    if (!REVIEWERS.includes(name)) refuseAnswer(`"${pick}" isn't a reviewer Cadence knows`);
    changes['review.reviewers'].push(name);
    for (const model of models.split(', ')) {
      const [tier, id] = model.split(' ');
      if (!TIERS.includes(tier) || !isModelId(id)) refuseAnswer(`"${pick}" doesn't name its models the way the choice did`);
      changes[`review.providers.${name}.tiers.${tier}`] = id;
    }
  }
  return changes;
}

/** @param {string} dir */
async function hasNoKeys(dir) {
  const keys = Object.values(await askProviders(dir, 'key-check'));
  // a settings file that doesn't parse can hide where the keys are
  return !readLayer(GLOBAL_CONFIG).warning && keys.every((key) => key.has_key === false);
}

// --- code host ---

const HOSTS = { GitHub: 'github', GitLab: 'gitlab', Forgejo: 'forgejo', None: 'none' };

/** @param {string} dir */
const addressOf = (dir) => git(dir, 'remote', 'get-url', 'origin').stdout.trim();

/** @param {string} address */
function hostQuestion(address) {
  const { host } = classifyOrigin(address);
  const named = Object.keys(HOSTS).find((name) => host?.includes(HOSTS[name])) ?? 'None';
  const isNone = named === 'None';
  return {
    name: 'Code host',
    ask: "Which service hosts this project's repository?",
    choices: [named, ...Object.keys(HOSTS).filter((name) => name !== named)],
    reasons: !host ? "This repository has no address to go by yet."
      : isNone ? `The repository's address, ${host}, names none of the others.` : `The repository's address, ${host}, names it.`,
    downside: isNone ? "Cadence can't open pull requests or issues without a host." : "Cadence works with it through its command line tool, so you need that installed.",
  };
}

const ADDRESS_QUESTION = {
  name: 'Forgejo address',
  ask: "What address do you use in a browser to reach your Forgejo instance? Type just the host name, with no https:// and no path, and add the port as host:port only if it isn't the default one. This is the address you browse to, not the one git uses over SSH.",
  required: true,
};

/** What gets saved for a host, with what the repository's address says about it. @param {string} provider @param {string} address */
function hostSettings(provider, address) {
  const origin = classifyOrigin(address);
  const { repo } = originDefaults(origin);
  const web = origin.httpPort === '443' ? origin.host : `${origin.host}:${origin.httpPort}`;
  return {
    'git.forge_provider': provider,
    ...(repo ? { 'git.forge_repo': repo } : {}),
    ...(provider === 'forgejo' && /^https:/i.test(address) && splitForgeHost(web) ? { 'git.forge_host': web } : {}),
  };
}

/** @param {string} answer @param {string} address */
function readHost(answer, address) {
  if (!Object.hasOwn(HOSTS, answer)) refuseAnswer(`"${answer}" isn't a host Cadence knows`);
  return hostSettings(HOSTS[answer], address);
}

/** @param {string} answer */
function readAddress(answer) {
  if (!splitForgeHost(answer)) refuseAnswer(`"${answer}" isn't a host name, or host:port`);
  return { 'git.forge_host': answer };
}

// --- risky areas ---

const AREAS = {
  auth: "someone gets in, or sees what they shouldn't",
  migrations: 'a schema change loses or damages data',
  billing: 'someone is charged the wrong amount',
  concurrency: 'two things run at once and spoil each other, or hang',
  destructive: 'a delete or bulk update hits more than it should',
  secrets: 'a password or key leaks',
  api_contract: 'programs that use your API stop working',
  untrusted_input: 'input from outside gets run as code',
  memory: 'code reads or writes past its memory, and crashes or lets someone in',
};

const AREAS_QUESTION = {
  name: 'Risky areas',
  ask: 'Which kinds of change should get an extra review?',
  choices: [...Object.entries(AREAS).map(([area, risk]) => `${area} - ${risk}`), 'None'],
  several: true,
  none: 'None',
  reasons: 'Every change that matches an area you pick gets an extra review, and each one uses tokens.\n\nThe most dangerous software weaknesses: https://cwe.mitre.org/top25/',
};

/** @param {string} answer */
function readAreas(answer) {
  const areas = picksOf(answer, 'None').map((pick) => {
    const [area, ...risk] = pick.split(' - ');
    if (!Object.hasOwn(AREAS, area) || (risk.length && risk.join(' - ') !== AREAS[area])) refuseAnswer(`"${pick}" isn't an area Cadence knows`);
    return area;
  });
  return { 'review.triggers.risk_surface.surfaces': areas };
}

// --- git name and email ---

/** What git is missing to say who commits here, and what it says about it. @param {string} dir */
function identityOf(dir) {
  if (git(dir, 'rev-parse', '--git-dir').status !== 0) return { questions: [] };
  const failed = ['GIT_AUTHOR_IDENT', 'GIT_COMMITTER_IDENT'].map((who) => git(dir, 'var', who)).find((run) => run.status !== 0);
  if (!failed) return { questions: [] };
  const problem = failed.stderr.split('\n').find((line) => line.startsWith('fatal:')) ?? failed.stderr.trim();
  const isMissing = (/** @type {string} */ what) => ['author', 'committer'].some((who) =>
    !process.env[`GIT_${who}_${what}`.toUpperCase()] && ![`${who}.${what}`, `user.${what}`].some((key) => git(dir, 'config', key).stdout.trim()));
  const questions = ['name', 'email'].filter(isMissing).map((what) => ({
    name: `Git ${what}`,
    ask: `What ${what} should your commits in this project carry?`,
    reasons: `Git can't say who commits here: \`${problem}\``,
    required: true,
  }));
  return questions.length ? { questions } : { questions, git_problem: problem };
}

// --- tests ---

const TESTS_QUESTION = {
  name: 'Tests',
  ask: 'Should Cadence write tests?',
  choices: ['Yes', 'No'],
  reasons: 'Yes means one test for each acceptance criterion and one for each bug that reached a user. They tell you when a later change breaks something.',
  downside: 'Writing and running them takes time and tokens.',
};

/** @param {string} answer */
function readTests(answer) {
  if (!TESTS_QUESTION.choices.includes(answer)) refuseAnswer(`"${answer}" isn't Yes or No`);
  return { 'testing.write_tests': answer === 'Yes' };
}

// --- setup ---

/** @param {string} detail @returns {never} */
function refuseAnswer(detail) {
  throw Object.assign(new Error(detail), { isRefused: true });
}

/** The choices picked, as joinParts or the panel joins them, without the one that means none. @param {string} answer @param {string} none */
function picksOf(answer, none) {
  const picks = answer.split(';').map((pick) => pick.trim());
  if (picks.length > 1 && picks.includes(none)) refuseAnswer(`"${none}" can't go with another choice`);
  return picks.filter((pick) => pick !== none);
}

/** @type {Record<string, (answer: string, address: string) => Record<string, any>>} */
const READ = {
  Reviewers: readReviewers, 'Code host': readHost, 'Forgejo address': readAddress, 'Risky areas': readAreas, Tests: readTests,
  'Git name': () => ({}), 'Git email': () => ({}),
};

/** @typedef {(dir: string) => Promise<Record<string, any>>} LookUp */

// --- epic ---

const HAVE_ONE = 'One you already have';
const NEW_ONE = 'A new one';

const TITLE_QUESTION = { name: 'Title', ask: 'What is this epic called?', required: true };
const DATE_QUESTION = {
  name: 'Review date',
  ask: 'When should this epic be reviewed? Write the date like 2026-12-24.',
  required: true,
  whyNot: (/** @type {string} */ answer) => (isRealDate(answer) ? '' : `"${answer}" isn't a real date like 2026-12-24.`),
};
const WHICH_QUESTION = { name: 'Which one', ask: 'Which initiative? Type its number.', required: true };
const EPIC_QUESTIONS = [
  { name: 'Description', ask: 'What should this epic achieve?' },
  {
    name: 'Catch-all',
    ask: 'Is this a catch-all epic, one that never finishes on its own?',
    choices: ['No', 'Yes'],
    reasons: 'Most epics finish.',
    downside: 'Nothing brings this one up for review.',
  },
  {
    name: 'Initiative',
    ask: 'Is this epic part of an initiative?',
    choices: ['None', HAVE_ONE, NEW_ONE],
    reasons: 'Initiatives are for really large work.',
    downside: 'If this grows into one, you have to change the epic later.',
  },
];
const NEW_QUESTIONS = [
  { name: 'New title', ask: 'What is this initiative called?', required: true },
  { name: 'New purpose', ask: 'What is this initiative for?' },
];
export const EPIC_NAMES = [TITLE_QUESTION, ...EPIC_QUESTIONS, DATE_QUESTION, WHICH_QUESTION, ...NEW_QUESTIONS].map((q) => q.name);

/** An initiative, an epic or an item, as the database gives it. @typedef {Record<string, any>} Row */

/** A question for the number of one of these, which are listed under it. @param {any} question @param {Row[]} rows @param {string} kind */
export const whichOf = (question, rows, kind) => ({
  ...question,
  // the bullet keeps Markdown from renumbering them
  reasons: rows.map(({ id, title }) => `- ${id}: ${title}`).join('\n'),
  whyNot: (/** @type {string} */ answer) => (rows.some(({ id }) => String(id) === answer) ? '' : `"${answer}" isn't the number of an open ${kind} of this project.`),
});

/** The open one with this number, or a refusal, because numbers are shared across projects. @param {Row[]} rows @param {number} id @param {string} kind */
export function openOne(rows, id, kind) {
  return rows.find((row) => row.id === id) ?? refuse('not-open', `${id} isn't an open ${kind} of this project`, 'use the number of an open one');
}

/** The questions these answers call for. @param {Record<string, string>} answers @param {Row[]} initiatives @returns {any[]} */
export const epicQuestions = (answers, initiatives) => [
  TITLE_QUESTION,
  ...EPIC_QUESTIONS.map((q) => (initiatives.length || !q.choices ? q : { ...q, choices: q.choices.filter((choice) => choice !== HAVE_ONE) })),
  ...(answers['Catch-all'] === 'Yes' ? [DATE_QUESTION] : []),
  ...(answers.Initiative === HAVE_ONE && initiatives.length ? [whichOf(WHICH_QUESTION, initiatives, 'initiative')] : []),
  ...(answers.Initiative === NEW_ONE ? NEW_QUESTIONS : []),
];

/** @param {string} text */
function isRealDate(text) {
  const date = new Date(`${text}T00:00:00Z`);
  // JavaScript rolls 2026-02-30 over to March, so only a real date comes back unchanged
  return !Number.isNaN(date.getTime()) && date.toISOString().slice(0, 10) === text;
}

/** @param {any} question @param {string} why */
const askAgain = (question, why) => ({ ...question, reasons: [why, question.reasons].filter(Boolean).join('\n\n') });

/** The questions without an answer that can be used. @param {any[]} questions @param {Record<string, string>} answers @param {Record<string, string>} [doubts] why the typed line didn't answer one */
export function stillOpen(questions, answers, doubts = {}) {
  return questions.flatMap((question) => {
    const { name, choices, whyNot } = question;
    const answer = answers[name];
    if (answer === undefined) return [doubts[name] ? askAgain(question, doubts[name]) : question];
    const why = choices && !choices.includes(answer) ? `"${answer}" isn't one of the choices.` : whyNot?.(answer);
    return why ? [askAgain(question, why)] : [];
  });
}

/** None, the number of one, or a new one to make. @param {Record<string, string>} answers */
const initiativeOf = (answers) => ({
  [HAVE_ONE]: Number(answers['Which one']),
  [NEW_ONE]: { title: answers['New title'], description: answers['New purpose'] },
}[answers.Initiative] ?? null);

/** What the database gets for a new epic. @param {Record<string, string>} answers */
export function epicOf(answers) {
  const isCatchAll = answers['Catch-all'] === 'Yes';
  return {
    title: answers.Title,
    description: answers.Description,
    catch_all: isCatchAll,
    review_date: isCatchAll ? answers['Review date'] : null,
    initiative: initiativeOf(answers),
  };
}

const orEmpty = (/** @type {string} */ text) => (text.trim() ? text : 'left empty');

/** @param {Record<string, string>} answers @param {number | null} id @param {Row[]} initiatives */
function initiativeLines(answers, id, initiatives) {
  const name = initiatives.find((initiative) => initiative.id === id)?.title ?? answers['New title'];
  const isNew = answers.Initiative === NEW_ONE;
  return [
    `Saved Initiative: ${id ? `${id}, ${name}${isNew ? ' (new)' : ''}` : 'None'}`,
    ...(isNew ? [`Saved New purpose: ${orEmpty(answers['New purpose'])}`] : []),
  ];
}

/** What was saved with a new epic. @param {Record<string, string>} answers @param {{ epic: number, initiative: number | null }} added @param {Row[]} initiatives */
export const epicLines = (answers, { epic, initiative }, initiatives) => [
  `Saved epic ${epic}: ${answers.Title}`,
  `Saved Description: ${orEmpty(answers.Description)}`,
  `Saved Catch-all: ${answers['Catch-all']}`,
  ...(answers['Catch-all'] === 'Yes' ? [`Saved Review date: ${answers['Review date']}`] : []),
  ...initiativeLines(answers, initiative, initiatives),
];

// --- what comes in ---

const SEVERAL = { Reviewers: { names: REVIEWERS, none: ALONE }, 'Risky areas': { names: Object.keys(AREAS), none: 'None' } };
const RECOMMENDED = ' (recommended)';
const unmarked = (/** @type {string} */ text) => (text.trim().endsWith(RECOMMENDED) ? text.trim().slice(0, -RECOMMENDED.length) : text.trim());

// a header in the question box stops at 12 characters, and it carries the count so a missing part shows
const partName = (/** @type {string} */ name, /** @type {number} */ part, /** @type {number} */ of) => `${name.split(' ')[0].slice(0, 8)} ${part}/${of}`;

/** One answer from the parts of a question, joined as the panel joins picks. None in one part doesn't cancel picks in another. @param {string} name @param {string[]} parts */
function joinParts(name, parts) {
  const { names, none } = SEVERAL[name];
  // the question box joins picks with commas, and some choices hold commas too: one ends a pick only before another choice's name
  const between = new RegExp(`;|,(?=\\s*(?:${[...names, none].join('|')})(?: - |\\s*[(,;]|\\s*$))`);
  const picks = parts.map((part) => part.split(between).map(unmarked).filter(Boolean));
  return picks.filter((some) => some.length > 1 || some[0] !== none).flat().join('; ') || none;
}

const OPTIONAL = ['Description', 'New purpose'];
const AS_TYPED = [...OPTIONAL, 'Title', 'New title', 'Item', 'Change'];

/** The answers given so far, without the blank ones that aren't answers. @param {any} answers @param {string[]} names the command's own questions @returns {Record<string, string>} */
function readAnswers(answers, names) {
  if (!isPlainObject(answers)) refuse('bad-answers', "the answers aren't a JSON object", "give each one under its question's name, then try again");
  const given = {}, parts = {};
  for (const [name, answer] of Object.entries(answers)) {
    const [, part, of] = / (\d)\/(\d)$/.exec(name) ?? [];
    const split = part && Object.keys(SEVERAL).find((whole) => partName(whole, Number(part), Number(of)) === name);
    if (!split && !isSetupName(name) && !names.includes(name)) refuse('bad-answers', `"${name}" isn't one of the questions`, "give each answer under its question's name, then try again");
    if (typeof answer !== 'string') refuse('bad-answers', `the answer to "${name}" isn't text`, 'give it as text, then try again');
    if (!answer.trim() && !OPTIONAL.includes(name)) continue;
    if (split) (parts[split] ??= Array(Number(of)).fill(''))[Number(part) - 1] = answer;
    else if (Object.hasOwn(SEVERAL, name)) given[name] = joinParts(name, [answer]);
    else given[name] = AS_TYPED.includes(name) ? answer : unmarked(answer);
  }
  for (const [name, all] of Object.entries(parts)) if (all.every(Boolean)) given[name] = joinParts(name, all);
  return given;
}

export const NUMBER = /^\s+(\d+)(?!\S)/;

/** The flags a line starts with, and the words after them exactly as typed. A flag's value has to look like one, or it's the first of the words.
 * @param {string} line @param {Record<string, RegExp | null>} flags each flag with what its value looks like, or null when it takes none */
export function readFlags(line, flags) {
  /** @type {Record<string, string[]>} */
  const found = {};
  for (let rest = line; ;) {
    const [start, flag] = /^\s*(\S+)/.exec(rest) ?? [];
    if (!flag || !Object.hasOwn(flags, flag)) return { found, words: rest.trimStart() };
    rest = rest.slice(start.length);
    const [taken = '', value = ''] = flags[flag]?.exec(rest) ?? [];
    (found[flag] ??= []).push(...[value].filter(Boolean));
    rest = rest.slice(taken.length);
  }
}

/** The answers the flags give, and why one gives none. @param {Record<string, string[]>} values the values given for each question */
export function settle(values) {
  /** @type {Record<string, string>} */
  const answers = {};
  /** @type {Record<string, string>} */
  const doubts = {};
  for (const [name, given] of Object.entries(values)) {
    const different = [...new Set(given)];
    if (different.length === 1) answers[name] = different[0];
    if (different.length > 1) doubts[name] = `You gave ${different.join(' and ')}.`;
  }
  return { answers, doubts };
}

// --- one round ---

/** Save the setup answers and what needs no question. A refused answer doesn't stop the rest. @param {string} dir @param {Record<string, any>} settings @param {Record<string, string>} answers */
async function saveAnswers(dir, settings, answers) {
  const address = addressOf(dir);
  /** @type {Record<string, any>} */
  const changes = {};
  /** @type {Record<string, string>} */
  const refused = {};
  const saved = [];
  const keep = (/** @type {string} */ name, /** @type {string} */ shown, /** @type {Record<string, any>} */ next) => {
    Object.assign(changes, next);
    // every answer comes back each round, so only a new one is told
    if (Object.keys(next).some((key) => JSON.stringify(next[key]) !== JSON.stringify(settings[key]))) saved.push(`Saved ${name}: ${shown}`);
  };
  for (const [name, readAnswer] of Object.entries(READ)) {
    if (!answers[name]) continue;
    try {
      keep(name, answers[name], readAnswer(answers[name], address));
    } catch (e) {
      if (!e.isRefused) throw e;
      refused[name] = `${e.message}.`;
    }
  }
  const isOpen = (/** @type {string} */ key) => settings[key] === undefined && changes[key] === undefined;
  if (isOpen('review.reviewers') && await hasNoKeys(dir)) keep('Reviewers', ALONE, { 'review.reviewers': ['claude-subagent'] });
  const { provider } = originDefaults(classifyOrigin(address));
  if (isOpen('git.forge_provider') && provider) {
    keep('Code host', Object.keys(HOSTS).find((name) => HOSTS[name] === provider), hostSettings(provider, address));
  }
  database('save-settings', dir, { settings: changes });

  for (const what of ['name', 'email']) {
    const name = `Git ${what}`;
    if (!answers[name] || git(dir, 'config', '--local', `user.${what}`).stdout.trim() === answers[name]) continue;
    const run = git(dir, 'config', '--local', `user.${what}`, answers[name]);
    if (run.status === 0) saved.push(`Saved ${name}: ${answers[name]}`);
    else refused[name] = `Git couldn't save it: ${run.stderr.trim()}`;
  }
  return { settings: { ...settings, ...changes }, refused, saved };
}

export const isSetupName = (/** @type {string} */ name) => Object.hasOwn(READ, name);

/** The setup questions still open, and what's missing. @param {string} dir @param {Record<string, any>} settings @param {Record<string, string>} answers @param {Record<string, string>} refused @param {LookUp} lookUp */
async function openSetup(dir, settings, answers, refused, lookUp) {
  // from the first answer to the command's own questions on, only a refused one is asked again and the rest waits for the next run
  const isBegun = Object.keys(answers).some((name) => !isSetupName(name));
  const canAsk = (/** @type {string} */ name, /** @type {boolean} */ isOpen) => Object.hasOwn(refused, name) || (isOpen && !isBegun);
  const isUnset = (/** @type {string} */ key) => settings[key] === undefined;
  const address = addressOf(dir);
  const isHostOpen = isUnset('git.forge_provider') && !originDefaults(classifyOrigin(address)).provider;
  const isAddressOpen = settings['git.forge_provider'] === 'forgejo' && isUnset('git.forge_host');
  const reviewers = canAsk('Reviewers', isUnset('review.reviewers')) ? reviewersFrom(await lookUp(dir)) : { questions: [], failures: [] };
  const identity = identityOf(dir);
  const questions = [
    ...reviewers.questions,
    ...(canAsk('Code host', isHostOpen) ? [hostQuestion(address)] : []),
    ...(canAsk('Forgejo address', isAddressOpen) || (isAddressOpen && answers['Code host'] === 'Forgejo') ? [ADDRESS_QUESTION] : []),
    ...(canAsk('Risky areas', isUnset('review.triggers.risk_surface.surfaces')) ? [AREAS_QUESTION] : []),
    ...identity.questions.filter(({ name }) => canAsk(name, true)),
    ...(canAsk('Tests', isUnset('testing.write_tests')) ? [TESTS_QUESTION] : []),
  ];
  return {
    isBegun,
    questions: questions.map((q) => (Object.hasOwn(refused, q.name) ? askAgain(q, refused[q.name]) : q)),
    missing: [
      ...reviewers.failures.map(({ reviewer, why }) => `${reviewer} can't review: ${why}`),
      ...[readLayer(GLOBAL_CONFIG).warning].filter(Boolean),
      ...(identity.git_problem ? [`Git can't say who commits here: ${identity.git_problem}`] : []),
    ].join('\n'),
  };
}

/** Save the setup answers, then work out which setup questions are left. @param {string} dir @param {Row} looked @param {Record<string, string> | undefined} given @param {LookUp} lookUp */
export async function setUp(dir, looked, given, lookUp) {
  const { settings, refused, saved } = given ? await saveAnswers(dir, looked.settings, given) : { settings: looked.settings, refused: {}, saved: [] };
  return { ...await openSetup(dir, settings, given ?? {}, refused, lookUp), saved };
}

/** @type {Awaited<ReturnType<typeof setUp>>} */
export const NO_SETUP = { isBegun: true, questions: [], missing: '', saved: [] };

/** What one round comes to. Its own questions are asked under the title, items is for code alone, and the rest goes out as it is.
 * @typedef {{ setup: typeof NO_SETUP, title: string, questions: any[], saved: string[], isDone: boolean, needsClaude?: boolean, [told: string]: any }} Round */

/** What a command brings to its round: the line, the answers so far if there are any, and what the database holds.
 * An edit can also bring the new text Claude wrote and the hash that came with the question about it.
 * With isBusy, a panel is open already, so a line that isn't finished by itself saves nothing.
 * @typedef {{ typed: string, given?: Record<string, string>, looked: Row, text?: any, hash?: any, isBusy?: boolean }} Asked */

/** @typedef {{ names: string[], unsaved: (typed: string, looked?: Row) => string, round: (dir: string, asked: Asked, lookUp: LookUp) => Promise<Round> }} Command */

/** The parts of a round that asks nothing and has nothing left to do. */
export const DONE = { setup: NO_SETUP, title: '', questions: [], isDone: true };

/** @param {string} dir @param {Asked} asked @param {LookUp} lookUp @returns {Promise<Round>} */
async function addEpic(dir, { typed, given, looked }, lookUp) {
  const setup = await setUp(dir, looked, given, lookUp);
  const all = { ...(typed.trim() ? { Title: typed } : {}), ...given };
  const questions = stillOpen(epicQuestions(all, looked.initiatives), all);
  const isDone = !setup.questions.length && !questions.length;
  const added = isDone ? database('add-epic', dir, { epic: epicOf(all) }) : null;
  return { setup, title: 'Add an epic', questions, isDone, saved: added ? epicLines(all, added, looked.initiatives) : [], ...(added ? { epic: added.epic } : {}) };
}

// --- edit ---

/** What a line's flags change: what they still have to ask, the fields that are ready, and the lines that say so once they're saved.
 * @typedef {{ questions: any[], fields: Record<string, any>, lines: (answer: any) => string[] }} Change */

/** What edit has to know about items or epics: where they are in the database's answer, their flags, and the texts Claude may write.
 * @typedef {{ kind: string, list: string, flags: Record<string, RegExp | null>, texts: string[],
 *   change: (found: Record<string, string[]>, row: Row, given: Record<string, string>, looked: Row) => Change }} Kind */

const INITIATIVE_NAMES = ['Initiative', WHICH_QUESTION.name, ...NEW_QUESTIONS.map((q) => q.name)];

/** @type {Kind} */
const EPIC = {
  kind: 'epic',
  list: 'epics',
  flags: { '--initiative': /^\s+(\d+|none)(?!\S)/, '--catch-all': /^\s+(yes|no)(?!\S)/, '--review': /^\s+(\d[\d-]*|none)(?!\S)/ },
  texts: ['title', 'description'],
  change(found, row, given, { initiatives }) {
    const { answers: said, doubts } = settle({ Initiative: found['--initiative'] ?? [], 'Catch-all': found['--catch-all'] ?? [], 'Review date': found['--review'] ?? [] });
    const { Initiative: initiative, 'Catch-all': catchAll, 'Review date': review } = said;
    if (initiative && initiative !== 'none' && !initiatives.length) doubts.Initiative = `"${initiative}" isn't the number of an open initiative of this project.`;
    const answers = {
      ...(initiative === 'none' ? { Initiative: 'None' } : initiative && initiatives.length ? { Initiative: HAVE_ONE, 'Which one': initiative } : {}),
      ...(catchAll ? { 'Catch-all': catchAll === 'yes' ? 'Yes' : 'No' } : {}),
      ...(review && review !== 'none' ? { 'Review date': review } : {}),
      ...given,
    };
    const isCatchAll = found['--catch-all'] && answers['Catch-all'] ? answers['Catch-all'] === 'Yes' : row.catch_all;
    const date = answers['Review date'] ?? (review === 'none' ? null : found['--review'] ? undefined : row.review_date);
    if (isCatchAll) doubts['Review date'] ??= 'A catch-all epic needs a review date.';

    const asked = [
      ...(found['--catch-all'] ? ['Catch-all'] : []),
      ...(date !== null && (found['--review'] || date !== row.review_date) || (isCatchAll && !date) ? ['Review date'] : []),
      ...(found['--initiative'] ? INITIATIVE_NAMES : []),
    ];
    // a yes brings in the question for the review date, which is there to be asked with any epic
    const possible = epicQuestions({ ...answers, 'Catch-all': 'Yes' }, initiatives).filter(({ name }) => asked.includes(name));
    const questions = stillOpen(possible, answers, doubts);
    const isReady = (/** @type {string[]} */ ...names) => !questions.some(({ name }) => names.includes(name));
    const canSwitch = found['--catch-all'] && isReady('Catch-all', ...(isCatchAll ? ['Review date'] : [])) && isCatchAll !== row.catch_all;
    const hasNewDate = isReady('Review date') && date !== row.review_date;
    const isNewInitiative = found['--initiative'] && isReady(...INITIATIVE_NAMES) && initiativeOf(answers) !== row.initiative;
    return {
      questions,
      fields: {
        ...(canSwitch ? { catch_all: isCatchAll } : {}),
        ...(hasNewDate ? { review_date: date } : {}),
        ...(isNewInitiative ? { initiative: initiativeOf(answers) } : {}),
      },
      lines: ({ initiative: id }) => [
        ...(canSwitch ? [`Saved Catch-all: ${answers['Catch-all']}`] : []),
        ...(hasNewDate ? [`Saved Review date: ${date ?? 'None'}`] : []),
        // the database keeps the one it made when the same edit comes again
        ...(isNewInitiative && id !== row.initiative ? initiativeLines(answers, id, initiatives) : []),
      ],
    };
  },
};

const CHANGE_QUESTION = { name: 'Change', ask: 'What should change? Say it in your own words.', required: true };
const SAVE_QUESTION = { name: 'Save this', ask: 'Save this?', choices: ['Yes', 'No'], reasons: "It's what you asked for, in Claude's words.", downside: 'The old text is gone.' };
export const EDIT_NAMES = [CHANGE_QUESTION.name, SAVE_QUESTION.name];

/** The number and the rest of a line that starts with edit and a number. @param {string} typed */
export function readEdit(typed) {
  const [, id, line] = /^\s*edit\s+(\d+)(?!\S)([^]*)$/.exec(typed) ?? [];
  return id ? { id: Number(id), line } : null;
}

/** An edit's flags, and its words when it's Claude who has to go on: with words to act on, or with nothing after the number. @param {Kind} kind @param {string} line */
function readChange(kind, line) {
  const { found, words } = readFlags(line, kind.flags);
  return { found, words, needsText: Boolean(words) || !Object.keys(found).length };
}

/** @param {Kind} kind @param {string} line */
export const notEdited = (kind, line) => (readChange(kind, line).needsText ? 'no new text was saved' : 'no change was saved');

const textOf = (/** @type {any} */ value) => (Array.isArray(value) ? value.map(({ text }) => text) : value);
const shown = (/** @type {any} */ text) => (Array.isArray(text) ? text.map((line) => `- ${line}`).join('\n') : text) || 'empty';
const labelOf = (/** @type {string} */ field) => field[0].toUpperCase() + field.slice(1).replace('_', ' ');

/** The new text Claude wrote, once it's usable. @param {any} text @param {string[]} fields @returns {Record<string, any>} */
function readText(text, fields) {
  const refuseText = (/** @type {string} */ detail) => refuse('bad-answers', detail, 'correct the new text, then try again');
  if (!isPlainObject(text)) refuseText("the new text isn't a JSON object");
  for (const [field, value] of Object.entries(text)) {
    if (!fields.includes(field)) refuseText(`"${field}" isn't one of ${fields.join(', ')}`);
    const isList = field === 'acceptance_criteria';
    const lines = isList ? value : [value];
    if (!Array.isArray(lines) || !lines.every((line) => typeof line === 'string')) refuseText(`${field} isn't ${isList ? 'a list of texts' : 'text'}`);
    if (field !== 'description' && !lines.every((line) => line.trim() && !/[\r\n]/.test(line))) refuseText(`${field} can't have an empty text or a line break`);
  }
  return text;
}

/** Change one item or epic: its flags at once, and its text once the user said yes to it. @param {Kind} kind @param {string} dir @param {Asked & { id: number, line: string }} asked @returns {Promise<Round>} */
export async function edit(kind, dir, asked) {
  const { id, line, given = {}, looked, text, hash, isBusy } = asked;
  const row = openOne(looked[kind.list], id, kind.kind);
  const name = `${kind.kind} ${id}, "${row.title}"`;
  const { found, words, needsText } = readChange(kind, line);
  const round = { ...DONE, title: `Edit ${kind.kind} ${id}`, needsClaude: needsText };
  const now = Object.fromEntries(kind.texts.map((field) => [field, textOf(row[field])]));

  // the flags were saved before Claude wrote anything, and another session may have changed them since
  if (text === undefined) {
    const { questions, fields, lines } = kind.change(found, row, given, looked);
    const isHeld = isBusy && (questions.length > 0 || needsText);
    const changed = Object.keys(fields).length && !isHeld ? lines(database('edit', dir, { kind: kind.kind, id, fields })) : [];
    const saved = changed.length ? [`Changed ${name}`, ...changed] : [];
    const wish = given.Change ?? words;
    const open = questions.length || !needsText || wish ? questions : [CHANGE_QUESTION];
    if (open.length) return { ...round, questions: open, isDone: false, saved };
    if (needsText) return { ...round, isDone: false, saved, write: { words: wish, now } };
    return { ...round, saved: saved.length ? saved : [`Nothing to change: ${name}, is already like that`] };
  }

  const next = readText(text, kind.texts);
  const fields = kind.texts.filter((field) => next[field] !== undefined && JSON.stringify(next[field]) !== JSON.stringify(now[field]));
  if (!fields.length) return { ...round, saved: [`Nothing to change: ${name}, already has this text`] };
  // an answer only counts for the two versions it was given for
  const seen = createHash('sha256').update(JSON.stringify([kind.kind, id, fields.map((field) => [field, now[field], next[field]])])).digest('hex').slice(0, 12);
  const answer = hash === seen ? given[SAVE_QUESTION.name] : undefined;
  if (answer === undefined) {
    const versions = fields.map((field) => `${labelOf(field)}, old:\n\n${shown(now[field])}\n\n${labelOf(field)}, new:\n\n${shown(next[field])}`).join('\n\n');
    return { ...round, questions: [{ ...SAVE_QUESTION, versions }], isDone: false, saved: [], hash: seen };
  }
  if (/^no$/i.test(answer)) return { ...round, saved: [`The text of ${name}, stays as it was`] };
  if (!/^yes$/i.test(answer)) return { ...round, isDone: false, saved: [], write: { words: answer, now } };

  const isMet = (/** @type {string} */ criterion) => row.acceptance_criteria.some((/** @type {any} */ old) => old.text === criterion && old.met);
  const valueOf = (/** @type {any} */ value) => (Array.isArray(value) ? value.map((criterion) => ({ text: criterion, met: isMet(criterion) })) : value);
  const { is_stale } = database('edit', dir, {
    kind: kind.kind,
    id,
    fields: Object.fromEntries(fields.map((field) => [field, valueOf(next[field])])),
    was: Object.fromEntries(fields.map((field) => [field, row[field]])),
  });
  if (is_stale) return edit(kind, dir, { ...asked, looked: database('look', dir) });
  return { ...round, saved: [`Changed ${name}`, ...fields.map((field) => `Saved ${labelOf(field)}`)] };
}

// --- what goes out ---

/** Setup comes first, and once the command's own questions are under way they're asked together. @param {Round} round */
const asksOf = ({ setup, questions }) => (setup.questions.length && !setup.isBegun ? setup.questions : [...setup.questions, ...questions]);

/** @param {Round} round */
const titleOf = (round) => (asksOf(round) === round.setup.questions ? 'Set up this project' : round.title);

/** @param {Round} round */
function toldOf({ setup, title, questions, saved, isDone, needsClaude, unsaved, items, ...rest }) {
  return { missing: setup.missing, saved: [...setup.saved, ...saved].join('\n'), ...(isDone ? { done: true } : {}), ...rest };
}

/** @param {any} question */
function choicesOf({ choices = [], several, recommended = several ? [] : choices.slice(0, 1) }) {
  return choices.map((/** @type {string} */ choice) => (recommended.includes(choice) ? choice + RECOMMENDED : choice));
}

/** @param {any} question */
const why = ({ reasons, downside }) => [reasons, downside && `Downside: ${downside}`].filter(Boolean).join('\n\n');

/** The panel and the question box show only the reasons above the choices, so the old and new text goes in with them. @param {any} question */
const withVersions = ({ versions, ...question }) => (versions ? { ...question, reasons: `${versions}\n\n${question.reasons}` } : question);

/** One question in full. @param {any} question */
function printed(question) {
  const isOptional = !question.choices && !question.required;
  const ask = `${question.name}: ${question.ask}${question.several ? ' You can pick more than one.' : ''}${isOptional ? ' You can leave this one empty.' : ''}`;
  return [ask, question.versions, choicesOf(question).map((choice) => `- ${choice}`).join('\n'), why(question)].filter(Boolean).join('\n\n');
}

const MOST = 4; // options in one question, and questions in one AskUserQuestion call

/** One question for the question box, in parts when its list is too long. @param {any} question */
function boxed(question) {
  const { name, ask, choices, several = false, none } = question;
  const labels = choicesOf(question);
  const lists = [];
  if (labels.length <= MOST) lists.push(labels);
  else for (let at = 0; at < labels.length - 1; at += MOST - 1) lists.push([...labels.filter((_, i) => choices[i] !== none).slice(at, at + MOST - 1), none]);
  return lists.map((list, i) => ({
    question: [lists.length > 1 ? `${ask} (${i + 1} of ${lists.length})` : ask, why(question)].filter(Boolean).join('\n\n'),
    header: lists.length > 1 ? partName(name, i + 1, lists.length) : name,
    multiSelect: several,
    options: list.map((label) => ({ label, description: '' })),
  }));
}

/** What each call gives back. @type {Record<string, (round: Round) => Record<string, any>>} */
const SHAPES = {
  panel: (round) => {
    const questions = asksOf(round).map(withVersions);
    return { ask: questions.length ? { title: titleOf(round), questions } : null, unsaved: round.unsaved, ...toldOf(round) };
  },
  box: (round) => {
    const calls = [];
    for (const parts of asksOf(round).filter((q) => q.choices).map(withVersions).map(boxed)) {
      if (!calls.length || calls.at(-1).questions.length + parts.length > MOST) calls.push({ questions: [] });
      calls.at(-1).questions.push(...parts);
    }
    return { ...toldOf(round), calls, text: [round.text, ...asksOf(round).filter((q) => !q.choices).map(printed)].filter(Boolean).join('\n\n') };
  },
  print: (round) => {
    const { missing, ...told } = toldOf(round);
    return { ...told, text: [missing, round.text, ...[...round.setup.questions, ...round.questions].map(printed)].filter(Boolean).join('\n\n') };
  },
  line: (round) => ({
    ...(round.isDone ? {} : { needs: round.needsClaude ? 'claude' : 'questions', title: titleOf(round), unsaved: round.unsaved }),
    items: round.items,
    ...toldOf(round),
  }),
};

/** One round of a command. It remembers nothing, so what was typed and every answer so far come in each time.
 * @param {Command} command @returns {(call: string, dir: string, request: Record<string, any>, lookUp?: LookUp) => Promise<Record<string, any>>} */
export const programOf = (command) => async (call, dir, { typed = '', answers, text, hash, isBusy }, lookUp = (from) => askProviders(from, 'detect-models')) => {
  if (typeof typed !== 'string') refuse('bad-answers', "what was typed isn't text", 'give it as text, then try again; nothing was saved');
  let unsaved = command.unsaved(typed);
  try {
    const given = answers === undefined ? undefined : readAnswers(answers, command.names);
    const looked = database('look', dir);
    unsaved = command.unsaved(typed, looked);
    // a typed line gets its answer at once, so no reviewer is looked up for it
    const round = await command.round(dir, { typed, given, looked, text, hash, isBusy }, call === 'line' ? async () => ({}) : lookUp);
    return SHAPES[call]({ ...round, unsaved });
  } catch (e) {
    // a line nobody can read has nothing to save
    if (e.refusal && e.refusal.reason !== 'unreadable') e.refusal.hint += `; ${unsaved}`;
    throw e;
  }
};

export const run = programOf({
  names: [...EPIC_NAMES, ...EDIT_NAMES],
  unsaved(typed) {
    const change = readEdit(typed);
    return change ? notEdited(EPIC, change.line) : 'no epic was saved';
  },
  round(dir, asked, lookUp) {
    const change = readEdit(asked.typed);
    return change ? edit(EPIC, dir, { ...asked, ...change }) : addEpic(dir, asked, lookUp);
  },
});

/** Answer one call on stdout. @param {typeof run} program @param {string} call */
export async function main(program, call) {
  try {
    if (!Object.hasOwn(SHAPES, call)) return emit({ ok: false, reason: 'usage', detail: `the calls are ${Object.keys(SHAPES).join(', ')}` });
    emit({ ok: true, ...await program(call, process.cwd(), answersFromStdin()) });
  } catch (e) {
    if (e.refusal) emit(e.refusal);
    else emitCaught(e);
  }
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) main(run, process.argv[2]);
