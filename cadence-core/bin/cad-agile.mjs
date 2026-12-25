#!/usr/bin/env node
// @ts-check
// cad-agile.mjs - what /cad-agile looks up and saves in the Cadence 7 database
// Usage: cad-agile.mjs panel   one round of the command, its questions in the panel's shape
//        cad-agile.mjs box     the same, ready for AskUserQuestion
//        cad-agile.mjs print   the same, as finished text
// Each reads one JSON object on stdin: the title typed after the command and every answer so far. An answer saves.
'use strict';

import { execFile, spawnSync } from 'node:child_process';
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
function refuse(reason, detail, hint) {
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
function database(call, dir, request = {}) {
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
    refuse('no-database-program', `${PROGRAM} isn't there`, `run cargo build --release in ${DATABASE}, then try again; no epic was saved`);
  }
  if (run.status !== 0) {
    refuse('database', run.error?.message ?? run.stderr.trim().replace(/^cadence-database: /, ''), 'fix what the detail names, then try again; no epic was saved');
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
const DATE_QUESTION = { name: 'Review date', ask: 'When should this epic be reviewed? Write the date like 2026-12-24.', required: true };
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
const EPIC_NAMES = [TITLE_QUESTION, ...EPIC_QUESTIONS, DATE_QUESTION, WHICH_QUESTION, ...NEW_QUESTIONS].map((q) => q.name);

/** @typedef {{ id: number, title: string }} Initiative */

/** The questions these answers call for. @param {Record<string, string>} answers @param {Initiative[]} initiatives @returns {any[]} */
function epicQuestions(answers, initiatives) {
  // the bullet keeps Markdown from renumbering them
  const list = initiatives.map(({ id, title }) => `- ${id}: ${title}`).join('\n');
  return [
    TITLE_QUESTION,
    ...EPIC_QUESTIONS.map((q) => (initiatives.length || !q.choices ? q : { ...q, choices: q.choices.filter((choice) => choice !== HAVE_ONE) })),
    ...(answers['Catch-all'] === 'Yes' ? [DATE_QUESTION] : []),
    ...(answers.Initiative === HAVE_ONE && initiatives.length ? [{ ...WHICH_QUESTION, reasons: list }] : []),
    ...(answers.Initiative === NEW_ONE ? NEW_QUESTIONS : []),
  ];
}

/** @param {string} text */
function isRealDate(text) {
  const date = new Date(`${text}T00:00:00Z`);
  // JavaScript rolls 2026-02-30 over to March, so only a real date comes back unchanged
  return !Number.isNaN(date.getTime()) && date.toISOString().slice(0, 10) === text;
}

/** Why an answer can't be used, or nothing when it can. @param {any} question @param {string} answer @param {Initiative[]} initiatives */
function whyRefused({ name, choices }, answer, initiatives) {
  if (choices && !choices.includes(answer)) return `"${answer}" isn't one of the choices.`;
  if (name === DATE_QUESTION.name && !isRealDate(answer)) return `"${answer}" isn't a real date like 2026-12-24.`;
  if (name === WHICH_QUESTION.name && !initiatives.some(({ id }) => String(id) === answer)) return `"${answer}" isn't the number of an open initiative.`;
}

/** @param {any} question @param {string} why */
const askAgain = (question, why) => ({ ...question, reasons: [why, question.reasons].filter(Boolean).join('\n\n') });

/** The epic questions still open. @param {Record<string, string>} answers @param {Initiative[]} initiatives */
function openEpic(answers, initiatives) {
  return epicQuestions(answers, initiatives).flatMap((question) => {
    const answer = answers[question.name];
    if (answer === undefined) return [question];
    const why = whyRefused(question, answer, initiatives);
    return why ? [askAgain(question, why)] : [];
  });
}

/** @param {string} dir @param {Record<string, string>} answers @param {Initiative[]} initiatives */
function saveEpic(dir, answers, initiatives) {
  const chosen = { [HAVE_ONE]: Number(answers['Which one']), [NEW_ONE]: { title: answers['New title'], description: answers['New purpose'] } };
  const isCatchAll = answers['Catch-all'] === 'Yes';
  const { epic, initiative } = database('add-epic', dir, {
    epic: {
      title: answers.Title,
      description: answers.Description,
      catch_all: isCatchAll,
      review_date: isCatchAll ? answers['Review date'] : null,
      initiative: chosen[answers.Initiative] ?? null,
    },
  });
  const name = initiatives.find(({ id }) => id === initiative)?.title ?? answers['New title'];
  const isNew = answers.Initiative === NEW_ONE;
  return {
    epic,
    lines: [
      `Saved epic ${epic}: ${answers.Title}`,
      `Saved Description: ${answers.Description.trim() ? answers.Description : 'left empty'}`,
      `Saved Catch-all: ${answers['Catch-all']}`,
      ...(isCatchAll ? [`Saved Review date: ${answers['Review date']}`] : []),
      `Saved Initiative: ${initiative ? `${initiative}, ${name}${isNew ? ' (new)' : ''}` : 'None'}`,
      ...(isNew ? [`Saved New purpose: ${answers['New purpose'].trim() ? answers['New purpose'] : 'left empty'}`] : []),
    ],
  };
}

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
const AS_TYPED = [...OPTIONAL, 'Title', 'New title'];

/** The answers given so far, without the blank ones that aren't answers. @param {any} answers @returns {Record<string, string>} */
function readAnswers(answers) {
  if (!isPlainObject(answers)) refuse('bad-answers', "the answers aren't a JSON object", "give each one under its question's name, then try again; no epic was saved");
  const given = {}, parts = {};
  for (const [name, answer] of Object.entries(answers)) {
    const [, part, of] = / (\d)\/(\d)$/.exec(name) ?? [];
    const split = part && Object.keys(SEVERAL).find((whole) => partName(whole, Number(part), Number(of)) === name);
    if (!split && !Object.hasOwn(READ, name) && !EPIC_NAMES.includes(name)) refuse('bad-answers', `"${name}" isn't one of the questions`, "give each answer under its question's name, then try again; no epic was saved");
    if (typeof answer !== 'string') refuse('bad-answers', `the answer to "${name}" isn't text`, 'give it as text, then try again; no epic was saved');
    if (!answer.trim() && !OPTIONAL.includes(name)) continue;
    if (split) (parts[split] ??= Array(Number(of)).fill(''))[Number(part) - 1] = answer;
    else if (Object.hasOwn(SEVERAL, name)) given[name] = joinParts(name, [answer]);
    else given[name] = AS_TYPED.includes(name) ? answer : unmarked(answer);
  }
  for (const [name, all] of Object.entries(parts)) if (all.every(Boolean)) given[name] = joinParts(name, all);
  return given;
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

/** The setup questions still open, and what's missing. @param {string} dir @param {Record<string, any>} settings @param {Record<string, string>} answers @param {Record<string, string>} refused @param {LookUp} lookUp */
async function openSetup(dir, settings, answers, refused, lookUp) {
  // from the first epic answer on, only a refused one is asked again and the rest waits for the next run
  const isBegun = EPIC_NAMES.some((name) => answers[name] !== undefined);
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

/** Save what came in, then work out what to ask next. It remembers nothing, so every answer so far comes in each time.
 * @param {string} dir @param {Record<string, any>} request @param {LookUp} lookUp */
async function nextRound(dir, { title = '', answers }, lookUp) {
  if (typeof title !== 'string') refuse('bad-answers', "the title isn't text", 'give it as text, then try again; no epic was saved');
  const given = readAnswers(answers ?? {});
  const looked = database('look', dir);
  const { settings, refused, saved } = answers === undefined ? { ...looked, refused: {}, saved: [] } : await saveAnswers(dir, looked.settings, given);
  const setup = await openSetup(dir, settings, given, refused, lookUp);
  const all = title.trim() ? { Title: title, ...given } : given;
  const epic = openEpic(all, looked.initiatives);
  const done = setup.questions.length || epic.length ? null : saveEpic(dir, all, looked.initiatives);
  return {
    setup, epic,
    told: { missing: setup.missing, saved: [...saved, ...(done?.lines ?? [])].join('\n'), ...(done ? { epic: done.epic } : {}) },
  };
}

// --- what goes out ---

/** @typedef {Awaited<ReturnType<typeof nextRound>>} Round */

/** Setup comes first, and once the epic is under way they're asked together. @param {Round} round */
const asksOf = ({ setup, epic }) => (setup.questions.length && !setup.isBegun ? setup.questions : [...setup.questions, ...epic]);

/** @param {any} question */
function choicesOf({ choices = [], several, recommended = several ? [] : choices.slice(0, 1) }) {
  return choices.map((/** @type {string} */ choice) => (recommended.includes(choice) ? choice + RECOMMENDED : choice));
}

/** @param {any} question */
const why = ({ reasons, downside }) => [reasons, downside && `Downside: ${downside}`].filter(Boolean).join('\n\n');

/** One question in full. @param {any} question */
function printed(question) {
  const isOptional = !question.choices && !question.required;
  const ask = `${question.name}: ${question.ask}${question.several ? ' You can pick more than one.' : ''}${isOptional ? ' You can leave this one empty.' : ''}`;
  return [ask, choicesOf(question).map((choice) => `- ${choice}`).join('\n'), why(question)].filter(Boolean).join('\n\n');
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
    const questions = asksOf(round);
    const title = questions === round.setup.questions ? 'Set up this project' : 'Add an epic';
    return { ask: questions.length ? { title, questions } : null, ...round.told };
  },
  box: (round) => {
    const calls = [];
    for (const parts of asksOf(round).filter((q) => q.choices).map(boxed)) {
      if (!calls.length || calls.at(-1).questions.length + parts.length > MOST) calls.push({ questions: [] });
      calls.at(-1).questions.push(...parts);
    }
    return { calls, text: asksOf(round).filter((q) => !q.choices).map(printed).join('\n\n'), ...round.told };
  },
  print: ({ setup, epic, told: { missing, ...told } }) => ({ text: [missing, ...[...setup.questions, ...epic].map(printed)].filter(Boolean).join('\n\n'), ...told }),
};

/** @param {string} call @param {string} dir @param {Record<string, any>} request @param {LookUp} [lookUp] */
export async function run(call, dir, request, lookUp = (from) => askProviders(from, 'detect-models')) {
  return SHAPES[call](await nextRound(dir, request, lookUp));
}

/** @param {string} call */
async function main(call) {
  try {
    if (!Object.hasOwn(SHAPES, call)) return emit({ ok: false, reason: 'usage', detail: `the calls are ${Object.keys(SHAPES).join(', ')}` });
    emit({ ok: true, ...await run(call, process.cwd(), answersFromStdin()) });
  } catch (e) {
    if (e.refusal) emit(e.refusal);
    else emitCaught(e);
  }
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) main(process.argv[2]);
