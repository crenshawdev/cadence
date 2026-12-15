// @ts-check
// agile-brief.mjs - what the planner, the executor and the verifier each read for a story (D-19), composed from the records alone
// it returns the text and its size and writes nothing; the call that asked puts it in a folder outside the agile one
// the executor's brief is plan-brief.mjs's own composing
// it reads under the agile lock as `story show` does, so a half-finished write is finished first
'use strict';

import { basename, join, relative, resolve, sep } from 'node:path';
import { backlogFile, epicFile, sprintFile, storyRecord } from './agile-paths.mjs';
import { readRules } from './agile-retro.mjs';
import { readBacklogOrSeed, readEpic, readSprint, readStory, underAgileLock } from './agile-records.mjs';
import { composeBrief, planTruths } from './plan-brief.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint?: string}} Refused */

/** The roles a story's input is composed for, each with the name of the file it is written to. */
export const STORY_ROLES = Object.freeze({
  story: (/** @type {string} */ id) => `${id}-story-input.md`,
  executor: (/** @type {string} */ id) => `${id}-brief.md`,
  verifier: (/** @type {string} */ id) => `${id}-verifier-input.md`,
});

/** @param {string} detail @param {string} reason @param {string} [hint] @returns {Refused} */
const no = (detail, reason, hint) => ({ ok: false, reason, detail, ...(hint ? { hint } : {}) });

/** `s` with its trailing run of `ch` taken off, walked by hand since `ch+$` backtracks on a long run that isn't at the end. @param {string} s @param {string} ch */
function trimTrailing(s, ch) {
  let end = s.length;
  while (end > 0 && s[end - 1] === ch) end -= 1;
  return s.slice(0, end);
}

/** The finished text, one trailing newline, and its byte count. @param {string[]} out */
function finish(out) {
  const joined = out.join('\n');
  const body = trimTrailing(joined, '\n');
  const text = body.length === joined.length ? joined : `${body}\n`;
  return { ok: /** @type {const} */ (true), text, bytes: Buffer.byteLength(text) };
}

/** A numbered list of the story's acceptance lines, in the record's order. @param {string[]} lines */
const numbered = (lines) => (lines.length ? lines.map((l, i) => `${i + 1}. ${l}`) : ['No acceptance line is recorded.']);

/** A spine decision as the decision sections of a brief lay one out. @param {{id: string, title: string, text: string}} d */
/** The standing rules' section for the role that reads them: the rules in the file's order, or no lines when none stands. @param {Record<string, any>[]} rules @param {string} binds what they bind */
const standingRules = (rules, binds) => (rules.length ? ['## Standing rules', '', `These standing rules bind ${binds}: follow each one.`, '', ...rules.map((r) => `- ${r.text}`)] : []);

const decisionLine = (d) => `- ${d.id} (${d.title}): ${d.text}`;

/**
 * One role's input for one story. `mainRoot` makes every path the input names absolute under it; with none they are as the planning folder's name spells them.
 * @param {string} agile the agile folder @param {string} id a story's ID @param {string | number} sprint the sprint that lists it @param {string} role a key of STORY_ROLES
 * @param {string | null} mainRoot
 * @returns {{ok: true, text: string, bytes: number} | Refused}
 */
export function composeStoryInput(agile, id, sprint, role, mainRoot) {
  if (!(role in STORY_ROLES)) return no(`${JSON.stringify(role)} is not a role: ${Object.keys(STORY_ROLES).join(', ')}`, 'bad-role', 'name one of those roles, then re-run; nothing was written');
  return underAgileLock(agile, () => {
    const had = readStory(agile, id);
    if (had.ok === false) return had;
    const story = had.record;
    const sprintRec = readSprint(agile, sprint);
    if (sprintRec.ok === false) return sprintRec;
    if (!sprintRec.record.stories.includes(id)) return no(`sprint ${sprintRec.record.number} doesn't list ${id}`, 'not-in-sprint', 'name the sprint that lists the story, then re-run; nothing was written');

    const planning = resolve(agile, '..');
    const rel = (/** @type {string} */ abs) => join(basename(planning), relative(planning, abs)).split(sep).join('/');
    const at = (/** @type {string} */ abs) => (mainRoot === null ? rel(abs) : `${trimTrailing(mainRoot, '/')}/${rel(abs)}`);
    const storyAt = at(storyRecord(agile, id));

    /** @type {import('./agile-backlog.mjs').Item | null} */
    let item = null;
    if (story.item !== '') {
      const listed = readBacklogOrSeed(agile);
      if (listed.ok === false) return listed;
      item = listed.backlog.items.find((it) => it.id === story.item) ?? null;
      if (item === null) return no(`${id} was cut from ${story.item}, which the backlog holds no record of`, 'unknown-item', 'put the backlog back from git or your backup, then re-run; nothing was written');
    }
    /** @type {Record<string, any> | null} */
    let epic = null;
    if (story.epic !== '') {
      const got = readEpic(agile, story.epic);
      if (got.ok === false) return got;
      epic = got.record;
    }

    // the planner and the executor read the rules; a file that doesn't read valid refuses both, so no brief is made as if no rule stood (D-13)
    /** @type {Record<string, any>[]} */
    let rules = [];
    if (role !== 'verifier') {
      const stood = readRules(agile);
      if (stood.ok === false) return stood;
      rules = stood.rules;
    }

    if (role === 'executor') {
      if (story.plan.trim() === '') return no(`${id} has no plan to brief`, 'no-plan', `write ${id}'s plan with story edit, then re-run; nothing was written`);
      const decisions = new Map((item?.spine_decisions ?? []).map((d) => [d.id, decisionLine(d)]));
      const brief = composeBrief({
        planFile: `${id}'s plan`, planRel: rel(storyRecord(agile, id)), planText: story.plan, mainRoot,
        story: { lease: story.files, standing: standingRules(rules, 'the build'), decisions, source: item === null ? `a spine decision of its item, and ${id} has none` : `the spine decisions of ${item.id}` },
      });
      return brief.ok === false ? no(brief.detail, 'bad-plan', brief.hint) : brief;
    }

    const standsIn = [storyAt];
    const out = [];
    if (role === 'verifier') {
      out.push(`# ${id}: the verifier input`, '');
      out.push(`This input stands in for \`${storyAt}\`. It is still there to open when the input doesn't settle something.`, '');
      out.push('## Acceptance lines', '', 'Rule on each line by its number.', '', ...numbered(story.acceptance), '');
      out.push('## What the story delivers', '', story.delivers, '');
      out.push('## Files', '', ...story.files.map((f) => `- ${f}`), '');
      const truths = planTruths(story.plan);
      if (truths !== null) out.push(truths, '');
      out.push('## Commit ranges', '');
      if (story.range.length) {
        out.push(...story.range.map((/** @type {{first: string, last: string, repo?: string}} */ r, /** @type {number} */ i) => `${i + 1}. ${r.repo ? `repository ${r.repo}, ` : ''}first ${r.first}, last ${r.last === '' ? '(open)' : r.last}`));
      } else out.push('No range is recorded.');
      return finish(out);
    }

    standsIn.push(at(sprintFile(agile, sprintRec.record.number)));
    if (item !== null) standsIn.push(at(backlogFile(agile)));
    if (epic !== null) standsIn.push(at(epicFile(agile, epic.id)));
    const names = standsIn.map((p) => `\`${p}\``);
    out.push(`# ${id}: the story input`, '');
    out.push(`This input stands in for ${names.length > 1 ? `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}` : names[0]}. Any of these the project has are still there to open when the input doesn't settle something.`, '');
    out.push('## What the story delivers', '', story.delivers, '');
    out.push('## Acceptance lines', '', ...numbered(story.acceptance), '');
    out.push('## Lease', '', "The story's `files` are its lease:", '', ...story.files.map((f) => `- ${f}`), '');
    out.push('## Builds on', '');
    if (story.builds_on.length) {
      for (const b of story.builds_on) {
        const got = readStory(agile, b);
        out.push(got.ok ? `- ${b}: ${got.record.delivers}` : `- ${b}`);
      }
    } else out.push('No story.');
    out.push('');
    if (item !== null) {
      out.push('## The item this story is part of', '',
        "The item's stories meet its done-when lines together, so plan and check this story against its own acceptance lines and the decisions that apply to it.", '',
        `${item.id}: ${item.name}`, '', `Outcome: ${item.outcome}`, '', `Requirements: ${item.requirements.length ? item.requirements.join(', ') : 'none'}`, '');
      out.push('### Spine decisions', '', ...(item.spine_decisions.length ? item.spine_decisions.map(decisionLine) : ['None.']), '');
      const lines = sprintRec.record.done_when.find((/** @type {{item: string}} */ e) => e.item === item?.id)?.lines;
      if (lines) out.push(`### Done when, as sprint ${sprintRec.record.number} holds it`, '', ...lines.map((/** @type {string} */ l) => `- ${l}`), '');
    }
    if (epic !== null) out.push(`## Epic ${epic.id}: ${epic.name}`, '', `Outcome: ${epic.outcome}`, '');
    const standing = standingRules(rules, 'the plan');
    if (standing.length) out.push(...standing, '');
    return finish(out);
  });
}
