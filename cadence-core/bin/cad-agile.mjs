#!/usr/bin/env node
// @ts-check
// cad-agile.mjs - what /cad-agile looks up and saves in the Cadence 7 database
// Usage: cad-agile.mjs look         the open setup questions and initiatives; writes nothing
//        cad-agile.mjs save-setup   saves the answers, each under its question's name, and what needed no question
//        cad-agile.mjs add-epic     saves an epic
// The last two read one line of JSON on stdin.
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
    refuse('no-database-program', `${PROGRAM} isn't there`, `run cargo build --release in ${DATABASE}, then try again; nothing was saved`);
  }
  if (run.status !== 0) {
    refuse('database', run.error?.message ?? run.stderr.trim().replace(/^cadence-database: /, ''), 'fix what the detail names, then try again; nothing was saved');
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
  const areas = picksOf(answer, 'None').map((pick) => pick.split(' - ')[0]);
  for (const area of areas) if (!Object.hasOwn(AREAS, area)) refuseAnswer(`"${area}" isn't an area Cadence knows`);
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
const refuseAnswer = (detail) => refuse('bad-answer', detail, 'give one of the choices as it was shown, then save again; nothing was saved');

/** The choices picked, as the panel joins them, without the one that means none. @param {string} answer @param {string} none */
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

/** @param {any[]} questions */
const panel = (questions) => (questions.length ? { title: 'Set up this project', questions } : null);

/** @param {string} dir @param {(dir: string) => Promise<Record<string, any>>} [lookUp] */
export async function look(dir, lookUp = (from) => askProviders(from, 'detect-models')) {
  const { settings, initiatives } = database('look', dir);
  const isOpen = (/** @type {string} */ key) => settings[key] === undefined;
  const reviewers = isOpen('review.reviewers') ? reviewersFrom(await lookUp(dir)) : { questions: [], failures: [] };
  const address = addressOf(dir);
  const isHostOpen = isOpen('git.forge_provider') && !originDefaults(classifyOrigin(address)).provider;
  const { questions: identity, ...problem } = identityOf(dir);
  return {
    ask: panel([
      ...reviewers.questions,
      ...(isHostOpen ? [hostQuestion(address)] : []),
      ...(settings['git.forge_provider'] === 'forgejo' && isOpen('git.forge_host') ? [ADDRESS_QUESTION] : []),
      ...(isOpen('review.triggers.risk_surface.surfaces') ? [AREAS_QUESTION] : []),
      ...identity,
      ...(isOpen('testing.write_tests') ? [TESTS_QUESTION] : []),
    ]),
    failures: reviewers.failures,
    warnings: [readLayer(GLOBAL_CONFIG).warning].filter(Boolean),
    ...problem,
    initiatives,
  };
}

/** @param {string} dir @param {Record<string, any>} answers */
async function saveSetup(dir, answers) {
  const { settings } = database('look', dir);
  const address = addressOf(dir);
  const changes = {};
  for (const [name, answer] of Object.entries(answers)) {
    if (!Object.hasOwn(READ, name)) refuseAnswer(`"${name}" isn't one of the setup questions`);
    if (typeof answer !== 'string' || !answer.trim()) refuseAnswer(`"${name}" has no answer`);
    Object.assign(changes, READ[name](answer.trim(), address));
  }
  const isOpen = (/** @type {string} */ key) => settings[key] === undefined && changes[key] === undefined;
  if (isOpen('review.reviewers')) {
    const keys = Object.values(await askProviders(dir, 'key-check'));
    // a settings file that doesn't parse can hide where the keys are
    if (!readLayer(GLOBAL_CONFIG).warning && keys.every((key) => key.has_key === false)) changes['review.reviewers'] = ['claude-subagent'];
  }
  const { provider } = originDefaults(classifyOrigin(address));
  if (isOpen('git.forge_provider') && provider) Object.assign(changes, hostSettings(provider, address));
  database('save-settings', dir, { settings: changes });

  for (const what of ['name', 'email']) {
    const answer = answers[`Git ${what}`]?.trim();
    if (answer === undefined) continue;
    const saved = git(dir, 'config', '--local', `user.${what}`, answer);
    if (saved.status !== 0) refuse('git-config', `git couldn't save the ${what}: ${saved.stderr.trim()}`, 'fix what git names, then run /cad-agile again; the other answers were saved');
    changes[`user.${what}`] = answer;
  }
  const isAddressMissing = changes['git.forge_provider'] === 'forgejo' && isOpen('git.forge_host');
  return { saved: changes, ask: panel(isAddressMissing ? [ADDRESS_QUESTION] : []) };
}

const CALLS = {
  look: (/** @type {string} */ dir) => look(dir),
  'save-setup': (/** @type {string} */ dir) => saveSetup(dir, answersFromStdin()),
  'add-epic': (/** @type {string} */ dir) => database('add-epic', dir, { epic: answersFromStdin() }),
};

/** @param {string} call */
async function main(call) {
  try {
    if (!Object.hasOwn(CALLS, call)) return emit({ ok: false, reason: 'usage', detail: `the calls are ${Object.keys(CALLS).join(', ')}` });
    emit({ ok: true, ...await CALLS[call](process.cwd()) });
  } catch (e) {
    if (e.refusal) emit(e.refusal);
    else emitCaught(e);
  }
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) main(process.argv[2]);
