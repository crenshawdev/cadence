#!/usr/bin/env node
// @ts-check
// agile.mjs - the agile path's own script: it says what a start still has to ask, starts a release from a Seldon design,
// says what the open release does next, and stages the old path's files a switch moved
// not a planning.mjs subcommand: those belong to the old path, and all but a few refuse a project this path owns
//
// Usage: agile.mjs next [--dir <.planning>]
//        agile.mjs design-folder [--title <title>] [--dir <.planning>]
//        agile.mjs check --design <folder> [--dir <.planning>]
//        agile.mjs start --design <folder> [--commit-here <branch>] [--dir <.planning>]
//        agile.mjs stage-switch [--dir <.planning>]
//
// one JSON object on stdout; a refusal names the next step
// no lock: each start builds in its own folder and one rename decides (after a close, its epics' rename), so a killed run
// never makes the next one wait
'use strict';

import { lstatSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { holdsToken, readDesignFolder } from './planning/design-read.mjs';
import { scanSurfaces } from './planning/detect-surfaces.mjs';
import { invalidHint } from './planning/state-import.mjs';
import { writePolicy } from './planning/testing-policy.mjs';
import { readQueue } from './planning/core.mjs';
import { OLD_PATH, OLD_PATH_ARCHIVED, oldPathArchive, switchListFile, agileBacklogFile, agileDeclinedFile, agileFiledFile, agileDir, buildDir, buildPid, closingDir, closingVersion, epicFile, projectFile, releaseFile, releasesDir, requirementsFile, retroFile, storyFile, storyNumber } from './lib/agile-paths.mjs';
import { limits, renderEpicFile, renderProjectFile, renderReleaseFile, renderRequirementsFile, renderOldPath, withKept } from './lib/agile-render.mjs';
import { judgeDesign } from './lib/agile-judge.mjs';
import { STATUSES, highestIds, readChangeNext, requirementKey, readEpicFile, readEpicStatus, readLessonRecords, readNotYet, readReleaseFile, readRequirementsFile, readStoryFile } from './lib/agile-read.mjs';
import { newerRelease } from './lib/release-decision.mjs';
import { namedReviewers, unanswered } from './lib/agile-setup.mjs';
import { CONTRACTS, rowReader } from './lib/arg-contract.mjs';
import { boundedRun } from './lib/bounded-run.mjs';
import { adviseBranch } from './lib/branch-advice.mjs';
import { slugOf } from './lib/branch-decision.mjs';
import { briefTitle } from './lib/seldon-design.mjs';
import { CAPTURE_HEADINGS, EMPTY_CAPTURE, replaceSection } from './lib/capture-file.mjs';
import { ACTIVE_BULLET, idTokensIn, isRequirementId, parseCaptureSnippets, sectionSpan } from './lib/planning-files.mjs';
import { fenceScanner } from './lib/text-util.mjs';
import { mergeLayers } from './lib/config-merge.mjs';
import { readCurrentBranch } from './lib/git-head.mjs';
import { READS_FILE, ROTATED_READS_FILE } from './lib/read-trace.mjs';
import { ROTATED_TRACE_FILE, TRACE_FILE } from './lib/trace.mjs';
import { signingProblem } from './lib/git-signing.mjs';
import { atomicWrite, ensureRecordsIgnore, makeDir, movePath, recordsPath, removeTree, riskCarryDir, unlinkFile, withPlanningFileLock, writeFileNew } from './lib/planning-store.mjs';
import { fromRoot, onAgilePath } from './lib/project-homes.mjs';
import { REBUILDABLE, emptyState, markAgile, readState, recordsReady, statePath } from './lib/project-state.mjs';
import { emit, emitCaught } from './lib/seam-io.mjs';
import { interviewOptions } from './lib/surface-scan.mjs';

/** @typedef {{reason: string, detail: string, hint: string, issues?: unknown[]}} Refusal */

/** The identity and reviewer calls are local reads, so this only guards a wedged filesystem. */
const CHILD_TIMEOUT_MS = 10000;

/** @param {string} path @returns {import('node:fs').Stats | null} */
function lstatOf(path) {
  try { return lstatSync(path); } catch { return null; }
}

/** Remove a folder another start may be removing too. @param {string} path */
function clear(path) {
  try { removeTree(path); } catch (e) { if (/** @type {any} */ (e).code !== 'ENOENT') throw e; }
}

/** @param {Refusal} r */
function refuse(r) {
  emit({ ok: false, reason: r.reason, detail: r.detail, ...(r.issues ? { issues: r.issues } : {}), hint: r.hint });
}

/** Is that process still running? EPERM means it is, and someone else's. @param {number} pid */
function alive(pid) {
  try { process.kill(pid, 0); return true; } catch (e) { return /** @type {any} */ (e).code === 'EPERM'; }
}

/** @param {string} dir @returns {Refusal} */
function releaseOpen(dir) {
  return { reason: 'release-open', detail: `${agileDir(dir)} already holds a release`,
    hint: 'run /cad-agile, which names that release\'s next step; nothing was written' };
}

/** @param {string} dir @returns {Refusal} */
function unmarked(dir) {
  return { reason: 'unmarked', detail: `${agileDir(dir)} is there but ${statePath(dir)} does not say the project is on the agile path`,
    hint: 'put the state file back from git or your backup, or move that folder aside, then re-run; nothing was written' };
}

/** The release folder's closes: one under way, and the versions already closed. @param {string} agile */
function closes(agile) {
  let names = [];
  try { names = readdirSync(releasesDir(agile)); } catch (e) { if (/** @type {any} */ (e).code !== 'ENOENT') throw e; }
  const closing = names.map(closingVersion).filter((v) => v !== null).sort()[0] ?? null;
  return { closing, closed: names.filter((n) => !n.startsWith('.')).sort() };
}

/** @param {string} dir @param {string[]} closed @returns {Refusal} */
function releaseClosed(dir, closed) {
  return { reason: 'release-closed', detail: `${agileDir(dir)} holds the release closed as ${closed.at(-1)}, and a start makes that folder new`,
    hint: `move ${agileDir(dir)} aside to start the next release here; nothing was written` };
}

/**
 * Why a release can't start in this planning folder, or null.
 * @param {string} dir @returns {Refusal | null}
 */
function refusal(dir) {
  const st = lstatOf(dir);
  if (st === null) return null;
  if (!st.isDirectory()) {
    return { reason: 'planning-dir', detail: `${dir} is not a real folder`,
      hint: 'move it aside, or point --dir at the real planning folder, then re-run; nothing was written' };
  }
  const state = readState(dir);
  const marked = state.kind === 'invalid' && state.reason === 'agile-path';
  const release = lstatOf(agileDir(dir)) !== null;
  if (marked && release) {
    // closed: its files went to releases/, and only a close under way still counts as open
    const { closing, closed } = closes(agileDir(dir));
    return closing === null && closed.length && lstatOf(releaseFile(agileDir(dir))) === null ? releaseClosed(dir, closed) : releaseOpen(dir);
  }
  // the marker goes down before the old files move, so a marked project still holding the list is a move stopped partway
  if (marked && lstatOf(switchListFile(dir)) !== null) {
    return { reason: 'switch', detail: `${dir} was being moved to the new path, and the move stopped partway`,
      hint: 'run /cad-agile --brief <folder> with the same design to finish it; nothing was written' };
  }
  // a marker too damaged to read is still this path's, and the old path's hint for one rebuilds it as an old-path state
  if (release && state.kind === 'invalid' && REBUILDABLE.includes(state.reason)) return unmarked(dir);
  // a marked project keeps its own archives there, so only an unmarked one's archives are the old path's
  const old = readdirSync(dir).filter((name) => OLD_PATH.includes(name) || (!marked && name.startsWith('_archive-'))).sort();
  if (!marked && state.kind === 'invalid') {
    return { reason: 'old-path', detail: `${statePath(dir)}: ${state.reason} - ${state.detail}`, hint: invalidHint(state.reason) };
  }
  if (state.kind === 'valid' && !emptyState(state.state)) old.push(statePath(dir));
  if (old.length) {
    if (!marked && state.kind === 'absent') {
      return { reason: 'old-path', detail: `${dir} belongs to an old-path project with no state file yet: ${old.join(', ')}`,
        hint: 'run /cad-progress once, which writes the old path\'s state file, then re-run; nothing was written' };
    }
    return !marked && state.kind === 'valid' ? landed(dir, old, state.state) : openOldRelease(dir, old);
  }
  return release && !marked ? unmarked(dir) : null;
}

/** @param {string} dir @param {string[]} old @returns {Refusal} */
function openOldRelease(dir, old) {
  return { reason: 'old-path', detail: `${dir} belongs to an old-path project: ${old.join(', ')}`,
    hint: 'close that project\'s release with /cad-milestone and land it with /cad-land before it can leave the old path; nothing was written' };
}

/** Does that archive hold nothing but the old state's copy, as a switch stopped at its marker leaves it? @param {string} archive */
function onlyStateCopy(archive) {
  const names = (/** @type {string} */ f) => { const st = lstatOf(f); return st?.isDirectory() && !st.isSymbolicLink() ? readdirSync(f) : null; };
  const top = names(archive);
  const records = names(join(archive, 'records'));
  return top !== null && top.every((n) => n === 'records') && (records === null ? !top.length : records.every((n) => n === 'state.json' || STATE_COPY_TEMP.test(n)));
}

/** The temp durableWrite stages the old state's copy in, which a start killed inside that write leaves. */
const STATE_COPY_TEMP = /^state\.json\.\d+\.\d+\.tmp$/;

/**
 * Whether an old-path project's release has landed, so a start may move it to this path: no cycle open, no deferred
 * finding left unruled and no risk rulings carried for a land still to run. A land left local clears neither of the
 * last two, so each refusal names the files to clear by hand.
 * @param {string} dir @param {string[]} old @param {import('./lib/project-state.mjs').ProjectState} s @returns {Refusal}
 */
function landed(dir, old, s) {
  const blocked = (/** @type {string} */ detail, /** @type {string} */ hint) => ({ reason: 'old-path', detail, hint: `${hint}; nothing was written` });
  if (s.cycleOpen) return openOldRelease(dir, old);
  // before the marker a switch writes only its list and the old state's copy, so an archive holding anything else isn't one of ours
  if (lstatOf(oldPathArchive(dir)) !== null && !(lstatOf(switchListFile(dir)) !== null && onlyStateCopy(oldPathArchive(dir)))) {
    return blocked(`${oldPathArchive(dir)} is already there, and the switch puts the old path's files in that folder`, 'move that folder aside, then re-run');
  }
  // the state was read through it, and the old path itself refuses a records folder that is a link or a file
  const records = recordsReady(dir);
  if (records.ok === false && (records.reason === 'symlinked-records' || records.reason === 'ENOTDIR')) {
    return blocked(`${join(dir, 'records')} is not a real folder (${records.reason}), so what the old path keeps there can't be moved`,
      'put the records folder back as a real folder, then re-run');
  }
  // the old path may keep a folder of its own by that name, and the switch's release goes there
  if (lstatOf(agileDir(dir)) !== null) {
    return blocked(`${agileDir(dir)} is there, and moving this old-path project puts the new path's release in that folder`, 'move that folder aside, then re-run');
  }
  const queue = readQueue(dir, null);
  if (queue.unreadable.length) {
    return blocked(`the old release's deferred findings can't all be read, so none can be shown left unruled: ${queue.unreadable.map((u) => `${u.path} (${u.detail})`).join(', ')}`,
      'make them readable, then re-run');
  }
  if (queue.members.length) {
    return blocked(`the old release left ${queue.members.length} deferred finding file${queue.members.length === 1 ? '' : 's'} unruled: ${queue.members.map((m) => join(dir, m.path)).join(', ')}`,
      'rule them with /cad-land; if that release was landed by hand, remove those files, then re-run');
  }
  if (lstatOf(riskCarryDir(dir)) !== null) {
    return blocked(`${riskCarryDir(dir)} holds risk rulings carried for a land that hasn't run`,
      'land the release with /cad-land; if it was landed by hand, remove that folder, then re-run');
  }
  return { reason: 'switch', detail: `${dir} belongs to an old-path project whose release has landed: ${old.join(', ')}`,
    hint: 'run /cad-agile --brief <folder> with a finished Seldon design, which shows what moves to the new path and asks first; nothing was written' };
}

/**
 * One of the release's files, read back. A file that isn't there and one that doesn't read are the same refusal, since
 * both mean the release can't say what's next.
 * @template T @param {string} file @param {string} want @param {(text: string) => T | null} read
 * @returns {{value: T} | {refusal: Refusal}}
 */
function readBack(file, want, read) {
  /** @type {T | null} */
  let value = null;
  let detail = `${file} does not hold ${want}`;
  try { value = read(readFileSync(file, 'utf8')); } catch (e) { detail = `${file} could not be read: ${/** @type {any} */ (e).code}`; }
  return value !== null ? { value } : { refusal: { reason: 'release-damaged', detail,
    hint: 'put that file back from git or your backup, or fix what the detail names, then re-run; nothing was written' } };
}

/** An epic's stories are the story files in its folder, in number order. @param {string} agile @param {string} epic */
function storyIds(agile, epic) {
  return readdirSync(dirname(epicFile(agile, epic))).map((name) => storyNumber(name, epic)).filter((n) => n !== null)
    .sort((a, b) => a - b).map((n) => `${epic}-${n}`);
}

/** @param {string} agile @param {string} epic */
function storiesOf(agile, epic) {
  /** @type {import('./lib/agile-read.mjs').Story[]} */
  const value = [];
  for (const id of storyIds(agile, epic)) {
    const story = readBack(storyFile(agile, id), `the story ${id}`, (text) => {
      const read = readStoryFile(text);
      return read?.id === id ? read : null;
    });
    if ('refusal' in story) return story;
    value.push(story.value);
  }
  return { value };
}

/**
 * The highest story number the epic has used: its story files and the IDs its own file names, so one a refinement
 * replaced and removed is never handed out again.
 * @param {string} agile @param {string} epic
 */
function usedNumber(agile, epic) {
  const named = [...readFileSync(epicFile(agile, epic), 'utf8').matchAll(new RegExp(`\\b${epic}-(\\d+)\\b`, 'g'))].map((m) => Number(m[1]));
  return Math.max(0, ...storyIds(agile, epic).map((id) => Number(id.slice(epic.length + 1))), ...named);
}

/**
 * What an epic that isn't done does next. An L is never built, so an epic holding one is refined again.
 * @param {string} agile @param {string} epic @param {string} status
 * @returns {{value: {step: string, first?: string, story?: {id: string, title: string, size: string, status: string}}} | {refusal: Refusal}}
 */
function stepOf(agile, epic, status) {
  if (status !== 'in-progress') return { value: { step: status === 'backlog' ? 'refine' : 'accept' } };
  const stories = storiesOf(agile, epic);
  if ('refusal' in stories) return stories;
  if (!stories.value.length) {
    return { refusal: { reason: 'release-damaged', detail: `${dirname(epicFile(agile, epic))} holds no story, and ${epic} is in progress`,
      hint: 'put its story files back from git or your backup, then re-run; nothing was written' } };
  }
  // one already being built is finished before anything is cut again, or its work would be replaced
  const begun = stories.value.find((s) => s.status === 'in-progress' || s.status === 'review');
  const open = begun ?? stories.value.find((s) => s.status !== 'done');
  if (!begun && stories.value.some((s) => s.status !== 'done' && s.size === 'L')) return { value: { step: 'refine', first: `${epic}-${usedNumber(agile, epic) + 1}` } };
  // the user said what's missing, so it's cut again before the epic is asked about again; until the cut's line closes it,
  // a story not done is one a cut stopped short left, and the cut replaces it rather than building it
  if (!begun && readNotYet(readFileSync(epicFile(agile, epic), 'utf8')) !== null) return { value: { step: 'refine', first: `${epic}-${usedNumber(agile, epic) + 1}` } };
  return { value: open ? { step: 'build', story: { id: open.id, title: open.title, size: open.size, status: open.status } } : { step: 'accept' } };
}

/**
 * The open release's next step, or why it can't say. It writes nothing.
 * @param {string} dir
 */
function whatsNext(dir) {
  const why = refusal(dir);
  if (why === null || why.reason === 'release-closed') return { release: null, epics: [], next: null };
  if (why.reason !== 'release-open') return { refusal: why };
  const agile = agileDir(dir);
  // a close stopped while its files moved: release.md may be either side, and only finishing the move is left
  const { closing } = closes(agile);
  if (closing !== null) {
    const title = [releaseFile(agile), releaseFile(closingDir(agile, closing))].map((f) => { try { return readReleaseFile(readFileSync(f, 'utf8'))?.title; } catch { return undefined; } }).find(Boolean);
    return { release: title ?? closing, epics: [], next: { id: closing, name: title ?? closing, status: 'done', step: 'close', story: undefined, closing } };
  }
  const release = readBack(releaseFile(agile), 'a "# Release:" title and a "## Epics" list of "- E-01: name" lines', readReleaseFile);
  if ('refusal' in release) return release;
  const { title, epics } = release.value;
  for (const { id, name } of epics) {
    const status = readBack(epicFile(agile, id), `a status of ${STATUSES.join(', ')}`, readEpicStatus);
    if ('refusal' in status) return status;
    if (status.value === 'done') continue;
    const step = stepOf(agile, id, status.value);
    if ('refusal' in step) return step;
    return { release: title, epics, next: { id, name, status: status.value, ...step.value } };
  }
  return { release: title, epics, next: null };
}

/**
 * The Change next lines of each accepted epic's retrospective, up to the one being refined, that no epic's Decisions
 * records yet. An epic accepted with no retrospective has none.
 * @param {string} agile @param {{id: string}[]} epics @param {string} epic
 * @returns {{value: {from: string, line: number, text: string}[]} | {refusal: Refusal}}
 */
function openLessons(agile, epics, epic) {
  const recorded = new Set();
  /** @type {{from: string, line: number, text: string}[]} */
  const said = [];
  for (const { id } of epics.slice(0, epics.findIndex((e) => e.id === epic) + 1)) {
    const text = readFileSync(epicFile(agile, id), 'utf8');
    for (const key of readLessonRecords(text)) recorded.add(key);
    if (readEpicStatus(text) !== 'done' || lstatOf(retroFile(agile, id)) === null) continue;
    const retro = readBack(retroFile(agile, id), 'a "## Change next" section', readChangeNext);
    if ('refusal' in retro) return retro;
    said.push(...retro.value.map((l) => ({ from: id, line: l.line, text: l.text })));
  }
  return { value: said.filter((l) => !recorded.has(`${l.from} ${l.line}`)) };
}

/**
 * Each requirement of the release, done, deferred or open: done when a story names it and every story naming it is
 * done in an epic that's done, deferred when it's under Deferred, open otherwise. It writes nothing.
 * @param {string} agile @param {{id: string}[]} epics
 */
function traced(agile, epics) {
  // the close is gated on this count, so a line its writer wouldn't write is one it can't count and nothing passes over it
  const file = readBack(requirementsFile(agile), 'only its writer\'s lines: a "# Requirements:" title, then "## Requirements" with "- **ID**: text" lines under "### " categories, then "## Deferred", then any "## Highest IDs of earlier releases" with one "- ID" line per prefix', (t) => {
    const read = readRequirementsFile(t);
    return read.title === null || !read.whole ? null : read;
  });
  if ('refusal' in file) return file;
  const listed = new Set([...file.value.requirements, ...file.value.deferred].map((q) => q.id));
  /** @type {Map<string, {story: string, done: boolean}[]>} */
  const on = new Map();
  for (const { id } of epics) {
    const epic = readBack(epicFile(agile, id), `a status of ${STATUSES.join(', ')}, a requirements line and a "## Decisions" section`, (t) => {
      const status = readEpicStatus(t);
      const read = readEpicFile(t);
      return status && read ? { status, requirements: read.requirements } : null;
    });
    if ('refusal' in epic) return epic;
    const stories = storiesOf(agile, id);
    if ('refusal' in stories) return stories;
    // a requirement dropped from the file would otherwise read as nothing left open
    for (const [where, ids] of [[epicFile(agile, id), epic.value.requirements], ...stories.value.map((s) => [storyFile(agile, s.id), s.requirements])]) {
      const lost = /** @type {string[]} */ (ids).filter((q) => !listed.has(q));
      if (lost.length) {
        return { refusal: { reason: 'release-damaged', detail: `${where} names ${lost.join(', ')}, which ${requirementsFile(agile)} lists nowhere`,
          hint: 'put the requirement back in REQUIREMENTS.md from git or your backup, or take it off that file, then re-run; nothing was written' } };
      }
    }
    for (const s of stories.value) {
      for (const q of s.requirements) on.set(q, [...(on.get(q) ?? []), { story: s.id, done: s.status === 'done' && epic.value.status === 'done' }]);
    }
  }
  const row = (/** @type {{id: string, text: string}} */ q, /** @type {string} */ status) => ({ id: q.id, text: q.text, status, stories: (on.get(q.id) ?? []).map((s) => s.story) });
  return { value: [...file.value.requirements.map((q) => row(q, (on.get(q.id) ?? []).length && /** @type {{done: boolean}[]} */ (on.get(q.id)).every((s) => s.done) ? 'done' : 'open')),
    ...file.value.deferred.map((q) => row(q, 'deferred'))] };
}

/** @param {string} dir */
function next(dir) {
  const at = whatsNext(dir);
  if ('refusal' in at) return refuse(at.refusal);
  // every epic done: what's left is the close, and it needs each requirement done or deferred
  if (at.next === null && at.release !== null) {
    const trace = traced(agileDir(dir), at.epics);
    if ('refusal' in trace) return refuse(trace.refusal);
    return emit({ ok: true, release: at.release, next: { step: 'close', requirements: trace.value } });
  }
  if (at.next?.step !== 'refine') return emit({ ok: true, release: at.release, next: at.next });
  const lessons = openLessons(agileDir(dir), at.epics, at.next.id);
  if ('refusal' in lessons) return refuse(lessons.refusal);
  emit({ ok: true, release: at.release, next: { ...at.next, ...(lessons.value.length ? { change_next: lessons.value } : {}) } });
}

/** The run and read records' names; a rotation's claim and temps start with them. */
const LOGS = [TRACE_FILE, ROTATED_TRACE_FILE, READS_FILE, ROTATED_READS_FILE];

/** What a review fire or a milestone's own fire leaves at the top of the planning folder. */
const FIRE_FILES = ['REVIEW-', 'ADJUDICATION-', 'DEFERRED-'];

/** What a switch leaves in records/: the code map both paths share. Its ignore file goes with the logs it ignores, and the start writes a new one. */
const KEPT_RECORDS = ['codemap'];

/** The old path's files whose open work a switch copies into the new path's, each archived as well. */
const COPIED = ['PROJECT.md', 'REQUIREMENTS.md', 'CAPTURE.md', 'records/DECLINED.md', 'records/FILED.md'];

/** Is that name at the top of the planning folder the old path's own? A lock goes with the file it locks. @param {string} name */
function oldPathName(name) {
  const base = name.endsWith('.lock') ? name.slice(0, -'.lock'.length) : name;
  return OLD_PATH_ARCHIVED.includes(base) || base.startsWith('_archive-') || FIRE_FILES.some((p) => base.startsWith(p)) || logName(base);
}

/**
 * The old REQUIREMENTS.md's text, '' when there's none. A hand edit or another run may have made it anything, and the
 * IDs it holds can't be judged from a link.
 * @param {string} dir @returns {{text: string, file: string} | {refusal: Refusal}}
 */
function oldRequirements(dir) {
  // a switch stopped after its moves has it in the archive
  const file = [join(dir, 'REQUIREMENTS.md'), join(oldPathArchive(dir), 'REQUIREMENTS.md')].find((f) => lstatOf(f) !== null) ?? join(dir, 'REQUIREMENTS.md');
  const st = lstatOf(file);
  if (st === null) return { text: '', file };
  if (!st.isFile()) {
    return { refusal: { reason: 'old-requirements', detail: `${file} is not a plain file, so the IDs the old path used can't be read`,
      hint: 'put it back as a plain file from git or your backup, then re-run; nothing was written' } };
  }
  try { return { text: readFileSync(file, 'utf8'), file }; } catch (e) {
    return { refusal: { reason: 'old-requirements', detail: `${file} can't be read (${/** @type {any} */ (e).code ?? e}), so the IDs the old path used aren't known`,
      hint: 'make it readable, then re-run; nothing was written' } };
  }
}

/**
 * The designs the old path started from: a folder under .planning/seldon/ with a brief.md whose prd.md holds an ID the old
 * REQUIREMENTS.md holds, which the old path would refuse to take again. The top one is its own files, a named one its
 * folder. A link is never walked, and a design that doesn't read names no ID, so it stays.
 * @param {string} dir @param {string} oldText @returns {string[]}
 */
function closedDesigns(dir, oldText) {
  const top = join(dir, 'seldon');
  if (!lstatOf(top)?.isDirectory()) return [];
  const folders = [top, ...readdirSync(top).sort().map((name) => join(top, name)).filter((f) => lstatOf(f)?.isDirectory())];
  return folders.filter((f) => lstatOf(join(f, 'brief.md'))?.isFile()
    && readDesignFolder(f).read.design.requirements.some((q) => holdsToken(oldText, q.id)))
    .flatMap((f) => (f === top ? SELDON_FILES.filter((name) => lstatOf(join(top, name)) !== null).map((name) => `seldon/${name}`) : [`seldon/${basename(f)}`]));
}

/**
 * The old path's files whose open work a switch carries, from the top or, once moved, the archive; null for one in
 * neither. The old path or a hand wrote each, so one that isn't a plain file is refused by name.
 * @param {string} dir @returns {{value: Record<string, string | null>} | {refusal: Refusal}}
 */
function oldWork(dir) {
  /** @type {Record<string, string | null>} */
  const value = {};
  for (const rel of COPIED.filter((r) => r !== 'REQUIREMENTS.md')) {
    const file = [join(dir, rel), join(oldPathArchive(dir), rel)].find((f) => lstatOf(f) !== null);
    if (file === undefined) { value[rel] = null; continue; }
    const no = (/** @type {string} */ why) => ({ refusal: { reason: 'old-file', detail: `${file} ${why}, so the open work it holds can't be carried`,
      hint: 'put it back as a plain, readable file from git or your backup, or remove it, then re-run; nothing was written' } });
    if (!lstatOf(file)?.isFile()) return no('is not a plain file');
    try { value[rel] = readFileSync(file, 'utf8'); } catch (e) { return no(`can't be read (${/** @type {any} */ (e).code ?? e})`); }
  }
  return { value };
}

/** The old PROJECT.md's sections a switch carries, by the old template's headings. */
const OLD_SECTIONS = ['## What This Is', '## Core Value', '### Out of Scope', '## Constraints', '## Key Decisions'];

/**
 * A section's body in the old PROJECT.md, blank lines trimmed: to the next `## ` as the old path's reader ends one, and a
 * `### ` one at the next `### ` too, since Out of Scope sits inside Requirements. '' when it isn't there.
 * @param {string[]} lines @param {string} heading
 */
function oldSection(lines, heading) {
  const fenced = fenceScanner();
  let start = -1;
  let end = lines.length;
  for (let i = 0; i < lines.length; i++) {
    if (fenced(lines[i])) continue;
    if (start < 0) { if (lines[i].trim() === heading) start = i; continue; }
    if (/^## /.test(lines[i]) || (heading.startsWith('### ') && /^### /.test(lines[i]))) { end = i; break; }
  }
  if (start < 0) return '';
  // the template's footer, which closes the file and not Key Decisions
  return lines.slice(start + 1, end).join('\n').replace(/\n-{3,}\s*\n\*Last updated:[^\n]*\*\s*$/, '').replace(/^\s*\n|\s+$/g, '');
}

/**
 * A carried body with any code fence it opens closed, by fenceScanner's rule (text-util.mjs): left open, it would fence
 * every heading after it in project.md, the Standing rules a close appends among them.
 * @param {string} body
 */
function fenceClosed(body) {
  /** @type {string | null} */
  let open = null;
  for (const line of body.split('\n')) {
    const f = /^ {0,3}(`{3,}|~{3,})\s*(.*)$/.exec(line);
    if (!f) continue;
    if (open === null) open = f[1];
    else if (f[1][0] === open[0] && f[1].length >= open.length && !f[2].trim()) open = null;
  }
  return open === null ? body : `${body}\n${open}`;
}

/**
 * What a switch carries into the new path's files, read the way the old path reads each: the PROJECT.md sections, the
 * v2 requirements as Deferred, the highest ID of each prefix the old REQUIREMENTS.md holds anywhere (the rule a reused ID
 * is refused by), the open todos, seeds and notes as a backlog, and the two ledgers as they are.
 * @param {string} requirements the old REQUIREMENTS.md, '' when there's none @param {Record<string, string | null>} work
 */
function oldCarry(requirements, work) {
  const project = (work['PROJECT.md'] ?? '').split(/\r?\n/);
  const sections = OLD_SECTIONS.map((h) => ({ name: h.replace(/^#+ /, ''), body: fenceClosed(oldSection(project, h)) })).filter((x) => x.body !== '');
  const lines = requirements.split(/\r?\n/);
  const { start, end } = sectionSpan(lines, '## v2 Requirements');
  /** @type {{id: string, text: string}[]} */
  const deferred = [];
  const seen = new Set();
  const fenced = fenceScanner();
  for (let i = 0; i < end; i++) {
    // fed every line from the top, so the fence state inside the section is the document's
    if (fenced(lines[i]) || i <= start) continue;
    const m = ACTIVE_BULLET.exec(lines[i]);
    const id = m?.[1].trim() ?? '';
    const text = m ? lines[i].slice(m[0].length).replace(/^:?\s*/, '').trim() : '';
    if (!isRequirementId(id) || text === '' || seen.has(requirementKey(id))) continue;
    seen.add(requirementKey(id));
    deferred.push({ id, text });
  }
  const capture = (work['CAPTURE.md'] ?? '').split(/\r?\n/);
  let backlog = EMPTY_CAPTURE;
  let items = 0;
  for (const [kind, heading] of Object.entries(CAPTURE_HEADINGS)) {
    const span = sectionSpan(capture, heading);
    if (span.start < 0) continue;
    const open = parseCaptureSnippets(capture.slice(span.start, span.end).join('\n')).map((x) => x.text)
      .filter((x) => !x.startsWith('[closed] ') && x !== 'None.');
    if (!open.length) continue;
    items += open.length;
    backlog = replaceSection(backlog, heading, `${open.map((x) => (kind === 'todo' ? `- [ ] ${x}` : `- ${x}`)).join('\n')}\n`);
  }
  return { project: sections.length ? renderOldPath(sections) : null, deferred,
    earlier: highestIds(idTokensIn(requirements).filter(isRequirementId)), backlog: items ? backlog : null,
    declined: work['records/DECLINED.md'], filed: work['records/FILED.md'] };
}

/**
 * The list a stopped switch left, read as a record another run wrote: each line has to be a top-level name of the old
 * path's, one entry under records/, or a design under seldon/ that is closed or already archived, which never names the
 * design being started. `missing` when it's gone, which another start finishing the move does.
 * @param {string} dir @param {string} oldText @returns {{value: string[]} | {missing: true} | {refusal: Refusal}}
 */
function heldList(dir, oldText) {
  const file = switchListFile(dir);
  const bad = (/** @type {string} */ why) => ({ refusal: { reason: 'switch-list', detail: `${file} ${why}, so what the stopped move still has to move isn't known`,
    hint: 'put it back from your backup, or finish the move by hand into _archive-old-path/ and remove it, then re-run; nothing was moved' } });
  const st = lstatOf(file);
  if (st === null) return { missing: true };
  if (!st.isFile()) return bad('is not a plain file');
  const lines = readFileSync(file, 'utf8').split('\n').filter((l) => l !== '');
  const own = [basename(oldPathArchive(dir)), basename(switchListFile(dir))];
  const closed = closedDesigns(dir, oldText);
  const named = (/** @type {string} */ rel) => {
    const parts = rel.split('/');
    if (parts.length === 1) return oldPathName(rel) && !own.includes(rel);
    const [home, name] = parts;
    if (parts.length !== 2 || name === '' || name === '.' || name === '..') return false;
    if (home === 'records') return !KEPT_RECORDS.includes(name);
    return home === 'seldon' && (closed.includes(rel) || lstatOf(join(oldPathArchive(dir), rel)) !== null);
  };
  const wrong = lines.filter((l) => !named(l));
  if (!lines.length) return bad('names no path');
  if (wrong.length) return bad(`names ${wrong.map((l) => JSON.stringify(l)).join(', ')}, which no switch moves`);
  return { value: lines };
}

/** Is that name the run or read record, or a rotation's claim or temp beside one? @param {string} name */
function logName(name) {
  return LOGS.some((log) => name === log || name.startsWith(`${log}.`));
}

/**
 * Move the old path's files into the archive, holding the switch's own lock so a second start waits its turn. It judges
 * the project again from disk first, since the start's look may be minutes old: an unmarked one must still be landed and
 * gets a list written fresh, a marked one finishes the list on disk. Then the marker takes the old state's place, with
 * its copy in the archive, and each listed path goes in. The list or a refusal comes back.
 * @param {string} dir @returns {Moved | {refusal: Refusal}}
 */
function moveOldPath(dir) {
  const run = withPlanningFileLock(switchListFile(dir), () => moveLocked(dir), 'switch-locked');
  if (run.ok === false) {
    return { refusal: { reason: 'switch-locked', detail: run.detail,
      hint: 'another start is moving this project to the new path - let it finish, or if none is running re-run in two minutes; nothing was moved by this run' } };
  }
  return run.value;
}

/** @typedef {{archive: string[], carry: ReturnType<typeof oldCarry>}} Moved */

/** @param {string} dir @returns {Moved | {refusal: Refusal}} */
function moveLocked(dir) {
  const archive = oldPathArchive(dir);
  const old = oldRequirements(dir);
  if ('refusal' in old) return old;
  const marked = onAgilePath(dir);
  /** @type {string[]} */
  let paths;
  if (!marked) {
    const why = refusal(dir);
    if (why === null || why.reason !== 'switch') return { refusal: why ?? releaseOpen(dir) };
    paths = switchPlan(dir, old.text).archive;
  } else {
    const held = heldList(dir, old.text);
    // gone under a marker: another start finished the move while this one waited
    if ('missing' in held) return { refusal: refusal(dir) ?? releaseOpen(dir) };
    if ('refusal' in held) return held;
    paths = held.value;
  }
  // a link or a file where the archive's folders go would carry the old files out of .planning
  for (const f of [archive, join(archive, 'records'), join(archive, 'seldon')]) {
    const st = lstatOf(f);
    if (st !== null && (st.isSymbolicLink() || !st.isDirectory())) {
      return { refusal: { reason: 'switch-archive', detail: `${f} is not a real folder, and the old path's files go in it`,
        hint: 'move it aside, then re-run; nothing was moved by this run' } };
    }
  }
  // before the marker nothing has moved, so a twin isn't this switch's; after it, a log a hook wrote since and the ignore
  // file a start writes after its moves are the new path's own
  const both = paths.filter((rel) => rel !== 'records/state.json' && lstatOf(join(dir, rel)) !== null && lstatOf(join(archive, rel)) !== null
    && !(marked && rel.startsWith('records/') && (logName(basename(rel)) || rel === 'records/.gitignore')));
  if (both.length) {
    return { refusal: { reason: 'switch-twins', detail: `${both.join(', ')} ${both.length === 1 ? 'is' : 'are'} both at the top of ${dir} and in ${archive}`,
      hint: 'keep the one you want and move the other aside, then re-run; nothing was moved by this run' } };
  }
  if (!marked) atomicWrite(switchListFile(dir), `${paths.join('\n')}\n`);
  makeDir(join(archive, 'records'));
  // a dead start's half-written copy: under this lock no other start is writing one, and old-path writers never write here
  if (!marked) for (const n of readdirSync(join(archive, 'records'))) if (STATE_COPY_TEMP.test(n)) unlinkFile(join(archive, 'records', n));
  const mark = markAgile(dir, join(archive, 'records', 'state.json'));
  // an old-path command opened a cycle after this start judged the project landed: judged again, it's an open release
  if (mark.ok === false && mark.reason === 'cycle-open') return { refusal: refusal(dir) ?? releaseOpen(dir) };
  if (mark.ok === false) {
    return { refusal: { reason: mark.reason, detail: `${statePath(dir)}: ${mark.detail}`,
      hint: mark.reason === 'state-locked'
        ? 'another command is writing the state file, or one was killed doing it - re-run in two minutes; nothing was moved'
        : 'fix the cause the detail names, then re-run; nothing was moved' } };
  }
  for (const rel of paths) {
    const from = join(dir, rel);
    const to = join(archive, rel);
    if (rel === 'records/state.json' || lstatOf(from) === null || lstatOf(to) !== null) continue;
    makeDir(dirname(to));
    movePath(from, to);
  }
  // its ignore file moved with the logs, and the new path's records need their own
  ensureRecordsIgnore(dir);
  // read once it's all in the archive, so what's carried is what's kept, a capture an old-path command wrote meanwhile too
  const work = oldWork(dir);
  if ('refusal' in work) return work;
  const req = oldRequirements(dir);
  if ('refusal' in req) return req;
  return { archive: paths, carry: oldCarry(req.text, work.value) };
}

/** Remove the switch's list, which another start finishing the same move may have done first. @param {string} dir */
function dropList(dir) {
  try { unlinkFile(switchListFile(dir)); } catch (e) { if (/** @type {any} */ (e).code !== 'ENOENT') throw e; }
}

/**
 * What moving this old-path project to the agile path does, by path under the planning folder: what it archives into
 * _archive-old-path/, which of those it copies open work from, and what it leaves. A name the old path doesn't write
 * stays, so the user's own files are never swept up.
 * @param {string} dir @param {string} oldText @returns {{archive: string[], copy: string[], leave: string[]}}
 */
function switchPlan(dir, oldText) {
  const archive = [];
  const leave = [];
  const own = [basename(oldPathArchive(dir)), basename(switchListFile(dir))];
  const closed = closedDesigns(dir, oldText);
  for (const name of readdirSync(dir).sort()) {
    if (name === 'records' && lstatOf(join(dir, name))?.isDirectory()) {
      for (const inner of readdirSync(join(dir, name)).sort()) (KEPT_RECORDS.includes(inner) ? leave : archive).push(`records/${inner}`);
    } else if (name === 'seldon' && closed.length) {
      archive.push(...closed);
      leave.push(...readdirSync(join(dir, name)).sort().map((inner) => `seldon/${inner}`).filter((rel) => !closed.includes(rel)));
    } else {
      if (!own.includes(name)) (oldPathName(name) ? archive : leave).push(name);
    }
  }
  return { archive, copy: COPIED.filter((rel) => archive.includes(rel)), leave };
}

/**
 * Stage a switch for its commit: the archive's copy of every file git tracks under the planning folder, unless git
 * ignores it there, and the ledgers the switch wrote. What git didn't track stays untracked, a log ignored only by an
 * anchored line included. Only git's index is written, so a run stopped before the commit stages the same again, and
 * once it's committed git tracks nothing at the old places and this stages nothing.
 * @param {string} dir
 */
function stageSwitch(dir) {
  const root = dirname(resolve(dir));
  const planning = fromRoot(root, resolve(dir));
  const archive = fromRoot(root, oldPathArchive(resolve(dir)));
  // the names come from the repository, so a `*` in one is a name, never a pattern that sweeps up its neighbours
  const git = (/** @type {string[]} */ args) => boundedRun('git', ['--literal-pathspecs', ...args], { cwd: root, timeout: CHILD_TIMEOUT_MS });
  const failed = (/** @type {string} */ what) => refuse({ reason: 'git-failed', detail: `git couldn't ${what}`,
    hint: 'run it at the top of the project, inside its repository, then re-run' });
  const listed = git(['ls-files', '-z', '--', planning]);
  if (!listed.ok) return failed(`list what it tracks under ${planning}`);
  // moved means gone from where git tracks it, so a file the user writes later under an archived name is theirs; the
  // marker and the new ignore file take their old places, so those two copies count until HEAD holds them
  const rewritten = [statePath(resolve(dir)), recordsPath(resolve(dir), '.gitignore')].map((f) => fromRoot(root, f));
  const committed = new Set(git(['ls-tree', '-r', '-z', '--name-only', 'HEAD', '--', archive]).stdout.split('\0'));
  const moved = listed.stdout.split('\0').filter((p) => p && !p.startsWith(`${archive}/`))
    .map((old) => ({ old, copy: `${archive}/${old.slice(planning.length + 1)}` }))
    .filter(({ old, copy }) => lstatOf(join(root, copy))?.isFile()
      && (rewritten.includes(old) ? !committed.has(copy) : lstatOf(join(root, old)) === null));
  if (!moved.length) return emit({ ok: true, staged: 0, paths: [] });
  const ledgers = [agileBacklogFile, agileDeclinedFile, agileFiledFile].map((f) => fromRoot(root, f(agileDir(resolve(dir)))))
    .filter((p) => lstatOf(join(root, p))?.isFile());
  const wanted = [...moved.map((m) => m.copy), ...ledgers];
  /** @type {Set<string>} */
  const ignored = new Set();
  // git answers each ignored one, and exits 1 with none
  for (let i = 0; i < wanted.length; i += 200) {
    for (const p of git(['check-ignore', '-z', '--', ...wanted.slice(i, i + 200)]).stdout.split('\0')) if (p) ignored.add(p);
  }
  const add = wanted.filter((p) => !ignored.has(p));
  for (let i = 0; i < add.length; i += 200) {
    if (!git(['add', '--', ...add.slice(i, i + 200)]).ok) return failed(`stage the archive's copies under ${archive}`);
  }
  // records/ and seldon/ keep what a switch leaves, so they're named by the entry that moved
  const top = (/** @type {string} */ old) => {
    const parts = old.slice(planning.length + 1).split('/');
    return `${planning}/${parts.slice(0, (parts[0] === 'records' || parts[0] === 'seldon') && parts.length > 1 ? 2 : 1).join('/')}`;
  };
  // code-unit order, so the list doesn't shift with the machine's locale
  const paths = [...new Set(moved.map((m) => top(m.old)))].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  if (moved.some((m) => add.includes(m.copy))) paths.push(archive);
  emit({ ok: true, staged: add.length, paths: [...paths, ...ledgers.filter((p) => add.includes(p))] });
}

/**
 * The design and the project's settings, or why no start can go ahead here. It writes nothing.
 * @param {string} dir @param {string} design
 */
function ready(dir, design) {
  const no = (/** @type {Refusal} */ refusal) => ({ refusal });
  const folder = resolve(design);
  if (!statIsDir(folder)) {
    return no({ reason: 'no-design-dir', detail: `${folder} is not a folder`,
      hint: 'point --design at the folder Seldon wrote the design into, then re-run; nothing was written' });
  }
  const early = refusal(dir);
  // a closed release is where the next one starts, and a landed old-path release is where a switch does
  if (early && early.reason !== 'release-closed' && early.reason !== 'switch') return no(early);
  const { read, issues, texts } = readDesignFolder(folder);
  const decisions = [...read.decisions.values()];
  // a design with a document missing has no text to judge, and its own issue says so
  if (!issues.length) issues.push(...judgeDesign(read.design.phases, read.lost, read.design.title, read.design.brief, decisions, texts));
  if (issues.length) {
    return no({ reason: 'design-refused',
      detail: `the design in ${folder} has ${issues.length} problem${issues.length === 1 ? '' : 's'} - the issues list names each`,
      issues,
      hint: 'fix each issue in the design folder, by a Seldon rerun of that document or by hand, then re-run; nothing was written' });
  }
  const { config, warnings, tornLayers } = mergeLayers(join(dir, 'config.json'));
  // a layer that can't be read would ask again for what it already answers
  if (tornLayers.length) {
    return no({ reason: 'config-unreadable', detail: warnings.join('; '),
      hint: 'repair the config file the detail names, then re-run; nothing was written' });
  }
  const closed = early?.reason === 'release-closed' ? closedRelease(dir) : null;
  const oldRead = early?.reason === 'switch' ? oldRequirements(dir) : null;
  if (oldRead !== null && 'refusal' in oldRead) return no(oldRead.refusal);
  const old = oldRead === null ? null : /** @type {{text: string, file: string}} */ (oldRead).text;
  // the old path's own rule: an ID anywhere in its REQUIREMENTS.md is taken, whatever section or fence it's in
  const reused = old === null ? [] : read.design.requirements.map((q) => q.id).filter((id) => holdsToken(old, id));
  if (reused.length) {
    return no({ reason: 'requirement-ids-used', detail: `${reused.join(', ')} ${reused.length === 1 ? 'is' : 'are'} already in ${/** @type {{file: string}} */ (oldRead).file}, and an ID names one requirement for good`,
      hint: 'rename each in the design\'s prd.md and in every epics.md Requirements line that names it, by a Seldon rerun or by hand, then re-run; nothing was written' });
  }
  const work = old === null ? null : oldWork(dir);
  if (work !== null && 'refusal' in work) return no(work.refusal);
  if (closed !== null && 'refusal' in closed) return no(closed.refusal);
  const carried = closed !== null && 'value' in closed ? closed.value : null;
  const named = new Set(read.design.requirements.map((q) => requirementKey(q.id)));
  const used = carried === null ? [] : read.design.requirements.map((q) => q.id).filter((id) => carried.done.has(requirementKey(id)));
  if (used.length) {
    return no({ reason: 'requirement-ids-used', detail: `${used.join(', ')} ${used.length === 1 ? 'is' : 'are'} done in a closed release, and an ID names one requirement for good`,
      hint: `number the design's new requirements past the highest each prefix used (${carried?.earlier.join(', ')}), by a Seldon rerun or by hand, then re-run; nothing was written` });
  }
  const epics = carried === null ? { epics: read.design.phases } : renumbered(read.design.phases, carried.top);
  if ('refusal' in epics) return no(epics.refusal);
  // one the design names again is taken up, with the design's words
  let switching = null;
  // the folders it lists were written by the old path or by hand, and one that can't be listed can't be moved
  try { switching = old === null ? null : switchPlan(dir, old); } catch (e) {
    return no({ reason: 'old-path', detail: `a folder moving this project has to list can't be read: ${/** @type {any} */ (e).message ?? e}`,
      hint: 'make it readable, then re-run; nothing was written' });
  }
  // once the marker is down some paths may have moved, so the list the first run wrote is the one to finish
  if (switching !== null && onAgilePath(dir)) {
    const held = heldList(dir, /** @type {string} */ (old));
    // another start finished the move since this one looked
    if ('missing' in held) return no(refusal(dir) ?? releaseOpen(dir));
    if ('refusal' in held) return no(held.refusal);
    switching = { ...switching, archive: held.value, copy: COPIED.filter((rel) => held.value.includes(rel)) };
  }
  return { design: { ...read.design, phases: epics.epics }, decisions, config, switching,
    closed: carried === null ? null : { ...carried, deferred: carried.deferred.filter((q) => !named.has(requirementKey(q.id))) } };
}

/**
 * What a start after a close carries from the closed releases: the highest epic number they used, the requirements they
 * finished, the deferred ones still open, the highest ID of each prefix, and project.md. All of it was written by an
 * earlier run or by hand, so a name that isn't an epic's is passed over, and a release folder, a requirements file or a
 * project.md that isn't what a close leaves is refused.
 * @param {string} dir
 * @returns {{value: {top: number, project: string | null, done: Set<string>, deferred: {id: string, text: string}[], earlier: string[]}} | {refusal: Refusal}}
 */
function closedRelease(dir) {
  const agile = agileDir(dir);
  let top = 0;
  const done = new Set();
  /** @type {Map<string, {id: string, text: string}>} */
  const deferred = new Map();
  /** @type {string[]} */
  const ids = [];
  /** @type {{version: string, at: number}[]} */
  const homes = [];
  for (const v of closes(agile).closed) {
    const st = lstatOf(join(releasesDir(agile), v));
    if (!st?.isDirectory()) {
      return { refusal: { reason: 'closed-release', detail: `${join(releasesDir(agile), v)} is not a folder, and releases/ holds only closed releases`,
        hint: 'move it out of releases/, then re-run; nothing was written' } };
    }
    homes.push({ version: v, at: st.mtimeMs });
  }
  // oldest first, so a later release's words for a requirement it deferred again are the ones carried
  for (const { version: v } of homes.sort((a, b) => newerRelease(b, a))) {
    const home = join(releasesDir(agile), v);
    const file = requirementsFile(home);
    const read = lstatOf(file)?.isFile() ? readRequirementsFile(readFileSync(file, 'utf8')) : null;
    if (read === null || read.title === null || !read.whole) {
      return { refusal: { reason: 'closed-requirements', detail: `${file} is not a requirements file the close wrote whole, so the IDs that release used aren't known`,
        hint: 'put it back from git, then re-run; nothing was written' } };
    }
    for (const q of read.requirements) done.add(requirementKey(q.id));
    for (const q of read.deferred) { deferred.delete(requirementKey(q.id)); deferred.set(requirementKey(q.id), q); }
    ids.push(...read.requirements.map((q) => q.id), ...read.deferred.map((q) => q.id), ...read.earlier);
    const epics = join(home, 'epics');
    if (!lstatOf(epics)?.isDirectory()) continue;
    for (const name of readdirSync(epics)) {
      const n = Number(/^E-(\d{2,})$/.exec(name)?.[1]);
      if (Number.isSafeInteger(n)) top = Math.max(top, n);
    }
  }
  const project = lstatOf(projectFile(agile));
  if (project !== null && !project.isFile()) {
    return { refusal: { reason: 'project-file', detail: `${projectFile(agile)} is not a file`,
      hint: 'put project.md back as a plain file from git, or remove it, then re-run; nothing was written' } };
  }
  for (const key of done) deferred.delete(key);
  return { value: { top, project: project === null ? null : readFileSync(projectFile(agile), 'utf8'), done,
    deferred: [...deferred.values()], earlier: highestIds(ids) } };
}

/**
 * The design's epics numbered after `top`: a story's task folder is named by its ID and outlives its release.
 * @param {import('./lib/seldon-design.mjs').Phase[]} epics @param {number} top
 * @returns {{epics: import('./lib/seldon-design.mjs').Phase[]} | {refusal: Refusal}}
 */
function renumbered(epics, top) {
  const at = epics.map((e) => Number(e.epic.slice(2)));
  const shift = Math.max(0, top + 1 - Math.min(...at));
  if (shift === 0) return { epics };
  const moved = at.map((n) => n + shift);
  // E-01 and E-001 are two IDs and one number, and a number past 2^53 rounds into its neighbour
  if (new Set(moved).size !== moved.length || !moved.every(Number.isSafeInteger)) {
    return { refusal: { reason: 'epic-numbers', detail: `numbered after E-${top}, the highest a closed release used, the design's ${epics.map((e) => e.epic).join(', ')} don't each get an ID of their own`,
      hint: 'give each epic in epics.md its own number, or rename the closed release\'s epic folder the detail names, then re-run; nothing was written' } };
  }
  const ids = new Map(epics.map((e, i) => [e.epic, `E-${String(moved[i]).padStart(2, '0')}`]));
  return { epics: epics.map((e) => ({ ...e, epic: /** @type {string} */ (ids.get(e.epic)), builds_on: e.builds_on.map((b) => ids.get(b) ?? b) })) };
}

/** Is that folder empty, or gone? @param {string} path */
function empty(path) {
  try { return readdirSync(path).length === 0; } catch (e) { if (/** @type {any} */ (e).code === 'ENOENT') return true; throw e; }
}

/**
 * Another start that is moving files in: a live pid whose build folder still holds some. An empty one has nothing left to
 * move, and its pid may be another process's by now.
 * @param {string} dir @returns {Refusal | null}
 */
function otherStart(dir) {
  const pid = readdirSync(dir).map(buildPid).find((p) => p !== null && p !== process.pid && alive(p) && !empty(buildDir(dir, p)));
  return pid === undefined ? null : { reason: 'start-running', detail: `another start (pid ${pid}) is writing ${buildDir(dir, pid)}`,
    hint: `let it finish and run /cad-agile; if no start is running here, remove ${buildDir(dir, pid)} and re-run; nothing was written` };
}

/** Can git say who it would commit as? `git var` judges that the way a commit does. @param {string} root */
function hasIdentity(root) {
  return ['GIT_AUTHOR_IDENT', 'GIT_COMMITTER_IDENT'].every((name) =>
    boundedRun('git', ['var', name], { cwd: root, timeout: CHILD_TIMEOUT_MS }).ok);
}

/** The project's reviewers, read by the resolve every review makes. @param {string} dir @param {any} config */
function reviewersOf(dir, config) {
  // --no-record, or asking would write to the run record before anything is started
  const r = boundedRun(process.execPath, [fileURLToPath(new URL('route.mjs', import.meta.url)), 'resolve', '--role', 'cad-reviewer',
    '--no-record', '--file', join(resolve(dir), 'config.json')], { cwd: dirname(resolve(dir)), timeout: CHILD_TIMEOUT_MS });
  if (!r.ok) throw new Error('route.mjs could not say who reviews this project');
  const resolved = JSON.parse(r.stdout);
  return { ...namedReviewers(config, resolved), warnings: resolved.warnings ?? [] };
}

/** Everything a start needs to ask, and nothing written. @param {string} dir @param {string} design */
function check(dir, design) {
  const got = ready(dir, design);
  if ('refusal' in got) return refuse(got.refusal);
  const root = dirname(resolve(dir));
  if (!hasIdentity(root)) {
    return refuse({ reason: 'no-git-identity', detail: 'git has no name and email to commit with here',
      hint: 'set them with git config --global user.name and git config --global user.email, then re-run; nothing was written' });
  }
  const unsigned = signingProblem(root);
  if (unsigned !== null) {
    return refuse({ reason: 'signing-failed', detail: `git can't make a signed commit here: ${unsigned}`,
      hint: 'fix the key, or the commit.gpgsign, user.signingkey and gpg.format settings behind it, then re-run; in a folder git doesn\'t know yet, making it a repository first lets its own settings apply; the check wrote nothing' });
  }
  const open = unanswered(got.config);
  /** @type {Record<string, unknown>} */
  const ask = {};
  if (open.includes('surfaces')) {
    const scanned = scanSurfaces(root);
    if ('error' in scanned) throw new Error(`${root} cannot be listed (${scanned.error})`);
    ask.surfaces = interviewOptions(scanned.scan);
  }
  if (open.includes('testing')) ask.constraints = limits(got.decisions);
  emit({ ok: true, release: got.design.title, epics: got.design.phases.length, unanswered: open, ...ask, ...(got.switching ? { switch: got.switching } : {}),
    decide: adviseBranch(root, got.config.git || {}, { title: got.design.title }),
    reviewers: reviewersOf(dir, got.config) });
}

/**
 * A switch is judged, moved and built under its own lock, so a second start never judges a project the first is moving,
 * and is told to wait instead. Any other start needs none: its build folder and one rename keep two apart.
 * @param {string} dir @param {string} design @param {string} [commitHere] the user's "Commit here anyway"
 */
function start(dir, design, commitHere) {
  if (lstatOf(switchListFile(dir)) === null && refusal(dir)?.reason !== 'switch') return startHere(dir, design, commitHere, false);
  const run = withPlanningFileLock(switchListFile(dir), () => startHere(dir, design, commitHere, true), 'switch-locked');
  if (run.ok === false) {
    refuse({ reason: 'switch-locked', detail: run.detail,
      hint: 'another start is moving this project to the new path - let it finish, or if none is running re-run in two minutes; nothing was written by this run' });
  }
}

/** @param {string} dir @param {string} design @param {string | undefined} commitHere @param {boolean} locked holding the switch's lock */
function startHere(dir, design, commitHere, locked) {
  const got = ready(dir, design);
  if ('refusal' in got) {
    // a switch whose release was renamed into place and stopped before its list went
    if (got.refusal.reason === 'release-open' && lstatOf(switchListFile(dir)) !== null) {
      const old = oldRequirements(dir);
      if ('refusal' in old) return refuse(old.refusal);
      const held = heldList(dir, old.text);
      if ('refusal' in held) return refuse(held.refusal);
      dropList(dir);
      return emit({ ok: true, folder: agileDir(dir), switched: { archive: 'value' in held ? held.value : [] }, finished: true });
    }
    return refuse(got.refusal);
  }
  const open = unanswered(got.config);
  if (open.length) {
    return refuse({ reason: 'setup-unanswered', detail: `this project's setup still has ${open.join(', ')} to answer`,
      hint: 'run /cad-agile --brief with this design, which asks for each; nothing was written' });
  }
  // the answer was given about the branch the start is on, and keeping it for any other would be consent nobody gave
  const on = commitHere === undefined ? '' : readCurrentBranch(dirname(resolve(dir)));
  if (commitHere !== undefined && commitHere !== on) {
    return refuse({ reason: 'commit-here-not-current', detail: `--commit-here names ${commitHere}, and the start is on ${on || 'no branch'}`,
      hint: 'pass the branch the start is on, the one the user said to commit on anyway; nothing was written' });
  }

  const { decisions, closed, design: { title, brief, requirements, phases: epics, uncovered } } = got;
  // another start is moving its files in, and the leftover epics/ cleared below may be its
  const running = closed === null ? null : otherStart(dir);
  if (running !== null) return refuse(running);
  /** @type {string[] | null} */
  let switched = null;
  /** @type {Moved['carry'] | null} */
  let carry = null;
  // first, so a move it refuses leaves the project as it was; a project that turned into a switch since the first look takes the lock here
  if (got.switching) {
    const moved = locked ? moveLocked(dir) : moveOldPath(dir);
    if ('refusal' in moved) return refuse(moved.refusal);
    switched = moved.archive;
    carry = moved.carry;
  }
  makeDir(dir);
  // part of the start, so one that died before it gets it written by the next
  writePolicy(dirname(resolve(dir)), got.config.testing);
  // of the release, the marker goes first: a run that dies after it leaves a project the old path refuses, and the next start finishes
  const marked = markAgile(dir);
  if (marked.ok === false) {
    return emit({ ok: false, reason: marked.reason, detail: `${statePath(dir)}: ${marked.detail}`,
      hint: marked.reason === 'state-locked'
        ? 'another command is writing here, or one was killed doing it - re-run in two minutes, or remove the lock the detail names now if nothing else is running; no release file was written'
        : 'fix the cause the detail names, then re-run; no release file was written' });
  }
  // a start killed as it made the records folder never got to its ignore file
  ensureRecordsIgnore(dir);
  for (const name of readdirSync(dir)) {
    const pid = buildPid(name);
    // a dead run's half-built folder, this pid's own from before a reboot, or one with nothing left to move
    if (pid !== null && (pid === process.pid || !alive(pid) || empty(join(dir, name)))) clear(join(dir, name));
  }
  if (closed !== null) {
    // asked again just before the clear: a start that finished since the first ask opened its release, and one still moving holds its folder
    if (lstatOf(releaseFile(agileDir(dir))) !== null) return refuse(releaseOpen(dir));
    const late = otherStart(dir);
    if (late !== null) return refuse(late);
    // no release.md, no close under way and no start moving, so only a start that died moving its files in left epics/ there
    clear(join(agileDir(dir), 'epics'));
  }
  const building = buildDir(dir);
  for (const e of epics) {
    makeDir(dirname(epicFile(building, e.epic)));
    writeFileNew(epicFile(building, e.epic), renderEpicFile(e));
  }
  writeFileNew(projectFile(building), withKept(renderProjectFile(title, brief, epics, decisions), closed?.project ?? null, carry?.project));
  writeFileNew(requirementsFile(building), renderRequirementsFile(title, requirements, closed?.deferred ?? carry?.deferred ?? [], closed?.earlier ?? carry?.earlier ?? []));
  // a switch's open work, which lands with the release's rename
  if (carry?.backlog) writeFileNew(agileBacklogFile(building), carry.backlog);
  if (typeof carry?.declined === 'string') writeFileNew(agileDeclinedFile(building), carry.declined);
  if (typeof carry?.filed === 'string') writeFileNew(agileFiledFile(building), carry.filed);
  writeFileNew(releaseFile(building), renderReleaseFile(title, brief, epics, commitHere));
  // after a close agile/ holds the releases, ledgers and tasks, so the new files go in one by one and release.md opens it last
  const [from, to] = closed === null ? [building, agileDir(dir)] : [join(building, 'epics'), join(agileDir(dir), 'epics')];
  try {
    movePath(from, to);
  } catch (e) {
    // two starts at once: the first rename won, and a folder never renames over a full one
    if (lstatOf(to) === null) throw e;
    removeTree(building);
    return refuse(releaseOpen(dir));
  }
  if (closed !== null) {
    for (const file of [requirementsFile, projectFile, releaseFile]) movePath(file(building), file(agileDir(dir)));
    // emptied, so a start begun meanwhile may have cleared it already
    clear(building);
  }
  // last, so a run stopped before it is told apart from a start that never moved anything
  if (switched !== null) dropList(dir);
  emit({ ok: true, release: title, folder: agileDir(dir), epics: epics.map((e) => ({ id: e.epic, name: e.name })), uncovered,
    ...(switched !== null ? { switched: { archive: switched } } : {}),
    next: { id: epics[0].epic, name: epics[0].name, status: 'backlog', step: 'refine' } });
}

const DESIGN_FILES = ['brief.md', 'prd.md', 'spine.md', 'epics.md'];

/** Every file Seldon writes in a design's folder (its SKILL.md), the architecture document written only on request among them. */
const SELDON_FILES = [...DESIGN_FILES, 'architecture.md'];

/** Seldon reads a bare reply of one of these as its step or its architecture document, so no design is named one. */
const SELDON_WORDS = ['brief', 'prd', 'spine', 'epics', 'architecture'];

/**
 * The designs under .planning/seldon/ no release has started from: a brief.md whose title no release, open or closed,
 * carries. A file another run or a hand edit wrote is only read, and one that isn't a plain file is passed over.
 * @param {string} dir @returns {{folder: string, title: string}[]}
 */
function waitingDesigns(dir) {
  const top = join(dir, 'seldon');
  if (!lstatOf(top)?.isDirectory()) return [];
  const agile = agileDir(dir);
  const homes = [agile, ...closes(agile).closed.map((v) => join(releasesDir(agile), v))];
  const started = new Set(homes.map((h) => (lstatOf(releaseFile(h))?.isFile() ? readReleaseFile(readFileSync(releaseFile(h), 'utf8'))?.title : null)));
  const folders = [top, ...readdirSync(top).sort().map((name) => join(top, name)).filter((f) => lstatOf(f)?.isDirectory())];
  return folders.filter((f) => lstatOf(join(f, 'brief.md'))?.isFile())
    .map((folder) => ({ folder, title: briefTitle(readFileSync(join(folder, 'brief.md'), 'utf8')) }))
    .filter((d) => d.title !== '' && !started.has(d.title));
}

/**
 * Where a design written without one goes, as Seldon would put it: the top of .planning/seldon/ until a brief.md is
 * there, then a folder named for the title, which is taken once anything is in it. After a close it also gives the
 * highest ID each prefix used and the deferred requirements, so the draft numbers past them. With no title it lists the
 * designs no release has started from. It writes nothing.
 * @param {string} dir @param {string | undefined} title
 */
function designFolder(dir, title) {
  const why = refusal(dir);
  if (why !== null && why.reason !== 'release-closed') return refuse(why);
  if (title === undefined) return emit({ ok: true, waiting: waitingDesigns(dir) });
  const carried = why === null ? null : closedRelease(dir);
  if (carried !== null && 'refusal' in carried) return refuse(carried.refusal);
  const ids = carried !== null && 'value' in carried ? { earlier: carried.value.earlier, deferred: carried.value.deferred } : { earlier: [], deferred: [] };
  const slug = slugOf(title);
  const unusable = slug === '' ? 'it has no letter or digit' : SELDON_WORDS.includes(slug) ? `"${slug}" is one of Seldon's own words`
    : slug.length > 64 ? 'its name runs past 64 characters' : null;
  if (unusable !== null) {
    return refuse({ reason: 'title-slug', detail: `${JSON.stringify(title)} can't name a design's folder: ${unusable}`,
      hint: 'give the release another title, then re-run; nothing was written' });
  }
  const top = join(dir, 'seldon');
  // /cad-agile --brief takes the folder in single quotes and refuses one holding a quote
  if (top.includes("'")) {
    return refuse({ reason: 'design-path', detail: `${top} holds a single quote, which /cad-agile --brief refuses in a path`,
      hint: 'run it from a folder whose path has no single quote; nothing was written' });
  }
  // a link here could put the design anywhere
  const notFolder = (/** @type {string} */ folder) => { const st = lstatOf(folder); return st !== null && !st.isDirectory(); };
  const there = (/** @type {string} */ folder, /** @type {string} */ name) => lstatOf(join(folder, name)) !== null;
  const notAFolder = (/** @type {string} */ folder) => ({ reason: 'design-folder', detail: `${folder} is not a folder`, hint: 'move it aside, then re-run; nothing was written' });
  if (notFolder(top)) return refuse(notAFolder(top));
  if (!there(top, 'brief.md')) {
    // with no brief.md Seldon holds no design there, but a file it would write over may be someone's start
    if (DESIGN_FILES.some((name) => there(top, name))) {
      return refuse({ reason: 'design-started', detail: `${top} holds part of a design and no brief.md`,
        hint: 'finish it with /seldon, or move those files aside, then re-run; nothing was written' });
    }
    return emit({ ok: true, folder: top, slug, ...ids });
  }
  const named = join(top, slug);
  if (notFolder(named)) return refuse(notAFolder(named));
  if (lstatOf(named) !== null && readdirSync(named).length) {
    return refuse({ reason: 'design-there', detail: `${named} is already there and not empty, so that name is taken`,
      hint: there(named, 'brief.md') ? `start from it with /cad-agile --brief '${named}', or finish it with /seldon; nothing was written`
        : 'give the release another title, or move that folder aside, then re-run; nothing was written' });
  }
  emit({ ok: true, folder: named, slug, ...ids });
}

/** A trailing slash makes lstat follow a link, so it comes off before anything is judged. @param {string | undefined} given */
function planningDir(given) {
  return (given || '.planning').replace(/[/\\]+$/, '') || '/';
}

/** @param {string} path */
function statIsDir(path) {
  try { return statSync(path).isDirectory(); } catch { return false; }
}

const argv = process.argv.slice(2);
const arg = rowReader(argv, CONTRACTS['agile.mjs']);

try {
  if (argv[0] === 'next') next(planningDir(arg('next', '--dir')));
  else if (argv[0] === 'design-folder') designFolder(planningDir(arg('design-folder', '--dir')), arg('design-folder', '--title'));
  else if (argv[0] === 'check') check(planningDir(arg('check', '--dir')), arg('check', '--design'));
  // read first, so its own refusal names it even with --design missing
  else if (argv[0] === 'start') { const commitHere = arg('start', '--commit-here'); start(planningDir(arg('start', '--dir')), arg('start', '--design'), commitHere); }
  else if (argv[0] === 'stage-switch') stageSwitch(planningDir(arg('stage-switch', '--dir')));
  else emit({ ok: false, reason: 'usage', detail: 'subcommand: next [--dir <.planning>] | design-folder [--title <title>] [--dir <.planning>] | check|start --design <folder> [--commit-here <branch>, start only] [--dir <.planning>] | stage-switch [--dir <.planning>]' });
} catch (e) {
  emitCaught(e);
}
