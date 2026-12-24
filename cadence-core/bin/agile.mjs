#!/usr/bin/env node
// @ts-check
// agile.mjs - the agile path's own script: it says what a start would do, starts the path on a project (archiving an
// old-path project's files, or marking a new one), and stages the files a switch or a conversion moved
//
// Usage: agile.mjs check [--dir <.planning>]
//        agile.mjs start [--dir <.planning>]
//        agile.mjs stage-switch [--dir <.planning>]
//        agile.mjs convert [--dir <.planning>]
//        agile.mjs setup [--dir <.planning>] [--save-base]
//        agile.mjs step [--dir <.planning>]
//        agile.mjs epic add --payload <file> | epic show --id <epic ID> | epic close --id <epic ID>   [--dir <.planning>]
//        agile.mjs story add --payload <file> | story edit --id <story ID> [--payload <file>] [--plan-file <file>] | story show --id <story ID>
//            (story edit takes one or both; --plan-file is the plan's text, the planner's own file, so main never retypes it. It answers the fields it changed, not the record)
//        agile.mjs story move --id <story ID> --to <status> [--sprint <sprint number>]   (never --to done: only story result reaches done)
//        agile.mjs story result --id <story ID> --payload <file>   (the verifier's result for a story in review: the one call that moves a story to done)
//        agile.mjs story hold --id <story ID> --why <reason> | story hold --id <story ID> --why-file <file>   (the file carries a reason drawn from agent output; records on a ready story of an open sprint that it is held for the sprint's review; it stays ready)
//        agile.mjs story unhold --id <story ID>   (lifts a hold whose fix needed no split, such as a file story edit added to its files; empties held and changes nothing else)
//        agile.mjs story brief --id <story ID> --sprint <sprint number> --role <story|executor|verifier> [--out-dir <folder>] [--main-root <folder>]   (what that role reads for the story; written to --out-dir, which is outside the agile folder, or checked and not written)
//        agile.mjs story size --id <story ID> [--max-tasks <whole number>] [--max-bytes <whole number>]   (the story's plan tasks and declared bytes against the ceilings given; read-only)
//        agile.mjs story range --id <story ID> --first <commit> --last <commit> | story range --id <story ID> --start | story range --id <story ID> --last <commit> [--expect-first <commit>] [--expect-token <token>]   (each form also takes --repo <an ignored nested repository's directory>: the commits were made in that clone; a call without it answers `repos`, the clones the story's files reach)
//        agile.mjs story tree-check --id <story ID>   (read-only: the paths outside the planning folder that block the story's check, those not in the snapshot its move to in-progress took or changed since)
//        agile.mjs sprint add --payload <file> | sprint add-story --id <sprint number> --story <story ID> | sprint show --id <sprint number>
//        agile.mjs sprint move --id <sprint number> --to <state>
//        agile.mjs sprint fix-story --id <sprint number> --payload <file>   (D-39: one write for fix-inside: the payload is one story or a set {stories: [...]}; each is made ready and standalone, put last in a sprint in review or building in the set's order, and a sprint in review moved back to building; a story builds only on a done story or one in the sprint; a refusal writes nothing)
//        agile.mjs sprint outcome --id <sprint number> --to <accepted|sent-back>   (the review's outcome, written to the sprint's file; only an in-review sprint takes one, and accepted only once every story is done)
//        agile.mjs sprint ready [--set <story IDs, comma separated>]   (the ready stories in backlog order; with --set, the set's check; read-only)
//        agile.mjs sprint wave --id <sprint number>   (the stories the sprint builds now, or the unfinished ones a stopped run left, each saying whether it builds in the main tree, and each story left out with why; read-only)
//        agile.mjs sprint wave-prep --id <sprint number> --main-root <folder>   (the side-by-side conditions the code can test, then the moves, briefs, resolves and prompts: the build-wave workflow's args; side_by_side false names why and writes nothing)
//        agile.mjs sprint wave-settle --id <sprint number> [--pre <commit>] --stories <story IDs> --out-dir <folder>   (omit --pre to recover one unmerged story)
//        agile.mjs sprint wave-outside --id <sprint number> --story <story ID> --out-dir <folder>
//        agile.mjs sprint wave-check --id <sprint number> --story <story ID> --out-dir <folder> [--round 2]   (the verifier dispatch for one story, written to a prompt file; --round 2 is the check after a fix, whose result file is <story>-result-2.json)
//        agile.mjs sprint exec-prompt --id <sprint number> --story <story ID> --out-dir <folder>   (the executor dispatch for one story built in the main tree: brief, resolve and prompt, written to a prompt file)
//        agile.mjs sprint wave-state --id <sprint number> --stories <story IDs>   (each story's status, planned flag and hold from its record and the lines its result failed, what main routes on after either workflow; read-only)
//        agile.mjs sprint plan-prep --id <sprint number> --main-root <folder> --out-dir <folder> [--story <story ID> [--from plan|write|review]]   (the stories this run plans, side by side or one, each one's input and planner prompt: the plan-wave workflow's args)
//        agile.mjs sprint plan-step --id <sprint number> --story <story ID> --out-dir <folder> --step write|check|recheck|revise|fold|review|outside   (one step of a story's planning for the plan-wave workflow's clerk: the plan file into the record with its size and brief check, an agent's resolve and prompt file, or the plan review's fire and the planned mark)
//        agile.mjs sprint review --id <sprint number>   (what the sprint delivered: its done-when lines and each story's lines, checks and marks; read-only)
//        agile.mjs sprint retro --id <sprint number>   (the Evidence a retrospective would store, or once written the stored retrospective rendered; read-only)
//        agile.mjs sprint retro-write --id <sprint number> --payload <file>   (D-18: writes the retrospective and an item for each Change next line, in one journaled write; the Evidence is the script's, and a payload that holds it is refused)
//        agile.mjs sprint lessons --id <sprint number>   (the lessons of every other sprint's retrospective, each with its sprint and its position, from the stored copies; read-only)
//        agile.mjs sprint promote --id <sprint number> --lesson <position> --commit <commit> [--repo <directory>]   (D-14, D-15: writes a standing rule to .planning/agile/rules.json only when the lesson's link names a lesson in another sprint's retrospective and the commit is one of the sprint's stories' own commits; a refusal names which test failed)
//        agile.mjs sprint standing --id <sprint number>   (where the sprint's review stands, and for a sent-back sprint whose landing hasn't finished, the call that comes next; read-only)
//        agile.mjs sprint catch-up --id <sprint number>   (D-37: with HEAD on an accepted sprint's branch, brings the release branch in as a merge commit, the backlog combined by the script; files git can't merge stay for the user in an open merge, never the backlog)
//        agile.mjs sprint landing-suite --id <sprint number> [--retry]   (a recorded failure requires an explicit retry)
//        agile.mjs sprint landing-drop --id <sprint number>   (D-35: removes a started landing's branch and its working files and saves a moved sprint branch under another name. Refused once the landing's merge is made)
//        agile.mjs backlog show | backlog add --payload <file> | backlog move --id <entry> --to <top or position> | --before <entry> | --after <entry>
//        agile.mjs backlog cut --id <item ID> --payload <file> | backlog drop --id <item ID> | story split --id <story ID> --payload <file>
//        agile.mjs backlog edit --id <item ID> --payload <file>   (the item's done_when lines, and the copy in every open sprint with a story from that item)
//        agile.mjs epic intake --payload <file>   (saves an epic, and its new initiative when it has one, in the Cadence 7 database)
//        agile.mjs initiative list   (this project's open initiatives in the same database)
//        agile.mjs release gather   (the done stories of every sprint whose review has finished and no earlier release shipped, grouped by epic, with which requirement IDs ship and which are still open, and `unfinished`, the release written and not finished with the call that comes next (D-18); read-only)
//        agile.mjs release files --version <version>   (with git.release_files on in this repository's own config: sets the version, without its v, in .claude-plugin/plugin.json and package.json, whichever exist, and moves CHANGELOG.md's Unreleased entries under a dated heading, with HEAD on the release branch; answers every governed file that exists and the ones it changed. Off, it answers no files and writes nothing. Refused by name, with nothing written, for a manifest with no version, an Unreleased section with no entries, or a file holding a change no commit has)
//        agile.mjs release write --version <version>   (D-11: writes releases/<version>/release.json from the stories the gather lists, with HEAD on the release branch; a version that is no tag-safe name, or is already a tag or a releases/ folder, is refused by name; refused too while a release is unfinished, except that release's own re-cut before its merge)
//        agile.mjs release notes --version <version>   (the stored record of that release and its notes rendered from it, the title first; read-only, and no copy of the notes is written)
//        agile.mjs release merge --version <version>   (D-16, D-18: with HEAD on main, merges the release's commit, the one its record was committed in, into main as a merge commit naming the version; run again it merges nothing, and it checks out nothing)
//        agile.mjs release tag --version <version>   (D-17: an annotated tag named the version on the release's merge commit on main, the rendered notes its message; never moved, and a tag that is not the release's is refused)
//        agile.mjs release close --version <version>   (with HEAD off it, deletes the tagged release's branch on its remote and here, only while the tag holds it, and clears both release names; every release gets a branch of its own)
//
// one JSON object on stdout; a refusal names the next step
// a start does one of four things (action): `switch` an old-path project, `finish` a switch stopped partway, `mark` a
// project that has nothing of the old path's, or `already` when the project is on this path and nothing is left to do
// a switch is judged, moved and marked under its own lock, so a second start waits its turn
// convert makes a project the 4.5.x agile path made (layout 2) a new-path one, once: its open release becomes one epic, its unfinished stories, and its unfinished epics not yet cut into stories, become backlog items, and its finished work goes to an archive inside agile/
// it is judged, listed, moved and marked under its own lock, the marker last, and a run stopped partway is finished by the next; check and start refuse such a project and never convert it
// Setup reads the unanswered questions before the switch and saves the detected base only with --save-base.
// step names the next step /cad-next takes and writes nothing; while a setup question is open it refuses and points to /cad-agile
// Story brief writes the selected agent's input and reports its path and size.
// Story size compares task count and declared bytes with the supplied ceilings.
// Sprint wave lists unfinished work or selects ready stories with disjoint files and satisfied dependencies.
// sprint review is D-16's one read of what a sprint delivered, in any state: its done-when lines as its file holds them, and each story with what it delivers, each acceptance line with its ruling and what its check showed, and its held and no-commit marks; it writes nothing and reads no config
// sprint ready lists the ready stories sprint planning shows, in backlog order, and writes nothing; given --set it checks that set against the two pick rules instead
// sprint retro is the retrospective's read (D-22): the Evidence a write would store now, from the readers the review uses and the run record, or once retro.json is there that file as stored and rendered; it writes nothing and reads no config
// sprint retro-write is its one write (D-18): retro.json and a rough item for each Change next line go down together under the agile lock, once, for a sprint whose review has finished by the rule `step` answers from
// sprint lessons is D-14's read of what earlier retrospectives said to change: each other sprint's Change next lines from its stored retro.json, one that doesn't read named as unreadable; it writes nothing and reads no git
// sprint promote is the standing rule's one write (D-14, D-15): the two tests are made inside the agile lock before rules.json is written, the git reads handed over from here; rules.json is never PROJECT.md (D-12)
// sprint standing is D-26's read of a review that an outcome started: no outcome yet, accepted and not merged, sent back and not landed, or finished, by the same rule `step` answers from; it names the next landing call and never makes it, and writes nothing
// release gather is D-13's read of what a release would ship: the stories of the sprints `reviewStanding` answers finished for, less those an earlier release's record lists; it writes nothing and reads no config
// release write is the release's one write (D-11, D-16, D-18): the record holds the stories the gather lists inside the same agile lock, and cut_at, the release branch's commit; the model gives the version and nothing else
// release notes renders from releases/<version>/release.json alone, the way sprint retro renders retro.json: no story, epic or sprint file is read, so a past release's notes stay what they were
// release merge, tag and close are three calls so a run stopped between two is finished by the next one, which makes only the calls that are left (D-18); the release's commit is pinned where its record was committed (or its cut_at, with commit_docs off), never the release branch's commit now
// the epic, story, sprint and backlog calls read and write the JSON records through lib/agile-records.mjs, and refuse before anything is
// read or written on a project that isn't on the agile path, so a record call never makes an agile/ folder
'use strict';

import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { lstatSync, readFileSync, readdirSync, realpathSync, statSync } from 'node:fs';
import { basename, dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { OLD_PATH_ARCHIVED, tagSafeVersion, agileDeclinedFile, agileDir, agileFiledFile, backlogFile, closingVersion, convertArchive, epicFile, epicsDir, landingFile, landingGlob, landingOutFile, landingOutGlob, oldPathArchive, projectFile, releaseRecord, releasesDir, requirementsFile, sprintFile, storyRecord, storyRecordsDir, switchListFile, validEpicId, validItemId, validSprintNumber, validStoryId } from './lib/agile-paths.mjs';
import { closeFiles, finishConverted, runConversion } from './lib/agile-convert.mjs';
import { COPIED, hasHighest, readCarry, unruledItem } from './lib/agile-carry.mjs';
import { addItem, captureItem } from './lib/agile-backlog.mjs';
import { nextStep, reviewStanding, sprintStanding } from './lib/agile-step.mjs';
import { readSprintReview } from './lib/agile-review.mjs';
import { blockingFinding, committedDiffs } from './lib/agile-read.mjs';
import { sprintLessons, sprintRetro } from './lib/agile-retro.mjs';
import { promoteLesson, writeRetro } from './lib/agile-retro-write.mjs';
import { releaseGather, releaseNotes } from './lib/agile-release.mjs';
import { releaseFiles } from './lib/agile-release-files.mjs';
import { closeRelease, mergeRelease, tagRelease, writeRelease } from './lib/agile-release-write.mjs';
import { sprintWave } from './lib/agile-wave.mjs';
import { execPrompt, waveCheck, waveOutside, wavePrep, waveSettle, waveState } from './lib/agile-wave-run.mjs';
import { PLAN_FROM, PLAN_STEPS, planPrep, planStep } from './lib/agile-plan-run.mjs';
import { nestedRepoOf } from './lib/nested-repos.mjs';
import { planMainTree } from './lib/planning-files.mjs';
import { STORY_ROLES, composeStoryInput } from './lib/agile-brief.mjs';
import { storyPlanSize } from './lib/agile-plan-size.mjs';
import { requireInt } from './lib/require-int.mjs';
import { resolveTextFlag } from './lib/text-flag-file.mjs';
import { byCodeUnit, isPlainObject } from './lib/text-util.mjs';
import { checkSet, parseSet, readyListing } from './lib/agile-ready.mjs';
import { releaseLayers, setReleaseBranch, appliedOutside, changedByBoth, changedOnlyUnder, changedPaths, changedSince, checkRepo, commitsPast, copiesAt, dirtyTracked, ensureReleaseBranch, branchHolds, branchRemote, commitHolds, deleteBranchAt, deleteLocalBranch, deleteRemoteBranch, hasCommit, dropLandingBranch, sprintChanges, headCommit, historyRanks, sprintReviewsAt, ignoreLandingFiles, landedCopies, makeBranch, makeFixBranch, makeTag, mergeBaseOf, mergeInto, newestChange, onLandingBranch, pickOnto, rangeLine, rangeSubjects, readBranch, readCommit, readFileAt, readMain, readRange, readRemoteBranch, readTag, readTagState, releaseStanding, runSuite, settledOnto, unsavedAt, untrackedOutside, dirtyOutside, commonGitDir } from './lib/agile-git.mjs';
import { readCurrentBranch } from './lib/git-head.mjs';
import { isQueueName } from './lib/deferred-queue.mjs';
import { RELEASE_PREFIX, answeredReleaseBranch, openQuestions, releaseVersionOf, releaseVersionOk, setupFiles, setupRecords, unusableReleaseBranch } from './lib/agile-setup.mjs';
import { mergeLayers, projectNames } from './lib/config-merge.mjs';
import { saveProjectSettings } from './lib/project-section.mjs';
import { convertFor } from './lib/config-convert.mjs';
import { isBranchName } from './lib/config-value.mjs';
import { readBacklogOrSeed, underAgileLock, writeTogether, addBacklogItem, dropBacklogItem, editBacklogItem, addStoryToSprint, makeFixStory, buildOrder, carryBlocked, carryFiles, carryReserved, carryUnwritable, combineCopies, copyBranchOf, copyOf, copyRead, copyStoryOf, followRenumbering, recordSprintBranch, recordSprintOutcome, closeEpic, cutBacklogItem, dropLanding, editStory, holdStory, unholdStory, makeEpic, makeSprint, makeStory, moveBacklogEntry, moveSprint, moveStory, putBackStory, readEpic, readSprint, readStory, recordKind, recordStoryRange, recordStoryResult, sentBackRefusal, sendBackRefusal, showBacklog, showStory, splitBacklogStory, storiesGoingBack, updateLanding } from './lib/agile-records.mjs';
import { CONTRACTS, rowReader, subcommandKey } from './lib/arg-contract.mjs';
import { boundedRun } from './lib/bounded-run.mjs';
import { resolveProtectedBranches } from './lib/protected-branches.mjs';
import { READS_FILE, ROTATED_READS_FILE, ROTATED_TRACE_FILE, TRACE_FILE } from './lib/trace.mjs';
import { signingProblem } from './lib/git-signing.mjs';
import { atomicWrite, ensureRecordsIgnore, makeDir, movePath, recordsPath, unlinkFile, withPlanningFileLock, writeFileNew } from './lib/planning-store.mjs';
import { convertingRefusal, fromRoot, invalidHint, missingRelease, onAgilePath } from './lib/project-homes.mjs';
import { REBUILDABLE, emptyState, markAgile, readState, recordsReady, statePath } from './lib/project-state.mjs';
import { emit, emitCaught } from './lib/seam-io.mjs';

/** @typedef {{reason: string, detail: string, hint: string, issues?: unknown[], files?: string[], output_file?: string}} Refusal */

/** The identity and signing calls are local reads, so this only guards a wedged filesystem. */
const CHILD_TIMEOUT_MS = 10000;

/** @param {string} path @returns {import('node:fs').Stats | null} */
function lstatOf(path) {
  try { return lstatSync(path); } catch { return null; }
}

/** @param {Refusal} r */
function refuse(r) {
  emit({ ok: false, reason: r.reason, detail: r.detail, ...(r.issues ? { issues: r.issues } : {}), ...(r.files ? { files: r.files } : {}), ...(r.output_file ? { output_file: r.output_file } : {}), hint: r.hint });
}

/** @param {string} dir @returns {Refusal} */
function unmarked(dir) {
  return { reason: 'unmarked', detail: `${agileDir(dir)} is there but ${statePath(dir)} does not say the project is on the agile path`,
    hint: 'put the state file back from git or your backup, or move that folder aside, then re-run; nothing was written' };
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
 * Why the records folder can't be used, or null. The state was read through it, and a folder that is a link or a file
 * would carry what the old path keeps there out of the planning folder.
 * @param {string} dir @returns {{detail: string, hint: string} | null}
 */
function recordsProblem(dir) {
  const records = recordsReady(dir);
  if (records.ok === false && (records.reason === 'symlinked-records' || records.reason === 'ENOTDIR')) {
    return { detail: `${join(dir, 'records')} is not a real folder (${records.reason}), so what the old path keeps there can't be moved`,
      hint: 'put the records folder back as a real folder, then re-run' };
  }
  return null;
}

/**
 * Whether an old-path project may be moved to this path: nothing may be in the way of the move. Unfinished work never stops it, since
 * the copy carries that into the backlog. Null means the move is safe.
 * @param {string} dir @returns {Refusal | null}
 */
function movable(dir) {
  const blocked = (/** @type {string} */ detail, /** @type {string} */ hint) => ({ reason: 'old-path', detail, hint: `${hint}; nothing was written` });
  // before the marker a switch writes only its list and the old state's copy, so an archive holding anything else isn't one of ours
  if (lstatOf(oldPathArchive(dir)) !== null && !(lstatOf(switchListFile(dir)) !== null && onlyStateCopy(oldPathArchive(dir)))) {
    return blocked(`${oldPathArchive(dir)} is already there, and the switch puts the old path's files in that folder`, 'move that folder aside, then re-run');
  }
  const bad = recordsProblem(dir);
  if (bad !== null) return blocked(bad.detail, bad.hint);
  return null;
}

/** The run and read records' names; a rotation's claim and temps start with them. */
const LOGS = [TRACE_FILE, ROTATED_TRACE_FILE, READS_FILE, ROTATED_READS_FILE];

/** Top-level review files that /cad-agile includes in the project archive. */
const FIRE_FILES = ['REVIEW-', 'ADJUDICATION-', 'DEFERRED-'];

// A switch leaves any map written by an older version in place.
const KEPT_RECORDS = ['codemap'];

/** Is that name at the top of the planning folder the old path's own? A lock goes with the file it locks. A backslash is never in one, and win32's join reads it as a separator. @param {string} name */
function oldPathName(name) {
  if (name.includes('\\')) return false;
  const base = name.endsWith('.lock') ? name.slice(0, -'.lock'.length) : name;
  return OLD_PATH_ARCHIVED.includes(base) || base.startsWith('_archive-') || FIRE_FILES.some((p) => base.startsWith(p)) || logName(base);
}

/**
 * The list a stopped switch left, read as a record another run wrote: each line has to be a top-level name of the old
 * path's or one entry under records/. `missing` when it's gone, which another start finishing the move does.
 * @param {string} dir @returns {{value: string[]} | {missing: true} | {refusal: Refusal}}
 */
function heldList(dir) {
  const file = switchListFile(dir);
  const bad = (/** @type {string} */ why) => ({ refusal: { reason: 'switch-list', detail: `${file} ${why}, so what the stopped move still has to move isn't known`,
    hint: `put it back from your backup, or finish the move by hand into ${oldPathArchive(dir)} and remove it, then re-run; nothing was moved` } });
  const st = lstatOf(file);
  if (st === null) return { missing: true };
  if (!st.isFile()) return bad('is not a plain file');
  /** @type {string} */
  let text;
  // a start finishing the move can drop the list between that lstat and this read
  try { text = readFileSync(file, 'utf8'); } catch (e) { if (/** @type {any} */ (e).code === 'ENOENT') return { missing: true }; throw e; }
  const lines = text.split('\n').filter((l) => l !== '');
  const own = [basename(oldPathArchive(dir)), basename(switchListFile(dir))];
  const named = (/** @type {string} */ rel) => {
    const parts = rel.split('/');
    if (parts.length === 1) return oldPathName(rel) && !own.includes(rel);
    const [home, name] = parts;
    if (parts.length !== 2 || name === '' || name === '.' || name === '..' || name.includes('\\')) return false;
    return home === 'records' && !KEPT_RECORDS.includes(name);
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
 * The text of each old file a switch copies, from the top of the planning folder or, once moved, the archive; null for one in neither.
 * The old path or a hand wrote each, so one that is a folder or can't be read is refused by name. A link is never followed, since what it names may
 * be outside the planning folder and this copy goes into git: it carries nothing, and the archive keeps it as it is.
 * @param {string} dir @returns {{value: Record<string, string | null>} | {refusal: Refusal}}
 */
function oldFiles(dir) {
  /** @type {Record<string, string | null>} */
  const value = {};
  for (const rel of COPIED) {
    const file = [join(dir, rel), join(oldPathArchive(dir), rel)].find((f) => lstatOf(f) !== null);
    if (file === undefined) { value[rel] = null; continue; }
    const no = (/** @type {string} */ why) => ({ refusal: { reason: 'old-path', detail: `${file} ${why}, so the open work it holds can't be carried`,
      hint: 'put it back as a plain, readable file from git or your backup, or remove it, then re-run; nothing was written' } });
    const st = lstatOf(file);
    if (st?.isSymbolicLink()) { value[rel] = null; continue; }
    if (!st?.isFile()) return no('is not a plain file');
    try { value[rel] = readFileSync(file, 'utf8'); } catch (e) { return no(`can't be read (${/** @type {any} */ (e).code ?? e})`); }
  }
  return { value };
}

/**
 * The review findings nobody ruled on, as the paths their files have inside `base`: a queued file with no ruling beside it.
 * @param {string} base the planning folder, or the archive once the files are in it @returns {string[]}
 */
function unruledFiles(base) {
  return ['phases', join('records', 'deferred')].flatMap((top) => {
    if (!lstatOf(join(base, top))?.isDirectory()) return [];
    const names = /** @type {string[]} */ (readdirSync(join(base, top), { recursive: true }));
    return names.filter((n) => isQueueName(basename(n)) && !names.includes(join(dirname(n), basename(n).replace('DEFERRED-', 'ADJUDICATION-'))))
      .map((n) => join(top, n).split(sep).join('/'));
  }).sort(byCodeUnit);
}

/** The files the copy writes in the agile folder: its requirements, project file, two ledgers and backlog. @param {string} dir */
function copyTargets(dir) {
  const agile = agileDir(dir);
  return [requirementsFile(agile), projectFile(agile), agileFiledFile(agile), agileDeclinedFile(agile), backlogFile(agile)];
}

/** What a switch that hasn't started finds already where its copy writes, or null. A finish never asks: what a stopped copy wrote is its own. @param {string} dir @returns {Refusal | null} */
function targetsInWay(dir) {
  const there = copyTargets(dir).filter((f) => lstatOf(f) !== null);
  if (!there.length) return null;
  return { reason: 'old-path', detail: `${there.join(', ')} ${there.length === 1 ? 'is' : 'are'} already there, and the switch copies the old path's open work into ${there.length === 1 ? 'that file' : 'those files'}`,
    hint: `move ${there.length === 1 ? 'it' : 'them'} out of ${agileDir(dir)}, then re-run; nothing was written` };
}

/**
 * What a switch copies, one line for each old file that carries something, in COPIED's order, then the findings nobody ruled on: the old file and what it becomes.
 * @param {string} dir @param {ReturnType<typeof readCarry>} c @param {string[]} unruled @returns {string[]}
 */
function copyLines(dir, c, unruled) {
  const at = (/** @type {string} */ f) => relative(dir, f).split(sep).join('/');
  const count = (/** @type {number} */ n, /** @type {string} */ one, /** @type {string} */ many) => `${n} ${n === 1 ? one : many}`;
  const lines = [];
  if (c.project !== null) lines.push(`PROJECT.md: its sections are copied to ${at(projectFile(agileDir(dir)))}`);
  if (c.open.length || c.highest.length) {
    lines.push(`REQUIREMENTS.md: ${count(c.open.length, 'open requirement', 'open requirements')}${c.highest.length ? `, highest IDs ${c.highest.join(', ')},` : ''} carried to ${at(requirementsFile(agileDir(dir)))}`);
  }
  if (c.phases.length) lines.push(`ROADMAP.md: ${count(c.phases.length, 'unfinished phase', 'unfinished phases')}, added to ${at(backlogFile(agileDir(dir)))}`);
  if (c.captures.length) lines.push(`CAPTURE.md: ${count(c.captures.length, 'item', 'items')}, added to ${at(backlogFile(agileDir(dir)))}`);
  if (c.declined !== null) lines.push(`records/DECLINED.md: copied to ${at(agileDeclinedFile(agileDir(dir)))}`);
  if (c.filed !== null) lines.push(`records/FILED.md: copied to ${at(agileFiledFile(agileDir(dir)))}`);
  if (unruled.length) lines.push(`Review findings with no ruling: ${count(unruled.length, 'file', 'files')}, added to ${at(backlogFile(agileDir(dir)))} as one item`);
  return lines;
}

/**
 * What moving this old-path project to the agile path does, by path under the planning folder: what it archives into
 * the old path's archive and what it leaves. A name the old path doesn't write stays, so the user's own files are never swept up.
 * @param {string} dir @returns {{archive: string[], leave: string[]}}
 */
function switchPlan(dir) {
  const archive = [];
  const leave = [];
  const own = [basename(oldPathArchive(dir)), basename(switchListFile(dir)), `${basename(switchListFile(dir))}.lock`];
  for (const name of readdirSync(dir).sort()) {
    if (name === 'records' && lstatOf(join(dir, name))?.isDirectory()) {
      for (const inner of readdirSync(join(dir, name)).sort()) (KEPT_RECORDS.includes(inner) || inner.includes('\\') ? leave : archive).push(`records/${inner}`);
    } else if (!own.includes(name)) {
      (oldPathName(name) ? archive : leave).push(name);
    }
  }
  return { archive, leave };
}

/** @typedef {{action: 'mark' | 'already'} | {action: 'switch', archive: string[], leave: string[], copy: string[]} | {action: 'finish', archive: string[]}} Plan */

/**
 * What a start would do here, judged from disk, or why it can't. Nothing is written.
 * @param {string} dir @returns {Plan | {refusal: Refusal}}
 */
function judge(dir) {
  const no = (/** @type {Refusal} */ refusal) => ({ refusal });
  const st = lstatOf(dir);
  if (st === null) return { action: 'mark' };
  if (!st.isDirectory()) {
    return no({ reason: 'planning-dir', detail: `${dir} is not a real folder`,
      hint: 'move it aside, or point --dir at the real planning folder, then re-run; nothing was written' });
  }
  // a project 4.5.1's agile path made is converted, never marked or moved
  const converting = convertingRefusal(dir);
  if (converting !== null) return no({ reason: 'agile-needs-converting', ...converting });
  const state = readState(dir);
  const marked = state.kind === 'invalid' && state.reason === 'agile-path';
  const agile = lstatOf(agileDir(dir));
  // the agile folder is written into, so a link or a file there would carry those writes elsewhere
  if (agile !== null && (agile.isSymbolicLink() || !agile.isDirectory())) {
    return no({ reason: 'agile-dir', detail: `${agileDir(dir)} is not a real folder`,
      hint: 'move it aside, then re-run; nothing was written' });
  }
  if (marked) {
    const bad = recordsProblem(dir);
    if (bad !== null) return no({ reason: 'records-dir', detail: bad.detail, hint: `${bad.hint}; nothing was written` });
    // the marker goes down before the old files move, so a marked project still holding the list is a move stopped partway
    const held = heldList(dir);
    if ('refusal' in held) return held;
    if ('missing' in held) return { action: 'already' };
    // the copy is made after the moves, but an old file it can't read is refused before any of them
    const files = oldFiles(dir);
    return 'refusal' in files ? files : { action: 'finish', archive: held.value };
  }
  if (state.kind === 'invalid') {
    // a marker too damaged to read is still this path's, and the old path's hint for one rebuilds it as an old-path state
    if (agile !== null && REBUILDABLE.includes(state.reason)) return no(unmarked(dir));
    return no({ reason: 'old-path', detail: `${statePath(dir)}: ${state.reason} - ${state.detail}`, hint: invalidHint(state.reason) });
  }
  /** @type {string[]} */
  let old;
  try { old = readdirSync(dir).filter(oldPathName).sort(); } catch (e) {
    return no({ reason: 'old-path', detail: `${dir} can't be read: ${/** @type {any} */ (e).message ?? e}`,
      hint: 'make it readable, then re-run; nothing was written' });
  }
  if (state.kind === 'valid' && !emptyState(state.state)) old.push(statePath(dir));
  if (!old.length) return agile === null ? { action: 'mark' } : no(unmarked(dir));
  const why = movable(dir);
  if (why !== null) return no(why);
  const files = oldFiles(dir);
  if ('refusal' in files) return files;
  const inWay = targetsInWay(dir);
  if (inWay !== null) return no(inWay);
  try { return { action: 'switch', ...switchPlan(dir), copy: copyLines(dir, readCarry(files.value), unruledFiles(dir)) }; } catch (e) {
    return no({ reason: 'old-path', detail: `a folder moving this project has to list can't be read: ${/** @type {any} */ (e).message ?? e}`,
      hint: 'make it readable, then re-run; nothing was written' });
  }
}

/** What a refused marker write says. @param {{reason: string, detail: string}} mark @param {string} dir @returns {Refusal} */
function markRefusal(mark, dir) {
  return { reason: mark.reason, detail: `${statePath(dir)}: ${mark.detail}`,
    hint: mark.reason === 'state-locked'
      ? 'another command is writing the state file, or one was killed doing it - re-run in two minutes; nothing was moved'
      : 'fix the cause the detail names, then re-run; nothing was moved' };
}

/**
 * Move the old path's files into the archive, with the switch's lock held: the list first, then the marker takes the old
 * state's place with its copy in the archive, then each listed path goes in. A stopped switch (`finish`) already has its
 * marker and list, so it moves what is left. The listed paths or a refusal come back.
 * @param {string} dir @param {{action: 'switch' | 'finish', archive: string[]}} plan @returns {{archive: string[]} | {refusal: Refusal}}
 */
function moveLocked(dir, plan) {
  const archive = oldPathArchive(dir);
  const marked = plan.action === 'finish';
  const paths = plan.archive;
  // a link or a file where the archive's folders go would carry the old files out of .planning
  for (const f of [archive, join(archive, 'records')]) {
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
  if (mark.ok === false) return { refusal: markRefusal(mark, dir) };
  for (const rel of paths) {
    const from = join(dir, rel);
    const to = join(archive, rel);
    if (rel === 'records/state.json' || lstatOf(from) === null || lstatOf(to) !== null) continue;
    makeDir(dirname(to));
    movePath(from, to);
  }
  return { archive: paths };
}

/**
 * Copy the open work of the old files, read from the archive, into the agile folder, once (D-21): one journaled write under the agile lock, and the
 * sign it was made is the highest-numbers heading in agile/REQUIREMENTS.md, one of that journal's own writes, so a stop can't part the two. A journal
 * a stopped run left is replayed by the lock before the sign is read. The archived files are never touched. The lines come back whether this run or an earlier one made the copy.
 * @param {string} dir @returns {{lines: string[]} | {refusal: Refusal}}
 */
function copyLocked(dir) {
  const files = oldFiles(dir);
  if ('refusal' in files) return files;
  const carry = readCarry(files.value);
  const unruled = unruledFiles(oldPathArchive(dir));
  const left = unruledItem(unruled.map((f) => `${basename(resolve(dir))}/${basename(oldPathArchive(dir))}/${f}`));
  // the work under way first, then the findings on it, then the ideas parked for later
  const items = [...carry.phases, ...(left === null ? [] : [left]), ...carry.captures.map((c) => ({ ...captureItem(c), done_when: [] }))];
  const agile = agileDir(dir);
  const refusal = (/** @type {string} */ detail) => ({ refusal: { reason: 'switch-copy', detail,
    hint: 'fix what that says, then re-run, which finishes the switch; the old files are in the archive and none was changed' } });
  const made = underAgileLock(agile, () => {
    const sign = requirementsFile(agile);
    const st = lstatOf(sign);
    if (st !== null && !st.isFile()) return { ok: /** @type {const} */ (false), reason: 'switch-copy', detail: `${sign} is not a plain file, so the copy can't tell whether it was made` };
    if (st !== null && hasHighest(readFileSync(sign, 'utf8'))) return null;
    const writes = [];
    if (items.length) {
      const had = readBacklogOrSeed(agile);
      if (had.ok === false) return had;
      let backlog = had.backlog;
      for (const item of items) {
        const added = addItem(backlog, { ...item, epic: '' });
        if ('reason' in added) return added;
        backlog = added.backlog;
      }
      writes.push({ path: backlogFile(agile), text: `${JSON.stringify(backlog, null, 2)}\n` });
    }
    if (carry.project !== null) writes.push({ path: projectFile(agile), text: carry.project });
    if (carry.filed !== null) writes.push({ path: agileFiledFile(agile), text: carry.filed });
    if (carry.declined !== null) writes.push({ path: agileDeclinedFile(agile), text: carry.declined });
    // last, so the sign is never there without the rest
    writes.push({ path: requirementsFile(agile), text: carry.requirements });
    // the journal above was replayed before the sign was read, so no sign means no copy ever wrote here: a whole-file write over what stands would lose it
    const there = writes.map((w) => w.path).filter((f) => f !== backlogFile(agile) && lstatOf(f) !== null);
    if (there.length) {
      return { ok: /** @type {const} */ (false), reason: 'switch-copy', detail: `${there.join(', ')} ${there.length === 1 ? 'is' : 'are'} already there and not from this copy, and the copy would replace ${there.length === 1 ? 'it' : 'them'}; move ${there.length === 1 ? 'it' : 'them'} out of ${agile} first` };
    }
    const wrote = writeTogether(agile, writes);
    return 'ok' in wrote && wrote.ok === true ? null : wrote;
  });
  return made === null ? { lines: copyLines(dir, carry, unruled) } : refusal(made.detail);
}

/** Remove the switch's list, which another start finishing the same move may have done first. @param {string} dir */
function dropList(dir) {
  try { unlinkFile(switchListFile(dir)); } catch (e) { if (/** @type {any} */ (e).code !== 'ENOENT') throw e; }
}

/**
 * Stage a switch or a conversion for its commit: the archive's copy of every file git tracks at the old place, unless git ignores it there.
 * What git didn't track stays untracked, a log ignored only by an anchored line included. Only git's index is written, so a run stopped before
 * the commit stages the same again, and once it's committed git tracks nothing at the old places and this stages nothing. The files the copy of a
 * switch wrote under agile/, or the epic, backlog and requirements file a conversion wrote there, go in the same commit, until HEAD holds
 * agile/REQUIREMENTS.md as that copy or conversion wrote it.
 * @param {string} dir
 */
function stageSwitch(dir) {
  const root = dirname(resolve(dir));
  const planning = fromRoot(root, resolve(dir));
  const archive = fromRoot(root, oldPathArchive(resolve(dir)));
  const agile = agileDir(resolve(dir));
  // where a moved file sat and where it went: the old path's files into its archive, a 4.5.x project's into the conversion's
  const convertTo = fromRoot(root, convertArchive(agile));
  const homes = [[planning, archive], [fromRoot(root, agile), convertTo]];
  // the names come from the repository, so a `*` in one is a name, never a pattern that sweeps up its neighbours
  const git = (/** @type {string[]} */ args) => boundedRun('git', ['--literal-pathspecs', ...args], { cwd: root, timeout: CHILD_TIMEOUT_MS });
  const failed = (/** @type {string} */ what) => refuse({ reason: 'git-failed', detail: `git couldn't ${what}`,
    hint: 'run it at the top of the project, inside its repository, then re-run' });
  const listed = git(['ls-files', '-z', '--', planning]);
  if (!listed.ok) return failed(`list what it tracks under ${planning}`);
  // moved means gone from where git tracks it, so a file the user writes later under an archived name is theirs; the
  // marker and the new ignore file take their old places, so those two copies count until HEAD holds them
  // a close under way takes the requirements file into its folder, and the conversion writes a new one in its place
  const rewritten = [statePath(resolve(dir)), recordsPath(resolve(dir), '.gitignore'), requirementsFile(agile)].map((f) => fromRoot(root, f));
  const committed = new Set(git(['ls-tree', '-r', '-z', '--name-only', 'HEAD', '--', ...homes.map(([, to]) => to)]).stdout.split('\0'));
  const tracked = new Set(listed.stdout.split('\0'));
  const base45 = fromRoot(root, agile);
  // git's paths here are root-relative with `/`, so they take the folder's name from agile-paths, never a join
  const releases = basename(releasesDir(agile));
  // only a version with nothing tracked at its own old place can be the close that was under way; a closed release's untracked file is never that close's copy
  const closed = (() => { try { return readdirSync(releasesDir(convertArchive(agile))).filter((n) => !n.startsWith('.') && ![...tracked].some((p) => p.startsWith(`${base45}/${releases}/${n}/`))); } catch { return []; } })();
  // where a conversion put a file: a close under way takes epics/, REQUIREMENTS.md and release.md into releases/<version>/ before that folder is archived
  const copiesOf = (/** @type {string} */ base, /** @type {string} */ to, /** @type {string} */ rel) => {
    if (base !== base45) return [{ copy: `${to}/${rel}`, twin: false }];
    const parts = rel.split('/');
    const closing = parts[0] === releases && parts.length > 2 ? closingVersion(parts[1]) : null;
    if (closing !== null) return [{ copy: `${to}/${releases}/${closing}/${parts.slice(2).join('/')}`, twin: false }];
    // a closed release's own file at the same name has its own old place, and that's not this one's copy unless it holds the very bytes git tracks here
    return closeFiles(agile).includes(parts[0])
      ? [{ copy: `${to}/${rel}`, twin: false }, ...closed.map((v) => ({ copy: `${to}/${releases}/${v}/${rel}`, twin: true }))] : [{ copy: `${to}/${rel}`, twin: false }];
  };
  /** @type {Map<string, string> | null} */
  let blobs = null;
  // a moved file keeps its bytes, so a copy is the old place's only when git's blob for the old place is the blob of the copy
  const sameBytes = (/** @type {string} */ old, /** @type {string} */ copy) => {
    blobs ??= new Map(git(['ls-files', '-s', '-z', '--', base45]).stdout.split('\0').flatMap((l) => {
      const m = /^\d+ (\S+) \d\t(.*)$/s.exec(l);
      return m ? [/** @type {[string, string]} */ ([m[2], m[1]])] : [];
    }));
    const id = blobs.get(old);
    if (id === undefined || !lstatOf(join(root, copy))?.isFile()) return false;
    const bytes = readFileSync(join(root, copy));
    return createHash(id.length === 64 ? 'sha256' : 'sha1').update(`blob ${bytes.length}\0`).update(bytes).digest('hex') === id;
  };
  const moved = homes.flatMap(([base, to]) => listed.stdout.split('\0').filter((p) => p.startsWith(`${base}/`) && !p.startsWith(`${archive}/`) && !p.startsWith(`${to}/`))
    .flatMap((old) => copiesOf(base, to, old.slice(base.length + 1)).map(({ copy, twin }) => ({ old, base, copy, twin }))))
    .filter(({ old, copy, twin }) => (lstatOf(join(root, copy))?.isFile() || lstatOf(join(root, copy))?.isSymbolicLink())
      && (rewritten.includes(old) ? !committed.has(copy) : lstatOf(join(root, old)) === null) && (!twin || sameBytes(old, copy)));
  // the copy's files: while HEAD holds no agile/REQUIREMENTS.md, which every copy writes, the switch's commit has yet to take them
  const targets = copyTargets(resolve(dir)).map((f) => fromRoot(root, f));
  const inHead = new Set(git(['ls-tree', '-r', '-z', '--name-only', 'HEAD', '--', ...targets]).stdout.split('\0'));
  // the conversion's own archive says a conversion ran, even where the 4.5.0 switch that made the project left its archive too
  const switched = lstatOf(oldPathArchive(resolve(dir))) !== null && lstatOf(convertArchive(agile)) === null;
  const copied = !switched || inHead.has(fromRoot(root, requirementsFile(agile)))
    ? [] : targets.filter((p) => lstatOf(join(root, p))?.isFile() && !inHead.has(p));
  const written = switched ? [] : conversionWrites(root, resolve(dir), git);
  const records = setupRecords(dir, readConfig(dir).config, [...copied, ...written].map((p) => join(root, p)), moved.map((m) => m.copy));
  if (!records.commit) return emit({ ok: true, ...records, paths: [], staged: 0 });
  if (!moved.length && !copied.length && !written.length) return emit({ ok: true, staged: 0, paths: [] });
  const wanted = [...new Set([...moved.map((m) => m.copy), ...copied, ...written])];
  const ignored = new Set(records.ignored);
  const add = wanted.filter((p) => !ignored.has(p));
  const into = homes.filter(([base]) => moved.some((m) => m.base === base)).map(([, to]) => to);
  for (let i = 0; i < add.length; i += 200) {
    if (!git(['add', '--', ...add.slice(i, i + 200)]).ok) return failed(`stage the copies under ${into.length ? into.join(' and ') : planning}`);
  }
  // records/ keeps what a switch leaves, so it's named by the entry that moved
  const top = (/** @type {{old: string, base: string}} */ m) => {
    const parts = m.old.slice(m.base.length + 1).split('/');
    return `${m.base}/${parts.slice(0, m.base === planning && parts[0] === 'records' && parts.length > 1 ? 2 : 1).join('/')}`;
  };
  // code-unit order, so the list doesn't shift with the machine's locale
  const paths = [...new Set(moved.map(top))].sort(byCodeUnit);
  for (const [base, to] of homes) if (moved.some((m) => m.base === base && add.includes(m.copy))) paths.push(to);
  paths.push(...[...copied, ...written].filter((p) => add.includes(p)).sort(byCodeUnit));
  emit({ ok: true, staged: add.length, paths: [...new Set(paths)] });
}

/**
 * What a conversion wrote under agile/ that its commit has yet to take: the requirements file, the backlog and each epic, while the project is on
 * the agile path and HEAD holds no agile/REQUIREMENTS.md with the highest-numbers heading a conversion writes. None otherwise.
 * @param {string} root @param {string} dir @param {(args: string[]) => {ok: boolean, stdout: string}} git @returns {string[]}
 */
function conversionWrites(root, dir, git) {
  const agile = agileDir(dir);
  const sign = requirementsFile(agile);
  let text = '';
  try { text = readFileSync(sign, 'utf8'); } catch { return []; }
  if (!onAgilePath(dir) || !hasHighest(text)) return [];
  // `./` has git read the path from where it runs, which is the planning folder's parent, not the top of the repository
  const head = git(['show', `HEAD:./${fromRoot(root, sign)}`]);
  if (head.ok && hasHighest(head.stdout)) return [];
  /** @type {string[]} */
  let epics = [];
  try { epics = readdirSync(epicsDir(agile)).filter(validEpicId); } catch { /* no epic folder: a conversion between releases makes none */ }
  return [sign, backlogFile(agile), ...epics.map((id) => epicFile(agile, id))].map((f) => fromRoot(root, f)).filter((p) => lstatOf(join(root, p))?.isFile());
}

/** Can git say who it would commit as? `git var` judges that the way a commit does. @param {string} root */
function hasIdentity(root) {
  return ['GIT_AUTHOR_IDENT', 'GIT_COMMITTER_IDENT'].every((name) =>
    boundedRun('git', ['var', name], { cwd: root, timeout: CHILD_TIMEOUT_MS }).ok);
}

/**
 * The merged config and its layers, with the layers' warnings: the one place this file merges them.
 * @param {string} dir the planning folder
 */
function readConfig(dir) {
  const { config, layers, warnings } = mergeLayers(join(dir, 'config.json'));
  return { config, layers, warnings };
}

/**
 * Return the pending questions and optionally save the base after git initialization.
 * @param {string} dir the planning folder
 */
function setupOpen(dir, save = null) {
  const { config, layers, stored, warnings, tornLayers } = mergeLayers(join(dir, 'config.json'));
  if (save !== null && tornLayers.length) return { ok: false, reason: 'config-unreadable', unreadable: tornLayers, warnings,
    open: [], detail: warnings.join(', '), hint: 'repair the named config files and repeat setup before answering questions' };
  const root = dirname(resolve(dir));
  const records = setupRecords(dir, config);
  const files = setupFiles(dir, { config, layers, stored, warnings }, save);
  return { open: openQuestions({ config, layers }, hasIdentity(root), records.ignored.length > 0), warnings, ...records, ...files };
}


/** A short hash of what a start would do and the three lists check showed, so a start can tell the project moved on since. @param {{action: string, archive?: string[], leave?: string[], copy?: string[]}} got */
function digestOf(got) {
  return createHash('sha256').update(JSON.stringify([got.action, got.archive ?? [], got.leave ?? [], got.copy ?? []])).digest('hex').slice(0, 16);
}


/** Which of the four a start would do, and nothing written. @param {string} dir */
function check(dir) {
  const got = judge(dir);
  if ('refusal' in got) return refuse(got.refusal);
  const root = dirname(resolve(dir));
  // no name and email is a setup question, not a refusal; `commit-tree -S` fails without one, so signing is judged once /cad-agile has written it
  const unsigned = hasIdentity(root) ? signingProblem(root) : null;
  if (unsigned !== null) {
    return refuse({ reason: 'signing-failed', detail: `git can't make a signed commit here: ${unsigned}`,
      hint: 'fix the key, or the commit.gpgsign, user.signingkey and gpg.format settings behind it, then re-run; in a folder git doesn\'t know yet, making it a repository first lets its own settings apply; the check wrote nothing' });
  }
  emit({ ok: true, action: got.action, digest: digestOf(got), ...(got.action === 'switch' ? { switch: { archive: got.archive, leave: got.leave, copy: got.copy } } : {}) });
}

/**
 * Start the agile path here. A switch or a finish is judged again and moved under its own lock, so a second start never
 * judges a project the first is moving, and is told to wait instead.
 * With `expect`, the digest check answered, it refuses a project that has changed since, so a move is never wider than what was shown.
 * @param {string} dir @param {string} [expect] @param {boolean} [locked] holding the switch's lock
 */
function start(dir, expect, locked = false) {
  const got = judge(dir);
  // an old-path refusal may be a look that a switch under way has already outdated, so it is judged again under the lock
  const moving = 'refusal' in got ? got.refusal.reason === 'old-path' : got.action === 'switch' || got.action === 'finish';
  if (moving && !locked) {
    const run = withPlanningFileLock(switchListFile(dir), () => start(dir, expect, true), 'switch-locked');
    if (run.ok === false) {
      refuse({ reason: 'switch-locked', detail: run.detail,
        hint: 'another start is moving this project to the agile path - let it finish, or if none is running re-run in two minutes; nothing was written by this run' });
    }
    return;
  }
  if ('refusal' in got) return refuse(got.refusal);
  // judged under the lock for a move, so what the user approved is the whole of what moves
  if (expect !== undefined && digestOf(got) !== expect) {
    return refuse({ reason: 'changed', detail: `${dir} is not as the check showed it: a start would now ${got.action}`,
      hint: 're-run /cad-agile so the list is shown again; nothing was written' });
  }
  /** @type {string[] | null} */
  let switched = null;
  if (got.action === 'switch' || got.action === 'finish') {
    const moved = moveLocked(dir, got);
    if ('refusal' in moved) return refuse(moved.refusal);
    switched = moved.archive;
  } else if (got.action === 'mark') {
    makeDir(dir);
    const mark = markAgile(dir);
    if (mark.ok === false) return refuse(markRefusal(mark, dir));
  }
  // its ignore file moved with the logs, and a project killed as it made the records folder never got to its own
  ensureRecordsIgnore(dir);
  // where the agile path's files live; a switch drops its list after it, so a run stopped before it is told apart from a start that never moved anything
  makeDir(agileDir(dir));
  /** @type {string[]} */
  let copied = [];
  if (switched !== null) {
    // the list goes only once the copy is made, so a run stopped before it makes the copy on the next
    const made = copyLocked(dir);
    if ('refusal' in made) return refuse(made.refusal);
    copied = made.lines;
    dropList(dir);
  }
  // a conversion stopped between its marker and the drop of its list is finished here, so the next run leaves nothing behind
  if (got.action === 'already') {
    const done = finishConverted(dir);
    if (done.ok === false) return refuse(done);
  }
  emit({ ok: true, action: got.action, folder: agileDir(dir), ...(switched !== null ? { switched: { archive: switched, copy: copied } } : {}),
    ...(got.action === 'finish' ? { finished: true } : {}) });
}

/** Convert a project the 4.5.x agile path made, once; the plan is agile-convert.mjs's. @param {string} dir */
function convertCall(dir) {
  const got = runConversion(dir);
  if (got.ok === false) return refuse(got);
  emit(got);
}

/** A trailing slash makes lstat follow a link, so it comes off before anything is judged. @param {string | undefined} given */
function planningDir(given) {
  const dir = (given || '.planning').replace(/[/\\]+$/, '') || '/';
  // every call works on one project, and its old config file is moved into the user's file before anything reads settings
  convertFor(join(dir, 'config.json'));
  return dir;
}

/**
 * Run the Cadence 7 program on this project and answer what it prints.
 * @param {string | undefined} dir the --dir as given: no settings are read here, so the old config file stays put
 * @param {string[]} words @param {string[]} [files]
 */
function databaseCall(dir, words, files = []) {
  const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
  const program = join(root, 'database', 'target', 'release', process.platform === 'win32' ? 'cadence-database.exe' : 'cadence-database');
  const project = projectNames(dirname(resolve(dir || '.planning'))).path;
  const run = spawnSync(program, [...words, project, ...files], { encoding: 'utf8' });
  if (/** @type {any} */ (run.error)?.code === 'ENOENT') {
    return refuse({ reason: 'no-database-program', detail: `${program} isn't there`, hint: `run cargo build --release in ${join(root, 'database')}, then re-run; nothing was saved` });
  }
  if (run.status !== 0) {
    return refuse({ reason: 'database', detail: run.error?.message ?? run.stderr.trim().replace(/^cadence-database: /, ''), hint: 'fix what the detail names, then re-run; nothing was saved' });
  }
  emit(JSON.parse(run.stdout));
}

/** Save an epic from its payload file. @param {string | undefined} dir @param {string | undefined} payload */
function epicIntakeCall(dir, payload) {
  if (payload === undefined) return refuse({ reason: 'missing-flag', detail: 'epic intake needs --payload', hint: 'add --payload with its value, then re-run; nothing was saved' });
  databaseCall(dir, ['epic', 'add'], [payload]);
}

/** Each record call and the flags it reads. */
const RECORD_CALLS = /** @type {Record<string, string[]>} */ ({
  'epic add': ['--payload'], 'epic show': ['--id'], 'epic close': ['--id'],
  'story add': ['--payload'], 'story edit': ['--id', '--payload', '--plan-file'], 'story show': ['--id'], 'story move': ['--id', '--to', '--sprint'], 'story result': ['--id', '--payload'], 'story hold': ['--id', '--why', '--why-file'], 'story unhold': ['--id'], 'story split': ['--id', '--payload'],
  'sprint add': ['--payload'], 'sprint add-story': ['--id', '--story'], 'sprint show': ['--id'], 'sprint move': ['--id', '--to'], 'sprint fix-story': ['--id', '--payload'], 'sprint outcome': ['--id', '--to'],
  'backlog show': [], 'backlog add': ['--payload'], 'backlog move': ['--id', '--to', '--before', '--after'],
  'backlog cut': ['--id', '--payload'], 'backlog drop': ['--id'], 'backlog edit': ['--id', '--payload'],
});

/** The spelling each ID flag must have, and how a refusal says it. */
/** The flags a call may leave out. */
const OPTIONAL_FLAGS =  ({ 'story move': ['--sprint'], 'story edit': ['--payload', '--plan-file'], 'story hold': ['--why', '--why-file'], 'backlog move': ['--to', '--before', '--after'] });


const ID_RULES = /** @type {Record<string, [(v: string) => boolean, string]>} */ ({
  epic: [validEpicId, 'an epic ID like E-02'], story: [validStoryId, 'a story ID like ST-1'], sprint: [validSprintNumber, 'a sprint number like 1'],
  backlog: [(v) => validItemId(v) || validStoryId(v), 'an item ID like BL-1 or a story ID like ST-1'],
  // an item ID gets through to the split's own refusal, which names backlog cut
  split: [(v) => validItemId(v) || validStoryId(v), 'a story ID like ST-1'],
});

/** Where a backlog move puts its entry: exactly one of --to (top or a 1-based position), --before and --after, or the refusal. @param {Record<string, string | undefined>} flags */
function placementOf(flags) {
  const given = ['--to', '--before', '--after'].filter((f) => flags[f] !== undefined);
  if (given.length !== 1) {
    return { refusal: { reason: 'placement', detail: `backlog move takes exactly one of --to, --before and --after, and the call gave ${given.length}`,
      hint: 'give one of --to <top or position>, --before <entry> or --after <entry>, then re-run; nothing was written' } };
  }
  const value = /** @type {string} */ (flags[given[0]]);
  if (given[0] === '--before') return { where: { before: value } };
  if (given[0] === '--after') return { where: { after: value } };
  if (value === 'top') return { where: { to: /** @type {'top'} */ ('top') } };
  if (!/^[1-9]\d*$/.test(value) || !Number.isSafeInteger(Number(value))) {
    return { refusal: { reason: 'bad-id', detail: `${JSON.stringify(value)} is neither top nor a position like 3`,
      hint: 'give --to top or a position from 1, then re-run; nothing was written' } };
  }
  return { where: { to: Number(value) } };
}

/** The most a payload file may hold; a record is a few lines, so anything past this is not one. */
const PAYLOAD_MAX_BYTES = 1 << 20;

/** @param {string} detail @returns {Refusal} */
function notWritten(detail) {
  return { reason: 'payload', detail, hint: 'give --payload a readable file holding one JSON object, then re-run; nothing was written' };
}

/** The JSON a payload file holds, or the refusal. @param {string} file @returns {{ok: true, value: unknown} | {ok: false, refusal: Refusal}} */
function readPayload(file) {
  let st;
  try { st = statSync(file); } catch {
    return { ok: false, refusal: notWritten(`${file} is not there or can't be read`) };
  }
  if (!st.isFile() || st.size > PAYLOAD_MAX_BYTES) return { ok: false, refusal: notWritten(`${file} is not a plain file under ${PAYLOAD_MAX_BYTES} bytes`) };
  try { return { ok: true, value: JSON.parse(readFileSync(file, 'utf8')) }; } catch (e) {
    return { ok: false, refusal: notWritten(`${file} isn't JSON: ${e instanceof Error ? e.message : String(e)}`) };
  }
}

/**
 * story edit's body: the payload, the plan file's text as its `plan`, or both. Neither, or a plan named twice, is refused before anything is read twice.
 * @param {Record<string, string | undefined>} flags @param {unknown} body
 */
function planFileBody(flags, body) {
  const file = flags['--plan-file'];
  if (file === undefined && flags['--payload'] === undefined) {
    return { ok: false, refusal: { reason: 'missing-flag', detail: 'story edit needs --payload, --plan-file or both', hint: 'add --payload <file> or --plan-file <file>, then re-run; nothing was written' } };
  }
  if (file === undefined) return { ok: true, body };
  if (isPlainObject(body) && 'plan' in body) {
    return { ok: false, refusal: { reason: 'payload', detail: 'story edit got the plan twice, in --payload\'s plan field and in --plan-file', hint: 'drop the plan field from the payload or drop --plan-file, then re-run; nothing was written' } };
  }
  let st;
  try { st = statSync(file); } catch { st = null; }
  if (!st || !st.isFile() || st.size > PAYLOAD_MAX_BYTES) {
    return { ok: false, refusal: { reason: 'plan-file', detail: `${file} is not a readable plain file under ${PAYLOAD_MAX_BYTES} bytes`, hint: 'point --plan-file at the file the planner wrote, then re-run; nothing was written' } };
  }
  const plan = readFileSync(file, 'utf8').trim();
  if (plan === '') return { ok: false, refusal: { reason: 'plan-file', detail: `${file} is empty`, hint: 'have the planner write its plan to that file, then re-run; nothing was written' } };
  return { ok: true, body: { ...(body === undefined ? {} : /** @type {object} */ (body)), plan } };
}

/** Why a record call can't run on this project at all, or null. Nothing is read or written to find out. @param {string} dir @returns {Refusal | null} */
function recordRefusal(dir) {
  const converting = convertingRefusal(dir);
  if (converting) return { reason: 'needs-converting', ...converting };
  if (!onAgilePath(dir)) {
    return { reason: 'not-agile', detail: `${dir} is not on the agile path, so it keeps no epic or story records`,
      hint: 'start the agile path with /cad-agile, then re-run; nothing was written' };
  }
  const missing = missingRelease(dir);
  return missing === null ? null : { reason: 'no-agile-folder', detail: missing, hint: 'run /cad-agile, which makes the folder, then re-run; nothing was written' };
}

const RECORD_HINTS = /** @type {Record<string, string>} */ ({
  'invalid-record': 'put that record back from git or fix it by hand, then re-run; nothing was written',
  'agile-locked': 'another writer holds the agile folder, so re-run in a moment; nothing was written',
});

/**
 * The reads a story result call hands `recordStoryResult`, made only when the built commit is past the story's last. A project with no repository answers
 * that `built` holds nothing, so the result is refused as it was before.
 * @param {string} dir
 */
function resultGit(dir) {
  const root = dirname(resolve(dir));
  return {
    past: (/** @type {{last: string, built: string}} */ w) => (checkRepo(root).ok === false ? { ok: true, holds: false, commits: [] } : commitsPast(root, { ...w, agile: agileDir(dir) })),
    line: (/** @type {{first: string, last: string}} */ range) => rangeLine(root, range),
  };
}

/**
 * fix-story's read of git: a sprint in review whose accepted work the release branch already holds, by its tip or by a merge-back, is refused. That merge is the old acceptance's, so once the
 * fix stories were built and accepted the standing rule would read it as theirs, and the fix work would never be merged. A project with no repository or no branch to find has no merge to read.
 * @param {string} dir
 */
function mergedBackGate(dir) {
  return (/** @type {Record<string, any>} */ rec) => {
    const got = reviewStanding(rec.number, rec, reviewReads(dir).gitFor);
    if (got.ok === false) return got;
    if (got.outcome !== 'accepted' || got.standing !== 'finished' || got.tip === null) return null;
    return { ok: /** @type {const} */ (false), reason: 'already-merged', detail: `sprint ${rec.number}'s accepted work was merged back from ${got.branch}, and that merge would stand for a fix story's work too, which then would never be merged`,
      hint: 'put the fix in a later sprint instead; nothing was written' };
  };
}

/**
 * One epic, story or sprint call. A flag is read only when the call takes it, and a payload file only after the project and
 * every ID pass.
 * @param {string} key @param {string} dir @param {Record<string, string | undefined>} flags
 */
function recordCall(key, dir, flags) {
  const lacking = Object.keys(flags).find((flag) => flags[flag] === undefined && !(OPTIONAL_FLAGS[key] ?? []).includes(flag));
  if (lacking) return refuse({ reason: 'missing-flag', detail: `${key} needs ${lacking}`, hint: `add ${lacking} with its value, then re-run; nothing was written` });
  const refused = recordRefusal(dir);
  if (refused) return refuse(refused);
  const agile = agileDir(dir);
  const [kind, verb] = key.split(' ');
  for (const [flag, value] of Object.entries(flags)) {
    const [rule, spelled] = ID_RULES[key === 'story split' && flag === '--id' ? 'split' : flag === '--story' ? 'story' : flag === '--sprint' ? 'sprint' : kind];
    if (flag !== '--payload' && flag !== '--plan-file' && flag !== '--to' && flag !== '--why' && flag !== '--why-file' && value !== undefined && !rule(value)) {
      return refuse({ reason: 'bad-id', detail: `${JSON.stringify(value)} is not ${spelled}`,
        hint: `give ${flag} ${spelled}, then re-run; nothing was written` });
    }
  }
  const placed = key === 'backlog move' ? placementOf(flags) : null;
  if (placed && 'refusal' in placed) return refuse(placed.refusal);

  /** @type {unknown} */
  let body;
  if (flags['--payload'] !== undefined) {
    const got = readPayload(flags['--payload']);
    if (got.ok === false) return refuse(got.refusal);
    body = got.value;
  }
  if (key === 'story edit') {
    const given = /** @type {{ok: true, body: unknown} | {ok: false, refusal: Refusal}} */ (planFileBody(flags, body));
    if (given.ok === false) return refuse(given.refusal);
    body = given.body;
  }
  // a hold's reason rides --why, or a file when it came from agent output, where $(...) in a shell word would run first
  let why = flags['--why'];
  if (key === 'story hold') {
    const asked = Object.fromEntries([['why', flags['--why']], ['why-file', flags['--why-file']]].filter(([, v]) => v !== undefined));
    const read = resolveTextFlag(asked, 'why', key);
    if (!read.ok) return refuse({ reason: 'bad-reason', detail: read.detail, hint: 'give one of --why <reason> or --why-file <file holding the reason>, then re-run; nothing was written' });
    if (read.value !== undefined) why = read.value;
  }
  const id = String(flags['--id']);
  const done = key === 'backlog show' ? showBacklog(agile)
    : key === 'backlog add' ? addBacklogItem(agile, body)
    : key === 'backlog move' ? moveBacklogEntry(agile, id, /** @type {any} */ (placed).where)
    : key === 'backlog cut' ? cutBacklogItem(agile, id, body)
    : key === 'backlog drop' ? dropBacklogItem(agile, id)
    : key === 'backlog edit' ? editBacklogItem(agile, id, body)
    : key === 'epic add' ? makeEpic(agile, body)
    : key === 'epic show' ? readEpic(agile, id)
      : key === 'epic close' ? closeEpic(agile, id)
      : key === 'story add' ? makeStory(agile, body)
        : key === 'story edit' ? editStory(agile, id, body)
          : key === 'story show' ? showStory(agile, id)
            : key === 'story split' ? splitBacklogStory(agile, id, body)
            : key === 'story move' ? moveStory(agile, id, String(flags['--to']), flags['--sprint'])
            : key === 'story result' ? recordStoryResult(agile, id, body, resultGit(dir))
            : key === 'story hold' ? holdStory(agile, id, why)
            : key === 'story unhold' ? unholdStory(agile, id)
            : key === 'sprint add' ? makeSprint(agile, body)
              : key === 'sprint add-story' ? addStoryToSprint(agile, id, String(flags['--story']))
                : key === 'sprint move' ? moveSprint(agile, id, String(flags['--to']))
                  : key === 'sprint fix-story' ? makeFixStory(agile, id, body, mergedBackGate(dir))
                  : key === 'sprint outcome' ? recordSprintOutcome(agile, id, String(flags['--to'])) : readSprint(agile, id);
  if (done.ok === false) {
    return refuse({ reason: done.reason, detail: done.detail, ...('issues' in done ? { issues: /** @type {any} */ (done).issues } : {}), hint: done.hint || RECORD_HINTS[done.reason] || 'fix what the detail names, then re-run; nothing was written' });
  }
  // an edit answers what it changed and no more: the plan it was handed would otherwise come straight back into main's context
  if (key === 'story edit') {
    const { changed, record, added } = /** @type {any} */ (done);
    return emit({ ok: true, id, changed, planned: record.planned, ...(added.length ? { added } : {}) });
  }
  if (key === 'backlog move' || key === 'backlog edit') return emit(done);
  if (key === 'sprint move' && flags['--to'] === 'closed') {
    return emit({ ...done, after: 'closed', paths: [fromRoot(dirname(resolve(dir)), resolve(sprintFile(agile, id)))] });
  }
  const snapped = key === 'story move' && flags['--to'] === 'in-progress' ? takeTreeSnapshot(dir, id) : null;
  emit({ ok: true, ...(snapped === null ? {} : { warnings: [snapped] }), record: done.record, ...('sprint' in done ? { sprint: done.sprint } : {}), ...('items' in done ? { items: done.items } : {}), ...('sprints' in done ? { sprints: done.sprints } : {}), ...('rev' in done ? { rev: done.rev, built_on_by: /** @type {any} */ (done).built_on_by, item: /** @type {any} */ (done).item } : {}), ...('repointed' in done ? { repointed: done.repointed } : {}), ...('before' in done ? { before: done.before, after: /** @type {any} */ (done.record).status } : {}), ...('failed' in done ? { failed: done.failed } : {}) });
}

/**
 * Where a story's build keeps the tree it started on: under the git common folder, so worktrees share it and no commit of the records ever carries local paths and hashes.
 * @param {string} root @param {string} id @returns {{ok: true, file: string} | {ok: false, reason: string, detail: string, hint: string}}
 */
function treeSnapshotFile(root, id) {
  const common = commonGitDir(root);
  return common.ok === true ? { ok: true, file: join(common.dir, 'cadence', `${id}-tree.snapshot`) } : common;
}

/**
 * The working tree outside the planning folder as the story's build found it (BL-51), so the verifier blocks on what the build left and not on the user's own work.
 * Taken on the move to in-progress, once: a story that has one keeps it, since a resumed build's leftovers must never join it. A project outside git takes none.
 * @param {string} dir @param {string} id @returns {string | null} a warning when one should have been taken and wasn't
 */
function takeTreeSnapshot(dir, id) {
  const root = dirname(resolve(dir));
  if (checkRepo(root).ok === false) return null;
  const lost = `no tree snapshot was taken for ${id}, so its check blocks on every change outside the planning folder`;
  const at = treeSnapshotFile(root, id);
  if (at.ok === false) return `${lost}: ${at.detail}`;
  const file = at.file;
  if (lstatOf(file) !== null) return null;
  const seen = storyChanges(dir, id);
  if (seen.ok === false) return `${lost}: ${seen.detail}`;
  try {
    makeDir(dirname(file));
    writeFileNew(file, `${JSON.stringify({ story: id, paths: seen.paths }, null, 2)}\n`);
  } catch (e) {
    if (/** @type {any} */ (e).code !== 'EEXIST') return `${lost}: ${e instanceof Error ? e.message : String(e)}`;
  }
  return null;
}

/** @param {string} dir @param {string} id */
function storyChanges(dir, id) {
  const root = dirname(resolve(dir));
  const seen = dirtyOutside(root, relative(root, resolve(dir)).split(sep).join('/'));
  if (seen.ok === false) return seen;
  const got = readStory(agileDir(dir), id);
  if (got.ok === false) return got.reason === 'no-record' ? seen : { ...got, hint: 'check the story record and try again' };
  const repos = new Set();
  for (const path of got.record.files) {
    const hit = nestedRepoOf(root, path);
    if (hit.ok === false) return { ok: /** @type {const} */ (false), reason: 'bad-repo', detail: hit.detail, hint: 'check the nested repository and try again' };
    if (hit.repo) repos.add(hit.repo);
  }
  for (const repo of repos) {
    const nested = dirtyOutside(join(root, repo), '');
    if (nested.ok === false) return nested;
    seen.paths.push(...nested.paths.map((p) => ({ ...p, path: `${repo}/${p.path}` })));
  }
  return seen;
}

/**
 * The verifier's clean-tree rule, read-only (BL-51): the paths outside the planning folder that block a story's check. A path blocks unless the build's snapshot holds it with the
 * same content; with no snapshot readable, every path blocks, as before snapshots.
 * @param {string} dir @param {string | undefined} id
 */
function treeCheckCall(dir, id) {
  if (id === undefined || !validStoryId(id)) return refuse({ reason: 'bad-id', detail: `${JSON.stringify(id)} is not a story ID like ST-1`, hint: 'give --id a story ID like ST-1, then re-run; nothing was written' });
  const root = dirname(resolve(dir));
  const repo = checkRepo(root);
  if (repo.ok === false) return refuse(repo);
  const seen = storyChanges(dir, id);
  if (seen.ok === false) return refuse(seen);
  /** @type {Map<string, string>} */
  const before = new Map();
  let snapshot = false;
  try {
    const at = treeSnapshotFile(root, id);
    const got = at.ok ? JSON.parse(readFileSync(at.file, 'utf8')) : null;
    if (Array.isArray(got?.paths)) {
      for (const p of got.paths) if (typeof p?.path === 'string' && typeof p.hash === 'string') before.set(p.path, p.hash);
      snapshot = true;
    }
  } catch { /* none, or not one: everything blocks */ }
  const blocking = seen.paths.filter((p) => p.hash === 'unhashable' || before.get(p.path) !== p.hash);
  emit({ ok: true, snapshot, tracked: blocking.filter((p) => p.tracked).map((p) => p.path), untracked: blocking.filter((p) => !p.tracked).map((p) => p.path) });
}

/**
 * The next step, read-only (D-13): a project that keeps no records is refused as a record call is, and one with a setup question open is
 * refused naming each, since no step after /cad-agile asks setup (D-23).
 * @param {string} dir
 */
function stepCall(dir) {
  const refused = recordRefusal(dir);
  if (refused) return refuse(refused);
  const { open, warnings } = setupOpen(dir);
  if (open.length) {
    return refuse({ reason: 'setup-open', detail: `these setup questions are unanswered: ${open.join(', ')}`,
      hint: 'run /cad-agile, which asks them once, then re-run; nothing was asked or written' });
  }
  const got = nextStep(agileDir(dir), reviewReads(dir).gitFor);
  if (got.ok === false) return refuse({ reason: got.reason, detail: got.detail, hint: got.hint || RECORD_HINTS[got.reason] || 'fix what the detail names, then re-run; nothing was written' });
  emit({ ...got, warnings });
}

/** @param {string} what */
const readFailed = (what) => ({ ok: /** @type {const} */ (false), reason: 'git-failed', detail: `git couldn't ${what}`, hint: 'look at the repository with git status, then re-run; nothing was written' });

/**
 * Whether the release branch took the sprint's branch in a merge-back whose commit `sha` still holds, read from git's history whatever the records say. Merge-back always makes a `--no-ff` merge titled `Merge <branch> into <release>`,
 * so a first-parent merge of the release branch so titled, whose second parent is `sha` or below it, is the sprint's own commits coming in. A shared commit off the first-parent line says nothing of the kind: a branch both sides merged
 * leaves one. `releaseTip` is the commit the caller read the release branch at, and every command here is asked about it, never the branch's name.
 * @param {string} root @param {string} release @param {string} releaseTip @param {string} branch @param {string} sha
 */
function tookInMerge(root, release, releaseTip, branch, sha) {
  const title = `Merge ${branch} into ${release}`;
  const log = boundedRun('git', ['log', '--first-parent', '--merges', '--fixed-strings', `--grep=${title}`, '--format=%P%x09%s', releaseTip, '--'], { cwd: root, timeout: CHILD_TIMEOUT_MS });
  if (!log.ok) return readFailed('read the release branch\'s merges');
  for (const line of log.stdout.split('\n')) {
    const [parents, subject] = line.split('\t');
    const taken = subject === title ? parents.split(' ')[1] : undefined;
    if (taken === undefined) continue;
    const below = boundedRun('git', ['merge-base', '--is-ancestor', taken, sha], { cwd: root, timeout: CHILD_TIMEOUT_MS });
    // exit 1 is not an ancestor, and it reads as failed like any other non-zero exit: only a timeout is a read that didn't finish
    if (below.timedOut) return readFailed('tell whether the merged commit is in the sprint branch');
    if (below.ok) return { ok: /** @type {const} */ (true), merged: true };
  }
  return { ok: /** @type {const} */ (true), merged: false };
}

/**
 * Whether git would commit a file on the release branch: tracked with a change, staged, or untracked and not ignored. An ignored or absent file has nothing to commit.
 * The answer is the checkout's, so it is made only with HEAD on the release branch, where that is the release branch's own; anywhere else it is refused.
 * @param {string} root @param {string} release @param {string} rel the path from the project's folder
 */
function wouldCommit(root, release, rel) {
  const on = readCurrentBranch(root);
  if (on !== release) {
    return { ok: /** @type {const} */ (false), reason: 'wrong-branch', detail: `HEAD is on ${on || 'no branch'}, and whether the sprint's record has a commit owed is read from ${release}'s checkout`,
      hint: `run git switch --no-overwrite-ignore ${release}, then re-run; nothing was written` };
  }
  const got = boundedRun('git', ['--no-optional-locks', '--literal-pathspecs', 'status', '--porcelain', '--untracked-files=all', '--', rel], { cwd: root, timeout: CHILD_TIMEOUT_MS });
  return got.ok ? { ok: /** @type {const} */ (true), owed: got.stdout.trim() !== '' } : readFailed('ask git whether the sprint\'s record has a commit owed');
}

/**
 * The git reads that say where a release stands (D-18), one rule for the gather and the three calls. `pin` is the release's commit: with the records committed, the newest commit that changed the record on the
 * release branch's commit (or main's, once the merge has brought it there) when the release branch holds it and it holds the record's `cut_at`, else the record's `cut_at`. `accept` judges a commit a lookup already found,
 * the same way. `standing` asks main and the version's tag about it.
 * @param {string} root @param {string} agile @param {{release: string, main: string | undefined, commitDocs: boolean}} at
 */
function releaseStandingReads(root, agile, { release, main, commitDocs }) {
  const rel = (/** @type {string} */ version) => fromRoot(root, resolve(releaseRecord(agile, version)));
  /** @param {string} version @param {string | null} cutAt @param {string} sha @param {string | null} releaseTip the release branch's commit to ask, null to skip asking (no branch to ask) */
  const accept = (version, cutAt, sha, releaseTip) => {
    const misplaced = (/** @type {string} */ why) => ({ ok: /** @type {const} */ (false), reason: 'record-misplaced', detail: `the commit ${sha.slice(0, 10)} that holds the record for ${version} ${why}, so it wasn't made on the release branch ${release}`,
      hint: `commit ${rel(version)} on ${release} (git switch ${release}, then git add and git commit that file), then re-run; nothing was changed` });
    if (releaseTip !== null) {
      const on = commitHolds(root, releaseTip, sha);
      if (on.ok === false) return on;
      if (!on.held) return misplaced(`isn't on ${release}'s line`);
    }
    if (cutAt === null) return { ok: /** @type {const} */ (true), sha };
    const held = commitHolds(root, sha, cutAt);
    if (held.ok === false) return held;
    return held.held ? { ok: /** @type {const} */ (true), sha } : misplaced(`doesn't hold the commit it was cut at, ${cutAt.slice(0, 10)}`);
  };
  return {
    rel,
    pin: (/** @type {string} */ version, /** @type {string | null} */ cutAt, /** @type {string | null} */ releaseTip) => {
      if (!commitDocs) return { ok: /** @type {const} */ (true), sha: cutAt };
      const onMain = readMain(root, main, 'look for the release\'s record');
      // once main holds a commit that changed the record, that commit stays the pin: a later edit and restore on the release branch would make the newest change one main lacks, and a second merge
      if (onMain.ok && releaseTip !== null) {
        const merged = newestChange(root, onMain.sha, rel(version));
        if (merged.ok === false) return merged;
        if (merged.sha !== null) {
          const held = commitHolds(root, releaseTip, merged.sha);
          if (held.ok === false) return held;
          if (held.held) return accept(version, cutAt, merged.sha, null);
        }
      }
      for (const tip of [releaseTip, onMain.ok ? onMain.sha : null]) {
        if (tip === null) continue;
        const got = newestChange(root, tip, rel(version));
        if (got.ok === false) return got;
        if (got.sha === null) continue;
        // a commit found from the release branch is on it by being found there; main's must be on the release branch too, or it was made off it. With no release branch there is nothing to ask
        return accept(version, cutAt, got.sha, tip === releaseTip ? null : releaseTip);
      }
      return { ok: /** @type {const} */ (true), sha: null };
    },
    // the commit a lookup found, judged: the release branch's commit holds it (a record made on main alone was not made on the release branch) and, once the record's `cut_at` is known, it holds the cut
    accept,
    standing: (/** @type {string} */ version, /** @type {string | null} */ pin) => {
      const at = readMain(root, main, 'read the release against');
      return at.ok === false ? at : releaseStanding(root, { mainTip: at.sha, version, pin });
    },
  };
}

/**
 * The git reads D-26's rule makes (`reviewStanding`), made the first time the rule asks and no refusal of their own: a project that isn't in a repository, whose release
 * branch isn't answered or is unusable has no branch to find, and the rule answers from the working record. A release branch with no local ref still reads the sprint's branch, so an accepted sprint stays unmerged. Only a git read that fails refuses.
 * @param {string} dir
 */
function reviewReads(dir) {
  const root = dirname(resolve(dir));
  const { config, layers: files } = readConfig(dir);
  const layers = releaseLayers(root, files);
  const name = answeredReleaseBranch({ layers });
  const agile = agileDir(dir);
  /** @type {any} */
  let made;
  const gitFor = () => {
    if (made !== undefined) return made;
    made = null;
    if (name === null || unusableReleaseBranch({ layers }) !== null) return made;
    const repo = checkRepo(root);
    if (repo.ok === false) return (made = repo.reason === 'not-git' ? null : repo);
    const at = readBranch(root, name);
    if (at.ok === false) return (made = at);
    const releaseTip = at.sha;
    const commitDocs = config.planning?.commit_docs !== false;
    const main = releaseBase(config.git);
    const standing = releaseStandingReads(root, agile, { release: name, main, commitDocs });
    return (made = { release: name, releaseTip, commitDocs, main, standing: standing.standing, pin: (/** @type {string} */ version, /** @type {string | null} */ cutAt) => standing.pin(version, cutAt, releaseTip),
      tip: (/** @type {string} */ branch) => readBranch(root, branch),
      copyAt: (/** @type {string} */ sha, /** @type {number} */ n) => readFileAt(root, sha, fromRoot(root, resolve(sprintFile(agile, n)))),
      // asked of the captured tip, not the live ref, so a gather that read the branch once keeps asking about that one commit
      // a release branch with no local ref holds nothing, so an accepted sprint's branch still reads as not merged
      holds: (/** @type {string} */ sha) => releaseTip === null ? { ok: /** @type {const} */ (true), held: false } : commitHolds(root, releaseTip, sha),
      // on the sprint's own branch the working record is that branch's with what isn't committed yet, so it is the newer of the two
      onBranch: (/** @type {string} */ branch) => readCurrentBranch(root) === branch,
      mergedBack: (/** @type {string} */ branch, /** @type {string} */ sha) => releaseTip === null ? { ok: /** @type {const} */ (true), merged: false } : tookInMerge(root, name, releaseTip, branch, sha),
      owed: (/** @type {number} */ n) => wouldCommit(root, name, fromRoot(root, resolve(sprintFile(agile, n)))) });
  };
  return { gitFor, release: name };
}

/**
 * Where a sprint's review stands, read-only (D-26): refused as `sprint wave` is for a missing or malformed --id, a sprint with no record and a project off the agile path.
 * @param {string} dir @param {string | undefined} id
 */
function standingCall(dir, id) {
  if (id === undefined) return refuse({ reason: 'missing-flag', detail: 'sprint standing needs --id', hint: 'add --id with the sprint number, then re-run; nothing was written' });
  const refused = recordRefusal(dir);
  if (refused) return refuse(refused);
  const { gitFor, release } = reviewReads(dir);
  const got = sprintStanding(agileDir(dir), id, gitFor);
  if (got.ok === false) return refuse({ reason: got.reason, detail: got.detail, hint: got.hint || RECORD_HINTS[got.reason] || 'fix what the detail names, then re-run; nothing was written' });
  const { ok, outcome, branch, standing, next, landing } = got;
  const { warnings: _none, ...fields } = landing === null ? { warnings: [] } : landingAnswer(landing, []);
  emit({ ok, sprint: Number(id), branch, release_branch: release, outcome, standing, next: landing?.failure || next,
    landing: landing === null ? null : { ...fields, landing_base: landing.landing_base,
      ...(landing.failure ? { output_file: fromRoot(dirname(resolve(dir)), resolve(landingOutFile(agileDir(dir), id))) } : {}) }, warnings: readConfig(dir).warnings });
}

/**
 * The ready stories sprint planning shows, or with a set the check of that set; read-only. A project that keeps no records is refused as a record call is.
 * @param {string} dir @param {string | undefined} set
 */
function readyCall(dir, set) {
  const refused = recordRefusal(dir);
  if (refused) return refuse(refused);
  let got;
  if (set === undefined) got = readyListing(agileDir(dir));
  else {
    const parsed = parseSet(set);
    if (parsed.ok === false) return refuse(parsed);
    got = checkSet(agileDir(dir), parsed.ids);
  }
  if (got.ok === false) return refuse({ reason: got.reason, detail: got.detail, hint: got.hint || RECORD_HINTS[got.reason] || 'fix what the detail names, then re-run; nothing was written' });
  emit(got);
}

/**
 * The wave a sprint builds now, read-only (D-20). A project that keeps no records is refused as a record call is.
 * @param {string} dir @param {string | undefined} id
 */
function waveCall(dir, id) {
  if (id === undefined) return refuse({ reason: 'missing-flag', detail: 'sprint wave needs --id', hint: 'add --id with the sprint number, then re-run; nothing was written' });
  const refused = recordRefusal(dir);
  if (refused) return refuse(refused);
  const got = sprintWave(agileDir(dir), id);
  if (got.ok === false) return refuse({ reason: got.reason, detail: got.detail, hint: got.hint || RECORD_HINTS[got.reason] || 'fix what the detail names, then re-run; nothing was written' });
  // a worktree holds no ignored clone, so a story reaching one builds in the main tree; git failing to say reads as reaching one
  const root = dirname(resolve(dir));
  const reaches = (/** @type {string[]} */ files) => files.some((f) => { const r = nestedRepoOf(root, f); return !r.ok || r.repo !== null; });
  // so does one whose plan says a task must work outside a worktree
  const marked = (/** @type {string} */ id) => { const r = readStory(agileDir(dir), id); return r.ok === true && planMainTree(r.record.plan); };
  const unmerged = [];
  const sprint = readSprint(agileDir(dir), id);
  if (sprint.ok === false) return refuse({ ...sprint, hint: 'check the sprint record' });
  const target = sprint.record.branch || `cadence/sprint-${id}`;
  for (const s of lstatOf(join(root, '.git')) ? got.stories : []) {
    if (s.status !== 'in-progress') continue;
    const branch = `cadence/sprint-${id}-${s.id}`;
    const tip = readBranch(root, branch);
    if (tip.ok === false) return refuse(tip);
    if (!tip.sha) continue;
    const pending = boundedRun('git', ['rev-list', '--reverse', `refs/heads/${target}..${tip.sha}`, '--'], { cwd: root, timeout: CHILD_TIMEOUT_MS });
    if (!pending.ok) return refuse({ reason: 'git-failed', detail: `could not compare ${branch} with ${target}`, hint: 'check the sprint branch before continuing' });
    const commits = pending.stdout.trim().split('\n').filter(Boolean);
    if (commits.length) unmerged.push({ story: s.id, branch, commits });
  }
  emit({ ...got, unmerged, stories: got.stories.map((s) => ({ ...s, main_tree: reaches(s.files) || marked(s.id) })) });
}

/**
 * What a sprint delivered, read-only (D-16), for a sprint in any state. A project that keeps no records is refused as a record call is.
 * @param {string} dir @param {string | undefined} id
 */
function reviewCall(dir, id) {
  if (id === undefined) return refuse({ reason: 'missing-flag', detail: 'sprint review needs --id', hint: 'add --id with the sprint number, then re-run; nothing was written' });
  const refused = recordRefusal(dir);
  if (refused) return refuse(refused);
  const agile = agileDir(dir);
  const got = underAgileLock(agile, () => {
    const review = readSprintReview(agile, id);
    if (review.ok === false) return review;
    const ranges = [];
    for (const { id: story } of review.stories) {
      const read = readStory(agile, story);
      if (read.ok === false) return read;
      for (const { repo, first, last } of read.record.range) {
        if (repo && last) ranges.push({ repo, story, first, last });
      }
    }
    const held = review.stories.filter((s) => s.held).map((s) => s.id);
    const done = review.stories.filter((s) => s.status === 'done').map((s) => s.id);
    return { ...review, ranges, held, done };
  });
  if (got.ok === false) return refuse({ ...got, hint: got.hint || RECORD_HINTS[got.reason] || 'check the records and re-run' });
  const step = nextStep(agile, reviewReads(dir).gitFor);
  emit({ ...got, next: step.ok ? step.step : null });
}

// The branch reading a recorded range may lack the sprint branch's ignore rule.
function recordedRepo(root, repo) {
  if (repo.split('/').some((part) => !part || part === '.' || part === '..' || part.includes('\\'))) return false;
  const dir = join(root, repo);
  try { return realpathSync(dir) === join(realpathSync(root), repo) && lstatOf(join(dir, '.git')) !== null; }
  catch { return false; }
}

function rangeInRepo(root, range) {
  if (!range.repo) return readRange(root, range.last, range);
  if (!recordedRepo(root, range.repo)) return { ok: false, why: `cannot read the nested repository ${range.repo}` };
  return readRange(join(root, range.repo), range.last, range);
}

function nestedCommits(root, stories) {
  const not_moved = [];
  for (const { id: story, range } of stories) {
    const grouped = new Map();
    for (const r of range) {
      if (!r.repo || !r.last) continue;
      const read = rangeInRepo(root, r);
      if (!('picks' in read)) return { ok: false, reason: 'bad-range', detail: `${story} in ${r.repo}: ${'why' in read ? read.why : read.detail}`, hint: 'check the nested repository and the recorded range, then re-run' };
      if (!grouped.has(r.repo)) grouped.set(r.repo, []);
      grouped.get(r.repo).push(...read.picks);
    }
    for (const [repo, commits] of grouped) not_moved.push({ repo, story, commits });
  }
  return { ok: true, not_moved };
}

/**
 * The two git reads a retrospective's Evidence makes, handed to the lib that runs no git child (D-22): why the project has no repository, and the commits one closed range holds. A range
 * is read on its own first-parent line, as the landing reads it, with no sprint branch needed; a range git can't read comes back unread and never as 0.
 * @param {string} dir
 */
function retroReads(dir) {
  const root = dirname(resolve(dir));
  /** @type {string | null | undefined} */
  let missing;
  return {
    planning: dir,
    repo: () => {
      if (missing === undefined) { const got = checkRepo(root); missing = got.ok === true ? null : got.detail; }
      return missing;
    },
    count: (/** @type {{first: string, last: string}} */ range) => {
      /** @type {any} */
      const got = rangeInRepo(root, range);
      return got.ok === true ? { count: /** @type {number} */ (got.picks.length) } : { unread: String(got.why ?? got.detail) };
    },
  };
}

/**
 * A sprint's retrospective, read-only (D-22), for a sprint in any state: its Evidence now, or the stored retrospective once it is written. Refused as `sprint review` is.
 * @param {string} dir @param {string | undefined} id
 */
function retroCall(dir, id) {
  if (id === undefined) return refuse({ reason: 'missing-flag', detail: 'sprint retro needs --id', hint: 'add --id with the sprint number, then re-run; nothing was written' });
  const refused = recordRefusal(dir);
  if (refused) return refuse(refused);
  const got = sprintRetro(agileDir(dir), id, retroReads(dir));
  if (got.ok === false) return refuse({ reason: got.reason, detail: got.detail, hint: got.hint || RECORD_HINTS[got.reason] || 'fix what the detail names, then re-run; nothing was written' });
  emit(got);
}

/**
 * What a release cut now would ship, read-only (D-13). Refused as `sprint retro` is for a project that keeps no records.
 * @param {string} dir
 */
function releaseGatherCall(dir) {
  const refused = recordRefusal(dir);
  if (refused) return refuse(refused);
  const got = releaseGather(agileDir(dir), reviewReads(dir).gitFor, (stories) => nestedCommits(dirname(resolve(dir)), stories));
  if (got.ok === false) return refuse({ reason: got.reason, detail: got.detail, hint: got.hint || RECORD_HINTS[got.reason] || 'fix what the detail names, then re-run; nothing was written' });
  emit(got);
}

/**
 * A release's notes, read-only (D-11), rendered from its stored record. Refused as `sprint retro` is for a project that keeps no records.
 * @param {string} dir @param {string | undefined} version
 */
function releaseNotesCall(dir, version) {
  if (version === undefined) return refuse({ reason: 'missing-flag', detail: 'release notes needs --version', hint: 'add --version with the release\'s version, then re-run; nothing was written' });
  const refused = recordRefusal(dir);
  if (refused) return refuse(refused);
  const got = releaseNotes(agileDir(dir), version);
  if (got.ok === false) return refuse({ reason: got.reason, detail: got.detail, hint: got.hint || RECORD_HINTS[got.reason] || 'fix what the detail names, then re-run; nothing was written' });
  emit(got);
}

/**
 * The release's own files (git.release_files): the version in the manifests and the changelog's date, set on the release branch before its record is written. Only this repository's own config layer turns it on,
 * since a user-global value would change a repository that never opted in. `branchGround` answers that layer's value apart from the merged `git`.
 * @param {string} dir @param {string | undefined} version
 */
function releaseFilesCall(dir, version) {
  if (version === undefined) return refuse({ reason: 'missing-flag', detail: 'release files needs --version', hint: 'add --version with the release\'s version, then re-run; nothing was written' });
  const ground = branchGround(dir);
  if ('refusal' in ground) return refuse(ground.refusal);
  const { release, root, releaseFiles: on, warnings } = ground;
  const mismatch = notBranchVersion(release, version, 'nothing was written');
  if (mismatch) return refuse(mismatch);
  // the lib refuses a version git takes as no tag, but with the setting off it never runs
  if (!tagSafeVersion(version)) return refuse({ reason: 'bad-version', detail: `${JSON.stringify(version)} is not a version git takes as a tag, a folder name and a tag at once`, hint: 'give --version a version like 1.0.0, then re-run; nothing was written' });
  if (!on) return emit({ ok: true, files: [], changed: [], warnings });
  const done = releaseFiles(agileDir(dir), root, version, {
    branch: release, today: new Date().toISOString().slice(0, 10), current: () => readCurrentBranch(root),
    unsaved: (paths) => unsavedAt(root, { dir: '.', files: paths.map((path) => ({ path, text: null })), skip: [] }),
    headText: (path) => readFileAt(root, 'HEAD', path),
  });
  if (done.ok === false) return refuse({ reason: done.reason, detail: done.detail, ...(done.files ? { files: done.files } : {}), hint: done.hint || 'fix what the detail names, then re-run; nothing was written' });
  emit({ ...done, warnings });
}

/**
 * The release's record (D-11), written on the release branch under the agile lock. The version is the call's only input, and the repository is checked before the lock is taken.
 * @param {string} dir @param {string | undefined} version
 */
function releaseWriteCall(dir, version) {
  if (version === undefined) return refuse({ reason: 'missing-flag', detail: 'release write needs --version', hint: 'add --version with the release\'s version, then re-run; nothing was written' });
  const ground = branchGround(dir);
  if ('refusal' in ground) return refuse(ground.refusal);
  const { release, root, git, warnings } = ground;
  const mismatch = notBranchVersion(release, version, 'nothing was written');
  if (mismatch) return refuse(mismatch);
  const done = writeRelease(agileDir(dir), version, reviewReads(dir).gitFor, {
    branch: release, current: () => readCurrentBranch(root), tip: () => readBranch(root, release), tagged: (/** @type {string} */ v) => readTag(root, v),
  });
  if (done.ok === false) return refuse({ reason: done.reason, detail: done.detail, hint: done.hint || RECORD_HINTS[done.reason] || 'fix what the detail names, then re-run; nothing was written' });
  const main = releaseBase(git);
  emit({ ok: true, record: done.record, main: main ?? null, warnings });
}

/**
 * The git a release's merge, tag and close ask and do, from the release branch's name and main's. Nothing here checks out a branch (D-06).
 * @param {string} dir @param {{release: string, root: string, git: Record<string, any>, commitDocs: boolean}} ground
 */
function releaseGit(dir, { release, root, git, commitDocs }) {
  const main = releaseBase(git);
  const agile = agileDir(dir);
  const reads = releaseStandingReads(root, agile, { release, main, commitDocs });
  return {
    branch: release, main, commitDocs,
    current: () => readCurrentBranch(root),
    tip: () => readBranch(root, release),
    pin: (/** @type {string} */ version, /** @type {string | null} */ cutAt) => {
      const at = readBranch(root, release);
      return at.ok === false ? at : reads.pin(version, cutAt, at.sha);
    },
    accept: (/** @type {string} */ version, /** @type {string | null} */ cutAt, /** @type {string} */ sha) => {
      const at = readBranch(root, release);
      return at.ok === false ? at : reads.accept(version, cutAt, sha, at.sha);
    },
    recordText: (/** @type {string} */ sha, /** @type {string} */ version) => readFileAt(root, sha, reads.rel(version)),
    // main's commit, read once by the call that merges and handed to every read and to the merge, so they all speak of one commit
    mainTip: () => readMain(root, main, 'merge the release into'),
    standing: (/** @type {string} */ version, /** @type {string | null} */ pin, /** @type {string | undefined} */ mainTip) => (mainTip === undefined ? reads.standing(version, pin) : releaseStanding(root, { mainTip, version, pin })),
    contains: (/** @type {string} */ tip, /** @type {string} */ sha) => commitHolds(root, tip, sha),
    // what git's merge of the pin into main's commit would change, set against what merging the cut would: the paths outside the release's folder the record's stories don't account for
    outside: (/** @type {string} */ mainTip, /** @type {string} */ cutAt, /** @type {string} */ pin, /** @type {string} */ version) =>
      appliedOutside(root, { mainTip, cutAt, pin, version, dir: fromRoot(root, resolve(join(releasesDir(agile), version))) }),
    // the commit is the pin, handed over by name, so the release branch's ref is never read again after it was pinned (D-18); the merge is refused when HEAD is no longer at the main commit the call judged it against
    merge: (/** @type {string} */ sha, /** @type {string} */ version, /** @type {string} */ mainTip) => mergeInto(root, { into: /** @type {string} */ (main), sha, name: release, intoAt: mainTip, subject: `Release ${version}: merge ${release} into ${main}` }),
    makeTag: (/** @type {string} */ version, /** @type {string} */ commit, /** @type {string} */ text) => makeTag(root, version, commit, text),
    tagState: (/** @type {string} */ version) => readTagState(root, version),
    remote: () => branchRemote(root, release),
    remoteTip: (/** @type {string} */ remote) => readRemoteBranch(root, remote, release),
    hasCommit: (/** @type {string} */ sha) => hasCommit(root, sha),
    deleteRemote: (/** @type {string} */ remote, /** @type {string} */ at) => deleteRemoteBranch(root, remote, release, at),
    deleteLocal: (/** @type {string} */ at) => deleteLocalBranch(root, release, at),
  };
}

/**
 * One of the three calls that carry a written release to main and close it (D-16, D-17, D-18): the version is the call's only input, it must be the release branch's, and the repository is checked
 * before the lock is taken. A close that deletes the branch clears both release names, so the next step asks for the next release's version.
 * @param {string} dir @param {string | undefined} version @param {'merge' | 'tag' | 'close'} which
 */
function releaseStepCall(dir, version, which) {
  const nothing = {
    merge: 'nothing was merged',
    tag: 'nothing was tagged',
    close: 'nothing was deleted',
  }[which];
  if (version === undefined) return refuse({ reason: 'missing-flag', detail: `release ${which} needs --version`, hint: `add --version with the release's version, then re-run; ${nothing}` });
  const ground = branchGround(dir);
  if ('refusal' in ground) return refuse(ground.refusal);
  const { release, warnings } = ground;
  const mismatch = notBranchVersion(release, version, nothing);
  if (mismatch) return refuse(mismatch);
  const g = releaseGit(dir, ground);
  const call = {
    merge: mergeRelease,
    tag: tagRelease,
    close: closeRelease,
  }[which];
  const done = call(agileDir(dir), version, g);
  if (done.ok === false) return refuse({ reason: done.reason, detail: done.detail, ...('files' in done ? { files: done.files } : {}), hint: done.hint || RECORD_HINTS[done.reason] || `fix what the detail names, then re-run; ${nothing}` });
  if (which === 'close') {
    const cleared = clearReleaseName(dir);
    if (cleared.ok === false) return refuse(cleared);
  }
  emit({ ...done, warnings });
}

/** The refusal for a version that isn't the one the release branch's name carries, null when it is. @param {string} release @param {string} version @param {string} nothing */
function notBranchVersion(release, version, nothing) {
  const own = releaseVersionOf(release);
  // a version git takes as no tag is the release call's own refusal to make, by name
  if (own === version || (version !== '' && !tagSafeVersion(version))) return null;
  return own === null
    ? { reason: 'release-branch-old-name', detail: `the release branch ${release} isn't named release/v<number>, so it carries no version`,
      hint: `finish or drop what ${release} holds, clear cadence.releaseBranch in local Git config and any git.release_branch_name in this project's settings (config.mjs unset git.release_branch_name), then run /cad-next, which asks for the next version; ${nothing}` }
    : { reason: 'not-the-branch-version', detail: `the release branch ${release} is for ${own}, not ${version}`, hint: `give --version ${own}, then re-run; ${nothing}` };
}

/** @returns {{ok: true} | ({ok: false} & Refusal)} */
function clearReleaseName(dir) {
  const file = join(dir, 'config.json');
  // the project's settings may be in its section of the user's config: the name is cleared where it is held
  const saved = saveProjectSettings(file, (layer) => {
    if (!(isPlainObject(layer?.git) && Object.hasOwn(layer.git, 'release_branch_name'))) return null;
    delete layer.git.release_branch_name;
    return layer;
  });
  if (saved.ok === false) return { ok: false, reason: 'config-unreadable', detail: saved.detail, hint: saved.hint };
  if (saved.where === 'file') {
    let cfg;
    try { cfg = JSON.parse(readFileSync(file, 'utf8')); } catch (e) {
      if (/** @type {any} */ (e)?.code !== 'ENOENT') {
        return { ok: false, reason: 'config-unreadable', detail: `${file} can't be read as JSON`, hint: `repair ${file}, then re-run` };
      }
    }
    if (isPlainObject(cfg?.git) && Object.hasOwn(cfg.git, 'release_branch_name')) {
      delete cfg.git.release_branch_name;
      atomicWrite(file, JSON.stringify(cfg, null, 2) + '\n');
    }
  }
  return setReleaseBranch(dirname(resolve(dir)), null);
}

function releaseBase(git) {
  return isBranchName(git?.base_branch) ? git.base_branch : resolveProtectedBranches(git)[0];
}

/**
 * The lessons of every other sprint's retrospective, read-only (D-14). Refused as `sprint review` is.
 * @param {string} dir @param {string | undefined} id
 */
function lessonsCall(dir, id) {
  if (id === undefined) return refuse({ reason: 'missing-flag', detail: 'sprint lessons needs --id', hint: 'add --id with the sprint number, then re-run; nothing was written' });
  const refused = recordRefusal(dir);
  if (refused) return refuse(refused);
  const got = sprintLessons(agileDir(dir), id);
  if (got.ok === false) return refuse({ reason: got.reason, detail: got.detail, hint: got.hint || RECORD_HINTS[got.reason] || 'fix what the detail names, then re-run; nothing was written' });
  emit(got);
}

/**
 * The retrospective's write (D-18): the payload's three lists, the Evidence the script works out, and one backlog item for each Change next line, in one journaled write. The payload is read
 * only after the project and the ID pass.
 * @param {string} dir @param {string | undefined} id @param {string | undefined} payload
 */
function retroWriteCall(dir, id, payload) {
  const lacking = id === undefined ? '--id' : payload === undefined ? '--payload' : '';
  if (lacking) return refuse({ reason: 'missing-flag', detail: `sprint retro-write needs ${lacking}`, hint: `add ${lacking} with its value, then re-run; nothing was written` });
  const refused = recordRefusal(dir);
  if (refused) return refuse(refused);
  if (!validSprintNumber(/** @type {string} */ (id))) {
    return refuse({ reason: 'bad-id', detail: `${JSON.stringify(id)} is not a sprint number like 1`, hint: 'give --id a sprint number like 1, then re-run; nothing was written' });
  }
  const read = readPayload(/** @type {string} */ (payload));
  if (read.ok === false) return refuse(read.refusal);
  const done = writeRetro(agileDir(dir), /** @type {string} */ (id), read.value, reviewReads(dir).gitFor, retroReads(dir));
  if (done.ok === false) return refuse({ reason: done.reason, detail: done.detail, hint: done.hint || RECORD_HINTS[done.reason] || 'fix what the detail names, then re-run; nothing was written' });
  emit({ ...done, paths: done.paths.map((file) => fromRoot(dirname(resolve(dir)), resolve(file))) });
}

/**
 * The standing rule's write (D-14, D-15): the lesson at --lesson of the sprint's stored retrospective, promoted when its link and the commit cited pass the two tests. The repository is checked
 * first, since the commit test reads it.
 * @param {string} dir @param {Record<string, string | undefined>} f
 */
function promoteCall(dir, f) {
  const lacking = ['--id', '--lesson', '--commit'].find((flag) => f[flag] === undefined);
  if (lacking) return refuse({ reason: 'missing-flag', detail: `sprint promote needs ${lacking}`, hint: `add ${lacking} with its value, then re-run; nothing was written` });
  const refused = recordRefusal(dir);
  if (refused) return refuse(refused);
  const id = /** @type {string} */ (f['--id']);
  if (!validSprintNumber(id)) return refuse({ reason: 'bad-id', detail: `${JSON.stringify(id)} is not a sprint number like 1`, hint: 'give --id a sprint number like 1, then re-run; nothing was written' });
  const root = dirname(resolve(dir));
  const repo = checkRepo(root);
  if (repo.ok === false) return refuse(repo);
  const nested = f['--repo'];
  if (nested !== undefined && !recordedRepo(root, nested)) {
    return refuse({ reason: 'bad-repo', detail: `cannot read nested repository ${nested}`, hint: 'give --repo the directory of the recorded clone' });
  }
  const done = promoteLesson(agileDir(dir), id, /** @type {string} */ (f['--lesson']), /** @type {string} */ (f['--commit']), {
    repo: nested,
    commit: (value) => readCommit(nested ? join(root, nested) : root, value),
    own: (range) => rangeInRepo(root, range),
    copies: (landing) => landedCopies(root, landing),
  });
  if (done.ok === false) return refuse({ reason: done.reason, detail: done.detail, hint: done.hint || RECORD_HINTS[done.reason] || 'fix what the detail names, then re-run; nothing was written' });
  emit({ ...done, paths: done.paths.map((file) => fromRoot(root, resolve(file))) });
}

/**
 * One role's input for one story, composed from the records and written under the folder the caller names, or only checked when it names none. A folder inside
 * the agile one is refused, so a brief never lands among the records.
 * @param {string} dir @param {Record<string, string | undefined>} f
 */
function storyBriefCall(dir, f) {
  const lacking = ['--id', '--sprint', '--role'].find((flag) => f[flag] === undefined);
  if (lacking) return refuse({ reason: 'missing-flag', detail: `story brief needs ${lacking}`, hint: `add ${lacking} with its value, then re-run; nothing was written` });
  const refused = recordRefusal(dir);
  if (refused) return refuse(refused);
  /** @type {Record<string, string | null>} */
  const folders = { '--out-dir': null, '--main-root': null };
  for (const flag of Object.keys(folders)) {
    if (f[flag] === undefined) continue;
    const where = resolve(String(f[flag]));
    let isDir = false;
    try { isDir = statSync(where).isDirectory(); } catch { /* not there */ }
    if (!isDir) return refuse({ reason: 'bad-dir', detail: `${flag} ${where} is not a folder`, hint: 'make the folder first and pass it, then re-run; nothing was written' });
    folders[flag] = where;
  }
  const outDir = folders['--out-dir'];
  if (outDir !== null) {
    const home = realpathSync(agileDir(dir));
    const real = realpathSync(outDir);
    if (real === home || real.startsWith(`${home}${sep}`)) {
      return refuse({ reason: 'out-dir-inside-agile', detail: `--out-dir ${outDir} is inside ${agileDir(dir)}, where only the records live`, hint: 'name a folder outside the agile folder, then re-run; nothing was written' });
    }
  }
  const role = /** @type {string} */ (f['--role']);
  const id = /** @type {string} */ (f['--id']);
  const got = composeStoryInput(agileDir(dir), id, /** @type {string} */ (f['--sprint']), role, folders['--main-root']);
  if (got.ok === false) return refuse({ reason: got.reason, detail: got.detail, hint: got.hint || RECORD_HINTS[got.reason] || 'fix what the detail names, then re-run; nothing was written' });
  let path;
  if (outDir !== null) {
    path = join(outDir, STORY_ROLES[/** @type {keyof typeof STORY_ROLES} */ (role)](id));
    atomicWrite(path, got.text);
  }
  emit({ ok: true, story: id, sprint: Number(f['--sprint']), role, bytes: got.bytes, ...(path !== undefined ? { path } : {}) });
}

/**
 * A story's plan size, read-only (D-19). A ceiling is the caller's own number, never read from config here.
 * @param {string} dir @param {string | undefined} id @param {string | undefined} maxTasks @param {string | undefined} maxBytes
 */
function storySizeCall(dir, id, maxTasks, maxBytes) {
  if (id === undefined) return refuse({ reason: 'missing-flag', detail: 'story size needs --id', hint: 'add --id with the story ID, then re-run; nothing was written' });
  const refused = recordRefusal(dir);
  if (refused) return refuse(refused);
  /** @type {Record<string, number | null>} */
  const ceilings = { '--max-tasks': null, '--max-bytes': null };
  for (const [flag, raw] of [['--max-tasks', maxTasks], ['--max-bytes', maxBytes]]) {
    if (raw === undefined) continue;
    const parsed = requireInt(raw);
    if (parsed.ok === false) return refuse({ reason: 'bad-args', detail: `${flag} must be a whole number, not ${JSON.stringify(raw)}`, hint: `give ${flag} a whole number, or leave it out to size without that ceiling; nothing was read` });
    ceilings[/** @type {string} */ (flag)] = parsed.value;
  }
  const got = storyPlanSize(agileDir(dir), id, ceilings['--max-tasks'], ceilings['--max-bytes']);
  if (got.ok === false) return refuse({ reason: got.reason, detail: got.detail, hint: got.hint || RECORD_HINTS[got.reason] || 'fix what the detail names, then re-run; nothing was written' });
  emit(got);
}

// what the branch calls start from: the agile-path refusal, the answered release branch name and the repository; never reads integration_branch or auto_branch (D-12).
// `named: false` is for a call that works without a release open, which gets a null `release` in place of the unanswered refusal
function branchGround(dir, { named = true } = {}) {
  const refused = recordRefusal(dir);
  if (refused) return { refusal: refused };
  const root = dirname(resolve(dir));
  const { config, layers: files, warnings } = readConfig(dir);
  const layers = releaseLayers(root, files);
  const name = answeredReleaseBranch({ layers });
  const unusable = unusableReleaseBranch({ layers });
  if (unusable !== null) {
    const why = unusable.why === 'protected' ? 'a protected branch (git.protected_branches)' : "one of Cadence's own branch names, or the folder they sit in (cadence/sprint-* and cadence/fix-*)";
    return { refusal: { reason: 'release-branch-unusable', detail: `the release branch is ${JSON.stringify(unusable.name)}, which is ${why}`,
      hint: 'clear cadence.releaseBranch in local Git config and any git.release_branch_name in the settings of this project (config.mjs unset git.release_branch_name), then run /cad-next, which asks for the next version; nothing was written' } };
  }
  if (name === null && named) {
    return { refusal: { reason: 'release-version-unanswered', detail: 'no release is open, so there is no release branch yet',
      hint: 'run /cad-next, which asks for the next release\'s version and makes its branch, then re-run; nothing was written' } };
  }
  const repo = checkRepo(root);
  if (repo.ok === false) return { refusal: repo };
  return { release: name, root, inferred: !isBranchName(files.repo?.git?.release_branch_name), git: config.git || {}, releaseFiles: files.repo?.git?.release_files === true, commitDocs: config.planning?.commit_docs !== false, warnings };
}

/**
 * The open release's branch, release/v<number>, made from main the first time and reused after. With no release open, `--version` names the next one: its branch is made and its name
 * recorded in local Git config. A branch whose version is already tagged is a finished release and is never made again.
 * @param {string} dir @param {string | undefined} version
 */
function releaseBranchCall(dir, version) {
  const ground = branchGround(dir, { named: false });
  if ('refusal' in ground) return refuse(ground.refusal);
  const { root, git, warnings } = ground;
  const opening = ground.release === null;
  if (opening) {
    if (version === undefined) {
      return refuse({ reason: 'release-version-unanswered', detail: 'no release is open, so there is no release branch yet',
        hint: 'ask for the next release\'s version, v then the number, then re-run with --version; nothing was written' });
    }
    if (!releaseVersionOk(version)) {
      return refuse({ reason: 'bad-version', detail: `${JSON.stringify(version)} is not v then the number, as a version git takes as a tag`, hint: 'give --version a version like v1.2.0, then re-run; nothing was written' });
    }
  }
  const release = opening ? `${RELEASE_PREFIX}${version}` : ground.release;
  const own = releaseVersionOf(release);
  if (own === null) return refuse(/** @type {any} */ (notBranchVersion(release, '', 'nothing was made')));
  if (!opening && version !== undefined && version !== own) {
    return refuse({ reason: 'release-open', detail: `the release ${own} is open on ${release}`, hint: `finish ${own} with /cad-release first, then re-run; nothing was made` });
  }
  const tag = readTag(root, own);
  if (tag.ok === false) return refuse(tag);
  if (tag.exists) {
    // the version and branch ride the refusal, so /cad-release can go straight to the close
    return emit({ ok: false, reason: 'release-branch-released', version: own, branch: release, detail: `${own} is already tagged, so ${release} is a finished release and is never made again`,
      hint: opening ? 'give --version a version no tag has used, then re-run; nothing was made' : `run /cad-release, which finishes closing ${own}; nothing was made`, warnings });
  }
  const main = releaseBase(git);
  const got = ensureReleaseBranch(root, release, main, [agileDir(dir), statePath(dir)].map((f) => fromRoot(root, resolve(f))));
  if (got.ok === false) return refuse(got);
  if (got.created || opening || ground.inferred) {
    const named = setReleaseBranch(root, release);
    if (named.ok === false) return refuse(named);
  }
  emit({ ok: true, branch: release, version: own, from: got.from, created: got.created, on_branch: readCurrentBranch(root) === release, warnings });
}

// the sprint's branch at the release branch's commit, recorded in sprint.json; HEAD never moves (D-14, D-15)
function sprintBranchCall(dir, id) {
  if (id === undefined) return refuse({ reason: 'missing-flag', detail: 'sprint branch needs --id', hint: 'add --id with a sprint number, then re-run; nothing was written' });
  if (!validSprintNumber(id)) return refuse({ reason: 'bad-id', detail: `${JSON.stringify(id)} is not a sprint number like 1`, hint: 'give --id a sprint number like 1, then re-run; nothing was written' });
  const ground = branchGround(dir);
  if ('refusal' in ground) return refuse(ground.refusal);
  const { release, root, warnings } = ground;
  const base = readBranch(root, release);
  if (base.ok === false) return refuse(base);
  if (base.sha === null) {
    return refuse({ reason: 'no-release-branch', detail: `the release branch ${release} doesn't exist yet, and this call doesn't make it`,
      hint: 'run agile.mjs release-branch, which /cad-next does before refinement, then re-run; nothing was written' });
  }
  const sprintBranch = `cadence/sprint-${Number(id)}`;
  const taken = (sha) => ({ ok: /** @type {const} */ (false), reason: 'branch-taken',
    detail: `${sprintBranch} exists at ${sha.slice(0, 10)} and the sprint's record doesn't name it, but ${release} is at ${String(base.sha).slice(0, 10)}`,
    hint: `delete or rename the branch ${sprintBranch}, then re-run; nothing was written` });
  const done = recordSprintBranch(agileDir(dir), id, (recorded) => {
    const had = readBranch(root, recorded || sprintBranch);
    if (had.ok === false) return had;
    if (recorded !== '') {
      return had.sha === null ? { ok: false, reason: 'branch-gone', detail: `sprint ${id}'s record names the branch ${recorded}, which no longer exists, so its commits are gone`,
        hint: `restore ${recorded} from a backup or a reflog, or clear the sprint's branch field by hand, then re-run; nothing was written` }
        : { ok: true, branch: recorded, created: false };
    }
    if (had.sha !== null) {
      // D-26: the branch's own copy of the record names it, so it is the sprint's wherever the release branch's tip is, and nothing is written
      const copy = readFileAt(root, had.sha, fromRoot(root, resolve(sprintFile(agileDir(dir), id))));
      if (copy.ok === false) return copy;
      if (copy.text !== null && copyBranchOf(copy.text, id) === sprintBranch) return { ok: true, branch: sprintBranch, created: false, keep: true };
      if (had.sha === base.sha) return { ok: true, branch: sprintBranch, created: false };
      // the release branch may be the only one that committed the name (the branch was made, the record written and committed there): its tip's copy is the third place to look
      const above = readFileAt(root, String(base.sha), fromRoot(root, resolve(sprintFile(agileDir(dir), id))));
      if (above.ok === false) return above;
      return above.text !== null && copyBranchOf(above.text, id) === sprintBranch ? { ok: true, branch: sprintBranch, created: false } : taken(had.sha);
    }
    const made = makeBranch(root, sprintBranch, String(base.sha));
    if (made.ok === false) return made;
    return made.sha === base.sha ? { ok: true, branch: sprintBranch, created: made.created } : taken(made.sha);
  });
  if (done.ok === false) return refuse({ reason: done.reason, detail: done.detail, hint: done.hint || RECORD_HINTS[done.reason] || 'fix what the detail names, then re-run; nothing was written' });
  emit({ ok: true, sprint: Number(id), branch: done.record.branch, release_branch: release, created: done.created, on_branch: readCurrentBranch(root) === done.record.branch, warnings });
}

// what a merge into the release branch answered, as this call's answer: a collision reaches the caller as ok:false with its files
function mergeAnswer(got, base, warnings) {
  if (got.ok === false) return refuse(got);
  emit({ ok: true, ...base, merged: got.merged, commit: got.commit, warnings });
}

// the release branch's commit, or the refusal that says the call doesn't make it
function releaseTip(root, release) {
  const at = readBranch(root, release);
  if (at.ok === false) return at;
  if (at.sha === null) {
    return { ok: /** @type {const} */ (false), reason: 'no-release-branch', detail: `the release branch ${release} doesn't exist yet, and this call doesn't make it`,
      hint: 'run agile.mjs release-branch, which /cad-next does before refinement, then re-run; nothing was written' };
  }
  return at;
}

/**
 * D-32: the backlog combined when the release branch and the sprint's branch both changed it since the sprint's branch left it. Each copy is the one a commit holds, never
 * the working file. `text` is null when only one changed it. @param {string} root @param {string} agile
 * @param {{release: string, tip: string, releaseName: string, sprintName: string}} at `release` is a commit or HEAD
 */
function backlogCombine(root, agile, { release, tip, releaseName, sprintName }) {
  const path = fromRoot(root, resolve(backlogFile(agile)));
  const got = copiesAt(root, { release, tip, path });
  if (got.ok === false) return got;
  const [b, r, s] = [got.shas.base, got.shas.release, got.shas.sprint].map((x) => x.slice(0, 10));
  const done = combineCopies(got.texts, path, { base: `${b}, where ${sprintName} left ${releaseName}`, release: `${releaseName} at ${r}`, sprint: `${sprintName} at ${s}` });
  if (done.ok === false) return { ...done, hint: `fix ${path} on the branch that holds it wrong and commit it there, then re-run; nothing was merged` };
  // a sprint that deleted the backlog holds no order to combine with release's, and a combine would carry on as if it had emptied it
  if (done.text !== null && got.texts.sprint === null) {
    return { ok: /** @type {const} */ (false), reason: 'records-collision', files: [path], detail: `${sprintName} deleted ${path} and ${releaseName} changed it since ${sprintName} left ${releaseName}, so there is no backlog on ${sprintName} to combine with`,
      hint: `put ${path} back on ${sprintName} and commit it there, then re-run; nothing was merged` };
  }
  return done;
}

/**
 * D-32: what an accept's merge settles itself when both branches changed the backlog: the combined backlog, and each record of the sprint's branch that names a renumbered
 * item, written naming its new number. A record the release branch changed as well can't be: git's merge would keep the old number in it, so the call is refused. The answer
 * always names `at`, so a release branch that moves before the merge is refused even when nothing was settled. @param {string} root @param {string} agile
 * @param {{release: string, tip: string, releaseName: string, sprintName: string}} at `release` is the release branch's commit
 */
function backlogSettle(root, agile, at) {
  const combined = backlogCombine(root, agile, at);
  if (combined.ok === false) return combined;
  if (combined.text === null) return { ok: /** @type {const} */ (true), settled: { at: at.release, files: [] }, renumbered: [] };
  const dir = fromRoot(root, resolve(agile));
  const files = [{ path: fromRoot(root, resolve(backlogFile(agile))), text: combined.text }];
  /** @type {string[]} */
  const stale = [];
  if (combined.renumbered.length > 0) {
    const diff = changedPaths(root, { release: at.release, tip: at.tip, dir });
    if (diff.ok === false) return diff;
    for (const p of diff.paths.filter((x) => !x.gone && recordKind(agile, x.path) !== null)) {
      const [mine, was, theirs] = [at.tip, diff.base, at.release].map((sha) => readFileAt(root, sha, `${dir}/${p.path}`));
      if (mine.ok === false) return mine;
      if (was.ok === false) return was;
      if (theirs.ok === false) return theirs;
      if (mine.text === null) continue;
      const text = followRenumbering(agile, p.path, mine.text, combined.renumbered);
      if (text === mine.text) continue;
      if (was.text !== theirs.text) stale.push(`${dir}/${p.path}`);
      else files.push({ path: `${dir}/${p.path}`, text });
    }
  }
  if (stale.length > 0) {
    return { ok: /** @type {const} */ (false), reason: 'records-collision', files: stale, detail: `${at.sprintName} and ${at.releaseName} both changed ${stale.join(', ')} since ${at.sprintName} left ${at.releaseName}, and ${at.sprintName}'s copy names a backlog item the merge renumbers, which git's own merge would leave under its old number`,
      hint: `${at.releaseName} holds its own change to ${stale.length === 1 ? 'that file' : 'those files'}: take it out of ${at.releaseName} (git revert), then re-run; nothing was merged` };
  }
  return { ok: /** @type {const} */ (true), settled: { at: at.release, files }, renumbered: combined.renumbered };
}

/** The sprint number merge-back and catch-up take, or the refusal. @param {string | undefined} id @param {string} call */
function mergeId(id, call) {
  if (id === undefined) return { reason: 'missing-flag', detail: `sprint ${call} needs --id`, hint: 'add --id with a sprint number, then re-run; nothing was merged' };
  if (!validSprintNumber(id)) return { reason: 'bad-id', detail: `${JSON.stringify(id)} is not a sprint number like 1`, hint: 'give --id a sprint number like 1, then re-run; nothing was merged' };
  return null;
}

/**
 * What merge-back and catch-up read first: the accepted sprint and the two branches' tips, or the refusal as `{ refusal }`.
 * @param {string} dir @param {string} id
 */
function acceptedSprint(dir, id) {
  const ground = branchGround(dir);
  if ('refusal' in ground) return { refusal: ground.refusal };
  const { release, root, warnings } = ground;
  const read = readSprint(agileDir(dir), id);
  /** @param {any} r the refusal readSprint answered */
  const unread = (r) => ({ refusal: { reason: r.reason, detail: r.detail, hint: r.hint || RECORD_HINTS[r.reason] || 'fix what the detail names, then re-run; nothing was merged' } });
  // a record that isn't in this worktree may be on the sprint's branch alone, so only that one refusal waits for the branch's copy
  if (read.ok === false && read.reason !== 'no-record') return unread(read);
  // D-10: with the records committed, the outcome is written on the sprint's branch, so the branch's own copy of the record is judged, not the working one
  let sprint = read.ok ? read.record : null;
  const named = sprint?.branch || `cadence/sprint-${Number(id)}`;
  const from = readBranch(root, named);
  if (from.ok === false) return { refusal: from };
  let committed = false;
  if (from.sha !== null) {
    const copy = readFileAt(root, from.sha, fromRoot(root, resolve(sprintFile(agileDir(dir), id))));
    if (copy.ok === false) return { refusal: copy };
    const held = copy.text === null ? null : copyOf(copy.text, id);
    if (held && held.branch === named) { sprint = held; committed = true; }
  }
  if (sprint === null) return unread(read);
  if (sprint.status !== 'in-review' || sprint.review !== 'accepted') {
    return { refusal: { reason: 'not-accepted', detail: `sprint ${id} is ${sprint.status} with review ${sprint.review === '' ? 'none' : sprint.review}${committed ? ` on ${named}` : ''}, and only a sprint in review that was accepted merges back`,
      hint: committed ? `record the outcome with agile.mjs sprint outcome on ${named}, commit it there, then re-run; nothing was merged`
        : 'merge back after the user accepts the sprint in its review; nothing was merged' } };
  }
  if (sprint.branch === '') {
    return { refusal: { reason: 'no-sprint-branch', detail: `sprint ${id}'s record names no branch`,
      hint: 'run agile.mjs sprint branch --id, then re-run; nothing was merged' } };
  }
  const at = releaseTip(root, release);
  if (at.ok === false) return { refusal: at };
  if (from.sha === null) {
    return { refusal: { reason: 'branch-gone', detail: `sprint ${id}'s record names the branch ${sprint.branch}, which doesn't exist`,
      hint: `restore ${sprint.branch} from a backup or a reflog, then re-run; nothing was merged` } };
  }
  return { release, root, warnings, sprint, committed, at: at.sha, tip: from.sha };
}

function mergeBackCall(dir, id) {
  const bad = mergeId(id, 'merge-back');
  if (bad) return refuse(bad);
  const got = acceptedSprint(dir, String(id));
  if ('refusal' in got) return refuse(got.refusal);
  const { release, root, warnings, sprint, committed, at, tip } = got;
  // D-32: with the records committed and both branches having changed the backlog, the merge commit holds the combined one; the texts are for the release branch's commit read here
  const agile = agileDir(dir);
  const combined = committed ? backlogSettle(root, agile, { release: at, tip, releaseName: release, sprintName: sprint.branch }) : { ok: /** @type {const} */ (true), settled: undefined, renumbered: [] };
  if (combined.ok === false) return refuse(combined);
  const done = mergeInto(root, { into: release, sha: tip, name: sprint.branch, settled: combined.settled });
  // D-37: the collision is settled on the sprint's branch, where catch-up brings the release branch in with the backlog combined
  if (done.ok === false && done.reason === 'collision') {
    return refuse({ ...done, hint: `with HEAD on ${sprint.branch}, run agile.mjs sprint catch-up --id ${Number(id)}, which brings ${release} in with the backlog combined and leaves only the other files to settle; nothing was merged` });
  }
  mergeAnswer(done, { sprint: Number(id), branch: sprint.branch, release_branch: release, renumbered: combined.renumbered }, warnings);
}

/**
 * D-37: brings the release branch into the sprint's branch, HEAD on it, with the backlog and the records that name a renumbered item worked out as merge-back works them out.
 * Files git can't merge stay for the user, in an open merge: the backlog is never among them.
 */
function catchUpCall(dir, id) {
  const bad = mergeId(id, 'catch-up');
  if (bad) return refuse(bad);
  const got = acceptedSprint(dir, String(id));
  if ('refusal' in got) return refuse(got.refusal);
  const { release, root, warnings, sprint, committed, at, tip } = got;
  const agile = agileDir(dir);
  const combined = committed ? backlogSettle(root, agile, { release: at, tip, releaseName: release, sprintName: sprint.branch }) : { ok: /** @type {const} */ (true), settled: undefined, renumbered: [] };
  if (combined.ok === false) return refuse(combined);
  // the texts are for the sprint's tip, which is what HEAD must be at here
  const settled = combined.settled && { ...combined.settled, at: tip };
  const done = mergeInto(root, { into: sprint.branch, sha: at, name: release, settled, open: true });
  if (done.ok === false) return refuse(done);
  const open = done.open === true;
  emit({ ok: true, sprint: Number(id), branch: sprint.branch, release_branch: release, merged: done.merged, commit: done.commit, open, files: done.files ?? [],
    ...(done.merged || open ? {} : { detail: `${sprint.branch} already holds ${release}'s tip, so there was nothing to bring in` }), renumbered: combined.renumbered, warnings });
}


// --- the landing of a sent-back sprint's accepted stories (D-06): a start, a pick, a suite call and a finish ---
// no call checks out a branch, so the caller switches between them; the working state is one file git ignores, and no tracked file changes

/** The sprint number a landing call takes, or the refusal. @param {string | undefined} id @param {string} call */
function landingId(id, call) {
  if (id === undefined) return { reason: 'missing-flag', detail: `${call} needs --id`, hint: 'add --id with a sprint number, then re-run; nothing was written' };
  if (!validSprintNumber(id)) return { reason: 'bad-id', detail: `${JSON.stringify(id)} is not a sprint number like 1`, hint: 'give --id a sprint number like 1, then re-run; nothing was written' };
  return null;
}

/** What the pick and the suite call need: the project's records, its repository and its merged config. @param {string} dir */
function landingGround(dir) {
  const refused = recordRefusal(dir);
  if (refused) return { refusal: refused };
  const { config, warnings } = readConfig(dir);
  const root = dirname(resolve(dir));
  const repo = checkRepo(root);
  if (repo.ok === false) return { refusal: repo };
  return { root, config, warnings };
}

/** @param {string | number} id */
const noLanding = (id) => ({ ok: false, reason: 'no-landing', detail: `no landing was started for sprint ${id}`,
  hint: `run agile.mjs sprint landing-start --id ${id} --back <the stories going back>, then re-run; nothing was written` });

/** What a landing's calls answer about it. @param {Record<string, any>} rec @param {string[]} warnings */
function landingAnswer(rec, warnings) {
  return { sprint: rec.sprint, landing_branch: rec.landing_branch || null, release_branch: rec.release_branch, nothing_to_land: rec.landing_branch === '',
    accepted: rec.accepted, going_back: rec.going_back, not_moved: rec.not_moved, warnings };
}

/**
 * D-10: the sprint's record as the commit holds it, when that copy names `branch`; null when the commit holds no such copy, and the caller reads the working record.
 * @param {string} root @param {string} agile @param {string | number} id @param {string} branch @param {string} sha
 */
function sprintAt(root, agile, id, branch, sha) {
  const copy = readFileAt(root, sha, fromRoot(root, resolve(sprintFile(agile, id))));
  if (copy.ok === false) return copy;
  if (copy.text === null) return { ok: /** @type {const} */ (true), held: null };
  // a record that is there and doesn't read is refused, not taken for no record: the landing would judge the wrong stories on the working copy
  const read = copyRead(copy.text, id);
  if (read.problem !== undefined) {
    return { ok: false, reason: 'invalid-record', detail: `${branch} holds ${fromRoot(root, resolve(sprintFile(agile, id)))} at ${sha.slice(0, 10)}, and it ${read.problem}`,
      hint: `fix that record on ${branch} and commit it there, then re-run; nothing was written` };
  }
  return { ok: /** @type {const} */ (true), held: read.record.branch === branch ? read.record : null };
}

/** A story's record as the commit holds it, or the refusal that says the branch committed none. @param {string} root @param {string} agile @param {string} sha @param {string} branch @param {string} story */
function storyAt(root, agile, sha, branch, story) {
  const copy = readFileAt(root, sha, fromRoot(root, resolve(storyRecord(agile, story))));
  if (copy.ok === false) return copy;
  const held = copy.text === null ? null : copyStoryOf(copy.text, story);
  if (held === null) {
    return { ok: false, reason: 'no-record', detail: `${branch} holds no valid record of ${story}, which its sprint lists`,
      hint: `commit the sprint's records on ${branch}, then re-run; nothing was written` };
  }
  return { ok: /** @type {const} */ (true), record: held };
}

/**
 * The finish force-deletes the sprint's branch, so a landing takes only the one Cadence makes for it, `cadence/sprint-<n>` as sprintBranchCall spells it, and never a protected branch.
 * @param {string | number} id @param {string} name @param {string[]} protectedNames @param {string} when what the call has not done yet
 */
function ownBranchRefusal(id, name, protectedNames, when) {
  if (name === `cadence/sprint-${Number(id)}` && !protectedNames.includes(name)) return null;
  return { ok: /** @type {const} */ (false), reason: 'not-sprint-branch', detail: `the landing's sprint branch is ${name}, and a landing takes only the sprint's own branch, cadence/sprint-${Number(id)}, which is not a protected branch`,
    hint: `fix the branch the sprint's record names, or remove the landing, then re-run; nothing was ${when}` };
}

function landingFindings(agile, id, root, tip, branch, accepted, byId) {
  if (!accepted.length) return null;
  if (tip && readCurrentBranch(root) !== branch) {
    const dir = fromRoot(root, resolve(storyRecordsDir(sprintFile(agile, id))));
    const stored = sprintReviewsAt(root, tip, dir);
    if (!stored.ok) return stored;
    if (stored.files.length) {
      const history = historyRanks(root, tip);
      if (!history.ok) return history;
      stored.files.sort((a, b) => history.rank.get(a.change) - history.rank.get(b.change));
      const heads = [...history.rank.keys()];
      const ranges = Object.values(byId).flatMap((s) => s.range);
      const found = committedDiffs(stored.files, (head, repo) => repo
        ? ranges.reduce((order, r, i) => r.repo === repo && r.last.startsWith(head) ? i : order, -1)
        : heads.findIndex((sha) => sha.startsWith(head)));
      if (!found.ok) return found;
      if (found.fires.length) return blockingFinding(found.fires, accepted, byId);
    }
  }
  const review = readSprintReview(agile, id);
  if (review.ok === false) return tip && review.reason === 'no-record' ? null : review;
  const bad = review.unreadable.find((r) => !r.story && (r.path.endsWith('sprint.json.records') || /(?:REVIEW|ADJUDICATION)-diff-[a-f0-9]{7,}-[a-f0-9]{7,}/i.test(r.path)));
  if (bad) return { ok: false, reason: 'invalid-record', detail: `${bad.path} ${bad.detail}`, hint: 'repair the sprint review before landing' };
  return blockingFinding(review.sprint_fires, accepted, byId);
}

/** @param {{id: string, named: string[], root: string, release: string, relTip: string, agile: string, protectedNames: string[]}} c @param {Record<string, any> | null} had */
function landingStart(c, had) {
  const { id, named, root, release, relTip, agile, protectedNames } = c;
  // a record that isn't in this worktree may be on the sprint's branch alone, so only that one refusal waits for the branch's copy
  const read = readSprint(agile, id);
  if (read.ok === false && read.reason !== 'no-record') return read;
  const branch = (read.ok && read.record.branch) || `cadence/sprint-${Number(id)}`;
  const from = readBranch(root, branch);
  if (from.ok === false) return from;
  let rec = read.ok ? read.record : null;
  let committed = false;
  if (from.sha !== null) {
    const got = sprintAt(root, agile, id, branch, from.sha);
    if (got.ok === false) return got;
    if (got.held) { rec = got.held; committed = true; }
  }
  if (rec === null) return read;
  for (const story of named) {
    const refused = sentBackRefusal(rec, story);
    if (refused) return committed ? { ...refused, hint: `record the outcome with agile.mjs sprint outcome on ${branch} and commit it there first, then re-run; nothing was written` } : refused;
  }
  if (rec.branch === '') return { ok: false, reason: 'no-sprint-branch', detail: `sprint ${id}'s record names no branch`, hint: 'run agile.mjs sprint branch --id, then re-run; nothing was written' };
  const foreign = ownBranchRefusal(id, rec.branch, protectedNames, 'written');
  if (foreign) return foreign;
  if (from.sha === null) {
    return { ok: false, reason: 'branch-gone', detail: `sprint ${id}'s record names the branch ${rec.branch}, which doesn't exist`,
      hint: `restore ${rec.branch} from a backup or a reflog, then re-run; nothing was written` };
  }
  /** @type {Record<string, any>} */
  const byId = {};
  for (const story of rec.stories) {
    const got = committed ? storyAt(root, agile, from.sha, branch, story) : readStory(agile, story);
    if (got.ok === false) return got;
    byId[story] = got.record;
  }
  const held = rec.stories.filter((story) => byId[story].held && byId[story].status !== 'done');
  const back = storiesGoingBack(byId, [...named, ...held]);
  const accepted = rec.stories.filter((/** @type {string} */ s) => !back.includes(s));
  const blocked = landingFindings(agile, id, root, committed ? from.sha : null, branch, accepted, byId);
  if (blocked) return blocked;
  const clones = nestedCommits(root, Object.values(byId));
  if (!clones.ok) return clones;
  const name = `cadence/sprint-${Number(id)}-landing`;
  // the same stories again answer as the first start did and write nothing, once the branch and the picks are still the ones that start read
  const again = had !== null && JSON.stringify(had.going_back) === JSON.stringify(back);
  const startOver = (/** @type {string} */ what) => ({ ok: false, reason: 'landing-moved', detail: `${what} since the first landing-start for these stories read it, so what it saved is no longer what would land`,
    hint: `drop the landing with agile.mjs sprint landing-drop --id ${id} and start it again with agile.mjs sprint landing-start --id ${id} --back ${back.join(',')}; nothing was written` });
  if (again && from.sha !== had.sprint_tip) return startOver(`${rec.branch} is at ${from.sha.slice(0, 10)}, and it was at ${had.sprint_tip.slice(0, 10)}`);
  if (!again && had !== null && had.landing_branch !== '') {
    const at = readBranch(root, had.landing_branch);
    if (at.ok === false) return at;
    if (at.sha !== null && at.sha !== had.landing_base) {
      return { ok: false, reason: 'landing-moved', detail: `${had.landing_branch} has moved off ${had.landing_base.slice(0, 10)}, where the start made it, so the stories going back can't change`,
        hint: `finish the landing, or with HEAD on ${had.landing_branch} run git reset --hard ${had.landing_base}, then re-run; nothing was written` };
    }
  }
  /** @type {Record<string, string[]>} */
  const picks = {};
  /** @type {Record<string, number>} */
  const rank = {};
  // a clone's commits are no commits of this repository, so only the entries naming no clone are picked
  const ownOf = (/** @type {string} */ s) => byId[s].range.filter((/** @type {{repo?: string}} */ r) => r.repo === undefined);
  // a story whose build made no commit, or made them only in a clone, has nothing to pick, and the record says so (D-33)
  const landable = accepted.filter((/** @type {string} */ s) => !(ownOf(s).length === 0 && (byId[s].no_commit || byId[s].range.length > 0)));
  if (landable.length) {
    const gone = landable.filter((/** @type {string} */ s) => byId[s].range.length === 0);
    if (gone.length) {
      return { ok: false, reason: 'no-range', detail: `${gone.join(', ')} ${gone.length === 1 ? 'has' : 'have'} no recorded commit range, so what to cherry-pick isn't known`,
        hint: 'a story\'s build records its range; fill it in or send the story back, then re-run; nothing was written' };
    }
    const hist = historyRanks(root, from.sha);
    if (hist.ok === false) return hist;
    /** @type {string[]} */
    const bad = [];
    for (const story of landable) {
      /** @type {{first: string, last: string}[]} */
      const ranges = ownOf(story);
      picks[story] = [];
      for (const [i, range] of ranges.entries()) {
        const at = ranges.length > 1 ? `${story} (range ${i + 1})` : story;
        if (range.last === '') { bad.push(`${at}: its build hasn't come back, so the range is still open`); break; }
        const got = readRange(root, from.sha, range);
        if ('why' in got) { bad.push(`${at}: ${got.why}`); break; }
        if (got.ok === false) return got;
        picks[story].push(...got.picks);
      }
      rank[story] = hist.rank.get(ranges[0].last.toLowerCase()) ?? 0;
    }
    if (bad.length) {
      return { ok: false, reason: 'bad-range', detail: `a story's recorded range can't be cherry-picked: ${bad.join('; ')}`,
        hint: 'fix the range the story recorded, or send the story back, then re-run; nothing was written' };
    }
  }
  const order = buildOrder(landable, byId, rank).map((story) => ({ story, picks: picks[story] }));
  if (again && JSON.stringify(order.map((a) => [a.story, a.picks])) !== JSON.stringify(had.accepted.map((/** @type {{story: string, picks: string[]}} */ a) => [a.story, a.picks]))) {
    return startOver(`the commits the stories to land would pick have changed`);
  }
  if (again) return { ok: true, record: undefined, was: had };
  const made = { sprint: Number(id), release_branch: release, landing_branch: '', landing_base: '', sprint_branch: rec.branch, sprint_tip: from.sha,
    going_back: back, accepted: /** @type {{story: string, picks: string[]}[]} */ ([]), picked_tip: '', passed: '', failure: '', not_moved: clones.not_moved };
  // the ignore line goes in before the file is made, so the file is never there unignored
  const ignored = ignoreLandingFiles(root, fromRoot(root, landingGlob(resolve(agile))));
  if (ignored.ok === false) return ignored;
  if (landable.length) {
    const taken = (/** @type {string} */ sha) => ({ ok: false, reason: 'branch-taken', detail: `${name} exists at ${sha.slice(0, 10)}, and ${release} is at ${relTip.slice(0, 10)}`,
      hint: `delete or rename the branch ${name}, then re-run; nothing was written` });
    const there = readBranch(root, name);
    if (there.ok === false) return there;
    let base = there.sha;
    if (base !== null) {
      // a landing branch an earlier start made stays at the commit it was made at, whatever the release branch did since
      if (base !== (had !== null && had.landing_branch === name ? had.landing_base : relTip)) return taken(base);
    } else {
      const branch = makeBranch(root, name, relTip);
      if (branch.ok === false) return branch;
      base = branch.sha;
      if (base !== relTip) return taken(base);
    }
    made.landing_branch = name;
    made.landing_base = base;
    made.accepted = order;
  }
  return { ok: true, record: made, was: made };
}

/**
 * A story's commit range (D-23, D-25, D-30): the pair of commits a build made, or the start or close of a main-tree build's open range. It reads no
 * config and needs no release branch name, only the records and the repository. The call's form is judged before anything is read.
 * With `--repo` the commits are a nested clone's: judged against the commit the clone has checked out, by reads that make no ref, move no HEAD and merge nothing there.
 * A call without it also answers `repos`, the nested clones the story's files reach, which the build makes the same call for with `--repo`.
 * @param {string} dir @param {{id: string | undefined, first: string | undefined, last: string | undefined, start: boolean, expectFirst: string | undefined, expectToken: string | undefined, repo: string | undefined}} f
 */
function storyRangeCall(dir, f) {
  const nothing = 'then re-run; nothing was written';
  if (f.id === undefined) return refuse({ reason: 'missing-flag', detail: 'story range needs --id', hint: `add --id with a story ID, ${nothing}` });
  if (!validStoryId(f.id)) return refuse({ reason: 'bad-id', detail: `${JSON.stringify(f.id)} is not a story ID like ST-1`, hint: `give --id a story ID like ST-1, ${nothing}` });
  const form = f.start ? 'start' : f.first !== undefined && f.last !== undefined ? 'pair' : f.last !== undefined ? 'close' : '';
  if (form === '' || (f.start && (f.first !== undefined || f.last !== undefined)) || (f.first !== undefined && f.last === undefined) || ((f.expectFirst !== undefined || f.expectToken !== undefined) && form !== 'close')) {
    return refuse({ reason: 'range-form', detail: 'story range takes --start, or --last alone (with --expect-first and --expect-token, if wanted), or --first with --last',
      hint: `give one of those, ${nothing}` });
  }
  const refused = recordRefusal(dir);
  if (refused) return refuse(refused);
  const root = dirname(resolve(dir));
  const repo = checkRepo(root);
  if (repo.ok === false) return refuse(repo);
  // the value reaches `git -C`, so it is a nested repository's own directory as `nestedRepoOf` answers it, or nothing is read
  const clone = f.repo === undefined ? null : nestedRepoOf(root, `${f.repo}/`);
  if (clone !== null && (clone.ok === false || clone.repo !== f.repo)) {
    return refuse({ reason: 'bad-repo', detail: clone.ok === false ? `git couldn't say whether ${JSON.stringify(f.repo)} is an ignored nested repository: ${clone.detail}` : `${JSON.stringify(f.repo)} is not the root-relative directory of a nested repository the project ignores`,
      hint: `give --repo the directory of an ignored clone inside the project, like tests, ${nothing}` });
  }
  const done = recordStoryRange(agileDir(dir), f.id, { start: f.start, first: f.first, last: f.last, expectFirst: f.expectFirst, expectToken: f.expectToken, ...(f.repo === undefined ? {} : { repo: f.repo }) },
    f.repo === undefined ? {
      tip: (branch) => readBranch(root, branch), commit: (value) => readCommit(root, value),
      read: (tip, range) => readRange(root, tip, range), line: (range) => rangeLine(root, range), subjects: (tip, range) => rangeSubjects(root, tip, range),
    } : cloneRangeGit(join(root, f.repo), f.repo, f.start));
  if (done.ok === false) return refuse({ reason: done.reason, detail: done.detail, hint: done.hint || RECORD_HINTS[done.reason] || `fix what the detail names, ${nothing}` });
  // the clones a build reaches are the ones the story's files sit in, as `sprint wave` reads them; git failing to say reads as reaching the directory it names
  const repos = f.repo !== undefined ? undefined : [...new Set(/** @type {string[]} */ (done.record.files).flatMap((file) => { const r = nestedRepoOf(root, file); return r.repo === null ? [] : [r.repo]; }))];
  emit({ ok: true, record: done.record, unmarked: done.unmarked, ...(repos === undefined ? {} : { repos }) });
}

/**
 * The reads a range call for a nested clone hands `recordStoryRange`, all made in the clone and read-only. The tip is the commit the clone has checked out, not a sprint branch, and a
 * commit that tip doesn't hold is refused in the clone's own words before `readRange` words it as the sprint's branch.
 * A start in a clone whose checked-out branch has no commit yet is refused in its own words: a range has no first commit to start from.
 * @param {string} at the clone's directory @param {string} repo its root-relative name @param {boolean} start the call is a start
 */
function cloneRangeGit(at, repo, start) {
  return {
    tip: () => {
      const head = headCommit(at);
      if (head.ok || !start || !unbornBranch(at)) return head;
      return { ok: /** @type {const} */ (false), reason: 'clone-no-commit', detail: `${repo}'s checked-out branch has no commit yet, so a range has no first commit to start from`,
        hint: `make a first commit in ${JSON.stringify(repo)}, then re-run; nothing was written` };
    }, commit: (/** @type {string} */ value) => readCommit(at, value), line: (/** @type {{first: string, last: string}} */ range) => rangeLine(at, range),
    subjects: (/** @type {string} */ tip, /** @type {{first: string, last: string}} */ range) => rangeSubjects(at, tip, range),
    read: (/** @type {string} */ tip, /** @type {{first: string, last: string}} */ range) => {
      for (const sha of [range.first, range.last]) {
        const held = commitHolds(at, tip, sha);
        if (held.ok === false) return held;
        if (!held.held) return { ok: false, why: `${repo}'s checked-out branch doesn't hold ${sha.slice(0, 10)}` };
      }
      return readRange(at, tip, range);
    },
  };
}

/** Whether HEAD names a branch with no ref yet. A broken ref file, a HEAD git can't read and any other git failure are not that. @param {string} at */
function unbornBranch(at) {
  const named = boundedRun('git', ['symbolic-ref', '-q', 'HEAD'], { cwd: at, timeout: CHILD_TIMEOUT_MS });
  const ref = named.stdout.trim();
  if (!named.ok || ref === '') return false;
  // `for-each-ref` skips a ref it can't read, so a loose ref file that exists is a broken ref and not an unborn branch
  const held = boundedRun('git', ['for-each-ref', '--format=%(refname)', ref], { cwd: at, timeout: CHILD_TIMEOUT_MS });
  const loose = boundedRun('git', ['rev-parse', '--git-path', ref], { cwd: at, timeout: CHILD_TIMEOUT_MS });
  if (!held.ok || held.stdout.trim() !== '' || !loose.ok) return false;
  try { lstatSync(resolve(at, loose.stdout.trim())); return false; } catch { return true; }
}

/** @param {string} dir @param {string | undefined} id @param {string | undefined} back */
function landingStartCall(dir, id, back) {
  const bad = landingId(id, 'sprint landing-start');
  if (bad) return refuse(bad);
  if (back === undefined) {
    return refuse({ reason: 'missing-flag', detail: 'sprint landing-start needs --back', hint: 'add --back with the stories going back, like ST-1,ST-2, then re-run; nothing was written' });
  }
  const named = [...new Set(back.split(',').map((s) => s.trim()).filter((s) => s !== ''))];
  if (!named.length) return refuse({ reason: 'no-stories', detail: 'the call names no story going back', hint: 'give --back at least one story, like ST-1, then re-run; nothing was written' });
  const wrong = named.find((s) => !validStoryId(s));
  if (wrong !== undefined) return refuse({ reason: 'bad-id', detail: `${JSON.stringify(wrong)} is not a story ID like ST-1`, hint: 'give --back story IDs like ST-1,ST-2, then re-run; nothing was written' });
  const ground = branchGround(dir);
  if ('refusal' in ground) return refuse(ground.refusal);
  const { release, root, git, warnings } = ground;
  const at = releaseTip(root, release);
  if (at.ok === false) return refuse(at);
  const agile = agileDir(dir);
  const protectedNames = resolveProtectedBranches(git);
  const done = updateLanding(agile, /** @type {string} */ (id), (had) => landingStart({ id: /** @type {string} */ (id), named, root, release, relTip: String(/** @type {{sha?: string}} */ (at).sha), agile, protectedNames }, had));
  if (!done.ok && done.reason === 'open-finding') return emit(done);
  if (done.ok === false) return refuse({ reason: done.reason, detail: done.detail, ...(done.files ? { files: done.files } : {}), hint: done.hint || RECORD_HINTS[done.reason] || 'fix what the detail names, then re-run; nothing was written' });
  emit({ ok: true, ...landingAnswer(done.was, warnings) });
}

/** @param {string} dir @param {string | undefined} id @param {boolean} settled the picks were settled by hand on the landing branch (D-28) */
function landingPickCall(dir, id, settled) {
  const bad = landingId(id, 'sprint landing-pick');
  if (bad) return refuse(bad);
  const ground = landingGround(dir);
  if ('refusal' in ground) return refuse(ground.refusal);
  const { root, warnings } = ground;
  const done = updateLanding(agileDir(dir), /** @type {string} */ (id), (had) => {
    if (had === null) return noLanding(/** @type {string} */ (id));
    if (settled && had.landing_branch === '') {
      return { ok: false, reason: 'nothing-to-land', detail: `sprint ${id}'s landing has no landing branch, so no pick was settled`, hint: 'run agile.mjs sprint landing-pick --id without --settled; nothing was recorded' };
    }
    if (had.landing_branch === '') return { ok: true, picked: 0, tip: null, was: had };
    // a pick already recorded is answered as the plain call answers it
    const got = settled && had.picked_tip === '' ? settledOnto(root, { branch: had.landing_branch, base: had.landing_base, picks: had.accepted.flatMap((a) => a.picks.map((sha) => ({ sha, story: a.story }))) })
      : pickOnto(root, { branch: had.landing_branch, base: had.landing_base, done: had.picked_tip, picks: had.accepted.flatMap((/** @type {{picks: string[]}} */ a) => a.picks) });
    if (got.ok === false) return got;
    return { ok: true, picked: got.picked, tip: got.tip, was: had, record: had.picked_tip === '' ? { ...had, picked_tip: got.tip } : undefined };
  });
  if (done.ok === false) return refuse({ reason: done.reason, detail: done.detail, ...(done.files ? { files: done.files } : {}), hint: done.hint || RECORD_HINTS[done.reason] || `fix what the detail names, then re-run; nothing was ${settled ? 'recorded' : 'picked'}` });
  emit({ ok: true, ...landingAnswer(done.was, warnings), picked: done.picked, tip: done.tip });
}

/** @param {string} dir @param {string | undefined} id */
async function landingSuiteCall(dir, id, retry) {
  const bad = landingId(id, 'sprint landing-suite');
  if (bad) return refuse(bad);
  const ground = landingGround(dir);
  if ('refusal' in ground) return refuse(ground.refusal);
  const { root, config, warnings } = ground;
  const agile = agileDir(dir);
  const sprint = /** @type {string} */ (id);
  const output_file = fromRoot(root, resolve(landingOutFile(agile, sprint)));
  const gate = updateLanding(agile, sprint, (had) => {
    if (had === null) return noLanding(sprint);
    if (had.landing_branch === '') return { ok: true, was: had, command: null };
    if (had.failure && !retry) {
      return { ok: false, reason: had.failure, detail: `the suite failed on ${had.landing_branch} and has not been retried`,
        hint: `ask whether to retry with agile.mjs sprint landing-suite --id ${sprint} --retry or drop the landing` };
    }
    const stop = (/** @type {string} */ reason, /** @type {string} */ detail, /** @type {string} */ hint) => ({ ok: false, reason, detail, hint: `${hint}; nothing was run` });
    if (had.picked_tip === '') return stop('pick-not-done', `no pick has finished on ${had.landing_branch}, and the suite proves only what the pick made`, `run agile.mjs sprint landing-pick --id ${sprint} with HEAD on ${had.landing_branch}, then re-run`);
    const wrong = onLandingBranch(root, had.landing_branch, 'suite', 'run');
    if (wrong.ok === false) return wrong;
    const head = headCommit(root);
    if (head.ok === false) return head;
    if (head.sha !== had.picked_tip) {
      return stop('pick-not-done', `HEAD is at ${head.sha.slice(0, 10)}, and the pick left ${had.landing_branch} at ${had.picked_tip.slice(0, 10)}`, `run agile.mjs sprint landing-pick --id ${sprint}, which says where ${had.landing_branch} should be, then re-run`);
    }
    const dirty = dirtyTracked(root, 'run');
    if (dirty.ok === false) return dirty;
    // the verifier's rule for a clean checkout: a file only this working tree holds could be what the picked code needs, and a pass here would not be the branch's
    const loose = untrackedOutside(root, relative(root, resolve(dir)).split(sep).join('/'), 'run');
    if (loose.ok === false) return loose;
    const command = config.workflow?.test_command;
    if (typeof command !== 'string' || command.trim() === '') {
      return stop('no-command', 'workflow.test_command is not set in the user-global config, and the landing runs only that', 'set it with config.mjs set --global workflow.test_command="<the command that runs your tests>", then re-run');
    }
    // a pass from an earlier run is gone before this one starts, so the last run is the one that counts
    return { ok: true, was: had, command, record: had.passed === '' ? undefined : { ...had, passed: '' } };
  });
  if (gate.ok === false) return refuse({ reason: gate.reason, detail: gate.detail, ...(['suite-failed', 'suite-killed'].includes(gate.reason) ? { output_file } : {}), hint: gate.hint || RECORD_HINTS[gate.reason] || 'fix what the detail names, then re-run; nothing was run' });
  if (gate.command === null) return emit({ ok: true, ...landingAnswer(gate.was, warnings), commit: null });
  const branch = gate.was.landing_branch;
  // D-35: what the command printed stays in a file of the landing's own, so the review can show a failure; the ignore line goes in before the file is made
  const ignored = ignoreLandingFiles(root, fromRoot(root, landingOutGlob(resolve(agile))));
  if ('reason' in ignored) return refuse(ignored);
  const ran = await runSuite(root, gate.command, landingOutFile(agile, sprint));
  if (ran.ran === false) {
    return refuse({ reason: 'suite-not-run', detail: `the test command couldn't be started: ${ran.detail}`, hint: `check workflow.test_command, then run it on ${branch}; no pass was recorded` });
  }
  if (ran.killed || ran.code !== 0) {
    const failure = ran.killed ? 'suite-killed' : 'suite-failed';
    const saved = updateLanding(agile, sprint, (had) => {
      if (had?.picked_tip !== gate.was.picked_tip) return { ok: false, reason: 'stale-run', detail: 'the landing changed while the suite ran' };
      return { ok: true, record: { ...had, passed: '', failure } };
    });
    if (!saved.ok) return refuse({ reason: saved.reason, detail: saved.detail, output_file, hint: 'check the landing before retrying the failed suite' });
  }
  if (ran.killed) {
    return refuse({ reason: 'suite-killed', detail: `the test command ran past its ${ran.bound / 1000} s bound and was stopped`, output_file,
      hint: `run the command on ${branch} to see why it runs so long; no pass was recorded` });
  }
  if (ran.code !== 0) {
    return refuse({ reason: 'suite-failed', detail: `the test command ${ran.code === null ? `was stopped by ${ran.signal}` : `exited ${ran.code}`}`, output_file,
      hint: `run the command on ${branch} to see what failed; no pass was recorded` });
  }
  // the suite ran outside every lock, so the tree may have changed under it: a pass is recorded only while HEAD is still the picked commit on the landing branch with no tracked change.
  // A switch away and back during the run isn't seen: full isolation would need a worktree of its own, which this check doesn't build.
  const stale = (/** @type {string} */ detail) => refuse({ reason: 'stale-run', detail: `${detail} while the suite ran, so its pass is not recorded`,
    hint: `put ${branch} back at ${gate.was.picked_tip.slice(0, 10)} with a clean tree and run agile.mjs sprint landing-suite --id ${sprint} again; no pass was recorded` });
  const after = onLandingBranch(root, branch, 'suite', 'recorded');
  if (after.ok === false) return stale(`HEAD left ${branch}`);
  const now = headCommit(root);
  if (now.ok === false) return refuse(/** @type {any} */ (now));
  if (now.sha !== gate.was.picked_tip) return stale(`HEAD moved to ${now.sha.slice(0, 10)}`);
  const changed = dirtyTracked(root, 'recorded');
  if (changed.ok === false) return changed.reason === 'dirty-tree' ? stale('a tracked file changed') : refuse(/** @type {any} */ (changed));
  // the suite ran outside every lock, so the landing may have been reset and picked again meanwhile: a pass is written only for the tip it ran on
  const written = updateLanding(agile, sprint, (had) => {
    if (had === null) return { ok: true };
    if (had.picked_tip !== gate.was.picked_tip || had.passed !== '' || had.failure !== gate.was.failure) {
      return { ok: false, reason: 'stale-run', detail: `the landing moved while the suite ran on ${gate.was.picked_tip.slice(0, 10)}, so its pass is not recorded`,
        hint: `run agile.mjs sprint landing-suite --id ${sprint} again on the landing's new tip; no pass was recorded` };
    }
    return { ok: true, record: { ...had, passed: had.picked_tip, failure: '' } };
  });
  if (written.ok === false) return refuse({ reason: written.reason, detail: written.detail, hint: written.hint || RECORD_HINTS[written.reason] || 'the suite passed but its pass could not be recorded; re-run' });
  emit({ ok: true, ...landingAnswer(gate.was, warnings), commit: gate.was.picked_tip });
}

/** @param {string} dir @param {string | undefined} id */
function landingFinishCall(dir, id) {
  const bad = landingId(id, 'sprint landing-finish');
  if (bad) return refuse(bad);
  const ground = branchGround(dir);
  if ('refusal' in ground) return refuse(ground.refusal);
  underFinishLock(dir, /** @type {string} */ (id), 'finish', () => finishWriting(dir, id, ground));
}

/**
 * A landing's finish and its drop never run together: the finish holds this lock from its gate to its last step, and the drop is refused while it is held. It is the
 * outermost lock of both (the agile lock, then the merge lock, inside it), and no step inside either takes it again. A landing that was never started has no agile
 * folder to hold it in, and has no drop to race.
 * @param {string} dir @param {string} sprint @param {'finish' | 'drop'} call @param {() => void} fn
 */
function underFinishLock(dir, sprint, call, fn) {
  const agile = agileDir(dir);
  if (lstatOf(agile) === null) return fn();
  const held = withPlanningFileLock(join(agile, `landing-${Number(sprint)}-finish`), fn, 'finish-running');
  if (held.ok === false) {
    refuse(call === 'drop'
      ? { reason: held.reason, detail: `sprint ${sprint}'s landing finish is running: ${held.detail}`, hint: 'the finish is what is left: wait for it, or delete the lock file if its run died, then re-run; nothing was dropped' }
      : { reason: held.reason, detail: `sprint ${sprint}'s landing is being finished or dropped: ${held.detail}`, hint: 'wait for that call, or delete the lock file if its run died, then re-run; nothing was merged' });
  }
}


/** @param {string} dir @param {string | undefined} id @param {any} ground what `branchGround` answered, without a refusal */
function finishWriting(dir, id, ground) {
  const { release, root, git, warnings } = ground;
  const protectedNames = resolveProtectedBranches(git);
  const agile = agileDir(dir);
  const agileFrom = fromRoot(root, resolve(agile));
  const sprint = /** @type {string} */ (id);
  // everything the call checks is what the start, the pick and the suite call wrote to the working file: no commit and no story is passed in
  const gate = updateLanding(agile, sprint, (had) => {
    if (had === null) return noLanding(sprint);
    const stop = (/** @type {string} */ reason, /** @type {string} */ detail, /** @type {string} */ hint) => ({ ok: false, reason, detail, hint: `${hint}; nothing was merged` });
    // the merge goes only into the branch the start was made for
    if (had.release_branch !== release) {
      return stop('wrong-release-branch', `the landing was started for ${had.release_branch}, and the open release branch here is ${release}`,
        `run the finish where the open release branch is ${had.release_branch}, or drop the landing with agile.mjs sprint landing-drop --id ${sprint} and start it again`);
    }
    // a landing file that holds another name never reaches the delete at the end
    const foreign = ownBranchRefusal(sprint, had.sprint_branch, protectedNames, 'merged');
    if (foreign) return foreign;
    const on = readCurrentBranch(root);
    if (on !== release) return stop('wrong-branch', `HEAD is on ${on || 'no branch'}, and the landing's finish runs on ${release}`, `run git switch --no-overwrite-ignore ${release}, then re-run`);
    // the finish reads the commit the start pinned, so a fix made on the sprint's branch since is seen only by a landing started again
    const pinned = (/** @type {any} */ r) => ({ ...r, hint: `the finish reads ${had.sprint_branch} at ${had.sprint_tip.slice(0, 10)}, where the start pinned it, so a commit made there since isn't seen: fix it on ${had.sprint_branch}, then start the landing over by removing ${landingFile(agile, sprint)}${had.landing_branch === '' ? '' : ` and the branch ${had.landing_branch}`} and running agile.mjs sprint landing-start --id ${sprint} --back ${had.going_back.join(',')}; nothing was merged` });
    // D-10: when the commit the start read holds the sprint's own copy of its record, that copy is what the finish judges and carries (D-30)
    const copy = sprintAt(root, agile, sprint, had.sprint_branch, had.sprint_tip);
    if (copy.ok === false) return copy.reason === 'invalid-record' ? pinned(copy) : copy;
    const carry = copy.held !== null;
    const listed = copy.held ? { ok: true, record: copy.held } : readSprint(agile, sprint);
    if (listed.ok === false) return listed;
    // the stories move back through a call that makes this check, so a landing whose stories it couldn't move is never merged
    for (const story of had.going_back) {
      const refused = copy.held ? sentBackRefusal(copy.held, story) : sendBackRefusal(agile, story, sprint);
      if (refused) return { ...refused, hint: refused.hint || 'a sprint in review with the outcome sent-back is what a landing finishes, so put the sprint back, then re-run; nothing was merged' };
    }
    const stories = listed.record.stories;
    // D-30: the checks on the carry, all before the merge and before anything is written, so a refusal never leaves the merge made
    const inAgile = (/** @type {string} */ file) => relative(resolve(agile), resolve(file)).split(sep).join('/');
    const open = (/** @type {string | null} */ sha) => {
      if (!carry) return { ok: true, was: had, sha, stories, carry, changed: null, renumbered: [] };
      const both = changedByBoth(root, { tip: had.sprint_tip, dir: agileFrom });
      if (both.ok === false) return both;
      // D-32: the backlog is the one file both branches may have changed; any other is D-30's stop
      const backlogPath = inAgile(backlogFile(agile));
      const others = both.files.filter((f) => f !== backlogPath);
      if (others.length > 0) {
        const files = others.map((f) => join(agileFrom, f));
        return { ok: false, reason: 'records-collision', files, detail: `${had.sprint_branch} and ${release} both changed ${files.join(', ')} since ${had.sprint_branch} left ${release}, and the landing would write over ${release}'s change`,
          hint: `${release} holds its own change to ${files.length === 1 ? 'that file' : 'those files'}: take it out of ${release} (git revert), then re-run, which goes on once ${release} no longer does; nothing was merged` };
      }
      const combined = both.files.includes(backlogPath) ? backlogCombine(root, agile, { release: 'HEAD', tip: had.sprint_tip, releaseName: release, sprintName: had.sprint_branch }) : { ok: /** @type {const} */ (true), text: null, renumbered: [] };
      if (combined.ok === false) return combined;
      const read = changedSince(root, { tip: had.sprint_tip, dir: agileFrom });
      if (read.ok === false) return pinned(read);
      // what the carry writes: the combined backlog in place of the sprint's copy of it, and each record naming a renumbered item naming its new number
      const changed = { ...read, files: read.files.map((f) => (f.text === null ? f : { ...f, text: f.path === backlogPath && combined.text !== null ? combined.text : followRenumbering(agile, f.path, f.text, combined.renumbered) })) };
      const reserved = carryReserved(changed.files);
      if (reserved) return pinned(reserved);
      const unwritable = carryUnwritable(agile, changed.files);
      if (unwritable) return pinned(unwritable);
      const sprintPath = inAgile(sprintFile(agile, sprint));
      const theirs = changed.files.find((f) => f.path === sprintPath);
      // the stories move on the working record of the sprint: when the carry leaves it as it is, that is the record the send-back is judged on
      if (!theirs) {
        for (const story of had.going_back) {
          const refused = sendBackRefusal(agile, story, sprint);
          if (refused) return { ...refused, hint: `${release} holds its own record of sprint ${sprint}, which the carry leaves as it is: take its change out of ${release}, then re-run; nothing was merged` };
        }
      }
      // the finish moves the going-back stories and their order after the carry, so once the carry has run, those files are no longer the carry's own: the working sprint record holding the carry's text says it has
      let ran = false;
      if (theirs && theirs.text !== null) { try { ran = readFileSync(sprintFile(agile, sprint), 'utf8') === theirs.text; } catch { /* not carried yet */ } }
      const skip = ran ? [...had.going_back.map((s) => inAgile(storyRecord(agile, s))), inAgile(backlogFile(agile))] : [];
      const unsaved = unsavedAt(root, { dir: agileFrom, files: changed.files, skip });
      if (unsaved.ok === false) return unsaved;
      if (unsaved.files.length > 0) {
        const files = unsaved.files.map((f) => join(agileFrom, f));
        return { ok: false, reason: 'unsaved-records', files, detail: `${files.join(', ')} in ${release}'s working tree hold what no commit has, and the landing would write over it`,
          hint: `commit ${files.length === 1 ? 'that file' : 'those files'} on ${release} or move ${files.length === 1 ? 'it' : 'them'} out of the way, then re-run; nothing was merged` };
      }
      const blocked = carryBlocked(agile, changed.files);
      if (blocked) return { ...blocked, files: (blocked.files ?? []).map((f) => join(agileFrom, f)) };
      return { ok: true, was: had, sha, stories, carry, changed, kept: skip, renumbered: combined.renumbered };
    };
    // the sprint's branch is judged before the release branch: a commit made on it since the start is work the review never showed, review.md asks the user about it, and a release-moved restarts without asking
    const again = `drop the landing with agile.mjs sprint landing-drop --id ${sprint} and start it again with agile.mjs sprint landing-start --id ${sprint} --back ${had.going_back.join(',')}`;
    const sprintMoved = (/** @type {boolean} */ goneIsFine) => {
      const sp = readBranch(root, had.sprint_branch);
      if (sp.ok === false) return sp;
      // with nothing to merge, a branch already deleted is the finish's own last step, and a run again goes on past it
      if (sp.sha === had.sprint_tip || (goneIsFine && sp.sha === null)) return null;
      const changes = sprintChanges(root, had.sprint_tip, sp.sha);
      if (!changes.ok) return changes;
      return { ...stop('sprint-branch-moved', `${had.sprint_branch} is at ${String(sp.sha).slice(0, 10)}, and the landing read it at ${had.sprint_tip.slice(0, 10)}`, `${again}, which reads ${had.sprint_branch} again`), commits: changes.commits };
    };
    if (had.landing_branch === '') return sprintMoved(true) ?? open(null);
    const at = readBranch(root, had.landing_branch);
    if (at.ok === false) return at;
    if (at.sha === null) return stop('landing-gone', `the start made ${had.landing_branch}, which doesn't exist`, `restore ${had.landing_branch} from a backup or a reflog, or start the landing again`);
    const redo = `run agile.mjs sprint landing-pick --id ${sprint} and landing-suite --id ${sprint} with HEAD on ${had.landing_branch}, then switch to ${release} and re-run`;
    if (had.picked_tip === '') return stop('pick-not-done', `no pick has finished on ${had.landing_branch}, and the finish merges only what a pick made and the suite passed`, redo);
    if (had.passed === '') return stop('no-pass', `the suite has not passed on ${had.landing_branch}`, redo);
    if (had.passed !== had.picked_tip || at.sha !== had.passed) {
      return stop('pass-stale', `${had.landing_branch} is at ${at.sha.slice(0, 10)}, the pick left it at ${had.picked_tip.slice(0, 10)} and the suite passed on ${had.passed.slice(0, 10)}`, redo);
    }
    // the tip is read before the carry is, so the backlog the carry combines against is that tip's or a newer one, and the merge refuses a newer one once it holds the merge lock
    const rel = readBranch(root, release);
    // the carry's own checks come first, so a record both branches changed is still answered as that; this one answers last, with nothing written
    const opened = open(had.passed);
    if (opened.ok === false) return opened;
    // the suite proved the picks on the release tip the start read: a merge made while either branch has moved lands what no suite ran
    const held = branchHolds(root, release, had.passed);
    if (held.ok === false) return held;
    // the tip this check accepted: the merge refuses when the release branch is anywhere else once it holds the merge lock
    let releaseAt;
    if (!held.held) {
      if (rel.ok === false) return rel;
      releaseAt = String(rel.sha);
      const movedSprint = sprintMoved(false);
      if (movedSprint) return movedSprint;
      // a release branch that only changed records since the start (a revert the records-collision hint asks for) holds nothing a suite ran against
      const records = rel.sha === had.landing_base ? { ok: true, only: true } : changedOnlyUnder(root, { from: had.landing_base, to: String(rel.sha), dir: agileFrom });
      if (records.ok === false) return records;
      // the merge is three-way from where the two branches really meet: a release branch that took a commit of the landing and undid it differs from the start by nothing
      const meet = records.only && rel.sha !== had.landing_base ? mergeBaseOf(root, release, had.passed) : { ok: true, sha: had.landing_base };
      if (meet.ok === false) return meet;
      if (!records.only || meet.sha !== had.landing_base) {
        return stop('release-moved', `${release} is at ${String(rel.sha).slice(0, 10)}, and the suite ran on picks made at ${had.landing_base.slice(0, 10)}`, `${again}, which picks and runs the suite on ${release}'s new tip`);
      }
    }
    return { ...opened, releaseAt };
  });
  if (!gate.ok && gate.reason === 'sprint-branch-moved') return emit(gate);
  if (gate.ok === false) return refuse({ reason: gate.reason, detail: gate.detail, ...(gate.files ? { files: gate.files } : {}), hint: gate.hint || RECORD_HINTS[gate.reason] || 'fix what the detail names, then re-run; nothing was merged' });
  let merged = false;
  let commit = null;
  if (gate.sha !== null) {
    // the commit the suite passed on is merged by its ID, so a ref that moves after the check can't change what merges
    let held = branchHolds(root, release, gate.sha);
    if (held.ok === false) return refuse(held);
    // a re-run after the merge doesn't run the merge again: it refuses a tracked change, and the finish leaves record changes in the tree
    if (!held.held) {
      const got = mergeInto(root, { into: release, sha: gate.sha, name: gate.was.landing_branch, ...(gate.releaseAt ? { settled: { at: gate.releaseAt, files: [] } } : {}) });
      if (got.ok === false) {
        return refuse(got.reason === 'release-moved'
          ? { reason: got.reason, detail: `${release} moved to another commit than ${gate.releaseAt.slice(0, 10)}, which the finish's checks accepted, before the merge was made`,
            hint: `drop the landing with agile.mjs sprint landing-drop --id ${sprint} and start it again with agile.mjs sprint landing-start --id ${sprint} --back ${gate.was.going_back.join(',')}, which picks and runs the suite on ${release}'s new tip; nothing was merged` }
          : got);
      }
      ({ merged, commit } = got);
      held = branchHolds(root, release, gate.sha);
      if (held.ok === false) return refuse(held);
    }
    if (!held.held) {
      return refuse({ reason: 'git-failed', detail: `${release} doesn't hold ${gate.sha.slice(0, 10)} after the merge`, hint: 'look at the repository with git status, then re-run' });
    }
  }
  // the release branch is proved by its own ref, so HEAD is read again here: the records change on the branch the merge went into
  const onRelease = onLandingBranch(root, release, 'finish', 'moved');
  if (onRelease.ok === false) return refuse(onRelease);
  // the only writes to tracked records the landing makes: after the merge, with HEAD on the release branch; the caller commits them
  if (gate.carry) {
    // D-30: every agile file the sprint's branch changed since it left the release branch comes as that branch committed it, before any story moves on those records
    // a run again leaves what the first run's story moves changed as the working tree has it: a backlog change made since is not written over
    const carried = carryFiles(agile, gate.changed.files.filter((/** @type {{path: string}} */ f) => !gate.kept.includes(f.path)));
    if (carried.ok === false) return refuse({ reason: carried.reason, detail: carried.detail, hint: carried.hint || RECORD_HINTS[carried.reason] || 'the merge is made; fix what the detail names, then re-run, which finishes the rest' });
  }
  /** @type {string[]} */
  const moved = [];
  for (const story of gate.stories.filter((/** @type {string} */ s) => gate.was.going_back.includes(s))) {
    const had = readStory(agile, story);
    // a story already ready (held, or never started) counts as moved, and goes to the top of the order when no order lists it, its record as it was (D-12)
    const done = had.ok && had.record.status === 'ready' ? putBackStory(agile, story, sprint) : moveStory(agile, story, 'ready', sprint);
    if (done.ok === false) {
      return refuse({ reason: done.reason, detail: done.detail, hint: done.hint || RECORD_HINTS[done.reason] || `the merge is made and ${moved.length ? moved.join(', ') : 'no story'} went back; fix what the detail names, then re-run, which finishes the rest` });
    }
    moved.push(story);
  }
  const stillOn = onLandingBranch(root, release, 'finish', 'deleted');
  if (stillOn.ok === false) return refuse(stillOn);
  // last: the sprint's branch holds the commits of the stories that went back, and they leave with it (D-06)
  const gone = deleteBranchAt(root, gate.was.sprint_branch, gate.was.sprint_tip);
  if (gone.ok === false) return refuse(gone);
  emit({ ok: true, ...landingAnswer(gate.was, warnings), merged, commit, moved, renumbered: gate.renumbered, sprint_branch: gate.was.sprint_branch, sprint_branch_deleted: gone.deleted });
}

/**
 * D-35: drops a started landing so it can be started again with another set: its branch, wherever its tip is, its working file and the suite's output file,
 * keeping a copy of a moved sprint branch. No record changes, and neither the sprint's branch nor the release branch does. Once the landing's merge is made the finish is what is left.
 * @param {string} dir @param {string | undefined} id
 */
function landingDropCall(dir, id) {
  const bad = landingId(id, 'sprint landing-drop');
  if (bad) return refuse(bad);
  const ground = landingGround(dir);
  if ('refusal' in ground) return refuse(ground.refusal);
  underFinishLock(dir, /** @type {string} */ (id), 'drop', () => dropUnlessFinishing(dir, id, ground));
}

/** @param {string} dir @param {string | undefined} id @param {any} ground what `landingGround` answered, without a refusal */
function dropUnlessFinishing(dir, id, ground) {
  const { root, warnings } = ground;
  const sprint = /** @type {string} */ (id);
  const done = dropLanding(agileDir(dir), sprint, (had, remove) => {
    if (had === null) return noLanding(sprint);
    const got = dropLandingBranch(root, { branch: had.landing_branch, release: had.release_branch, picked: had.picked_tip, sprintBranch: had.sprint_branch, sprintTip: had.sprint_tip }, remove);
    return got.ok === false ? got : { ...got, was: had };
  });
  if (done.ok === false) return refuse({ reason: done.reason, detail: done.detail, hint: done.hint || RECORD_HINTS[done.reason] || 'fix what the detail names, then re-run; nothing was dropped' });
  emit({ ok: true, ...landingAnswer(done.was, warnings), landing_branch_deleted: done.deleted, saved_branch: done.saved_branch, commits: done.commits });
}

const FIX_SLUG = /^[a-z0-9]+(-[a-z0-9]+)*$/;

function fixBranchCall(dir, slug) {
  if (slug === undefined) return refuse({ reason: 'missing-flag', detail: 'fix-branch needs --slug', hint: 'add --slug with the task\'s slug, then re-run; nothing was made' });
  const name = `cadence/fix-${slug}`;
  if (!FIX_SLUG.test(slug) || !isBranchName(name)) {
    return refuse({ reason: 'bad-slug', detail: `${JSON.stringify(slug)} is not a slug of lowercase letters and digits with single dashes between them`,
      hint: 'give --slug a slug like login-timeout, then re-run; nothing was made' });
  }
  const ground = branchGround(dir, { named: false });
  if ('refusal' in ground) return refuse(ground.refusal);
  const { root, git, warnings } = ground;
  const [main] = resolveProtectedBranches(git);
  const base = readMain(root, main, `make ${name} from`);
  if (base.ok === false) return refuse(base);
  const made = makeFixBranch(root, name, base.sha);
  if (made.ok === false) return refuse(made);
  emit({ ok: true, branch: name, from: main, warnings });
}

function pullInCall(dir) {
  const ground = branchGround(dir, { named: false });
  if ('refusal' in ground) return refuse(ground.refusal);
  const { release, root, git, warnings } = ground;
  // between releases main is all there is, and the next release branch is made from it
  if (release === null) return emit({ ok: true, branch: null, from: resolveProtectedBranches(git)[0] ?? null, merged: false, commit: null, warnings });
  const at = releaseTip(root, release);
  if (at.ok === false) return refuse(at);
  const [main] = resolveProtectedBranches(git);
  const base = readMain(root, main, `merge into ${release}`);
  if (base.ok === false) return refuse(base);
  mergeAnswer(mergeInto(root, { into: release, sha: base.sha, name: main }), { branch: release, from: main }, warnings);
}

/** The calls of the build-wave workflow's routine path and main's read after it; each refuses a flag it can't use before it runs anything. @param {string} key @param {string} dir @param {(flag: string) => any} get */
async function waveRunCall(key, dir, get) {
  const id = get('--id');
  if (typeof id !== 'string' || !validSprintNumber(id)) return refuse({ reason: 'bad-args', detail: `${key} needs --id with a sprint number`, hint: 'add --id with the sprint number, then re-run; nothing was written' });
  const refused = recordRefusal(dir);
  if (refused) return refuse(refused);
  const n = Number(id);
  if (key === 'sprint wave-prep') {
    const root = get('--main-root');
    if (typeof root !== 'string' || !root) return refuse({ reason: 'bad-args', detail: 'sprint wave-prep needs --main-root with the main tree\'s root', hint: 'add --main-root, then re-run; nothing was written' });
    return emit(wavePrep(dir, n, root));
  }
  if (key === 'sprint wave-state') {
    const ids = typeof get('--stories') === 'string' ? get('--stories').split(',').filter(Boolean) : [];
    if (!ids.length || !ids.every(validStoryId)) return refuse({ reason: 'bad-args', detail: 'sprint wave-state needs --stories with the wave\'s story IDs, comma separated', hint: 'add --stories, then re-run; nothing was written' });
    return emit(waveState(dir, n, ids));
  }
  const out = get('--out-dir');
  if (typeof out !== 'string' || !/^[A-Za-z0-9._/-]+$/.test(out) || !statSync(out, { throwIfNoEntry: false })?.isDirectory()) {
    return refuse({ reason: 'bad-args', detail: `${key} needs --out-dir naming the run's scratch directory`, hint: 'pass the scratch directory wave-prep answered, then re-run; nothing was written' });
  }
  if (key === 'sprint wave-check' || key === 'sprint wave-outside' || key === 'sprint exec-prompt') {
    const story = get('--story');
    if (typeof story !== 'string' || !validStoryId(story)) return refuse({ reason: 'bad-args', detail: `${key} needs --story with a story ID`, hint: 'add --story, then re-run; nothing was written' });
    if (key === 'sprint wave-outside') return emit(waveOutside(dir, n, story, out));
    if (key === 'sprint exec-prompt') {
      const got = execPrompt(dir, n, story, out);
      return got.ok === true ? emit(got) : refuse({ reason: got.reason, detail: got.detail, hint: got.hint || 'fix what the detail names, then re-run; the prompt was not written' });
    }
    const round = get('--round');
    if (round !== undefined && round !== '1' && round !== '2') return refuse({ reason: 'bad-args', detail: `sprint wave-check --round takes 1 or 2, not ${JSON.stringify(round)}`, hint: 'pass --round 2 for the check after a fix, or leave it out; nothing was written' });
    const got = waveCheck(dir, n, story, out, round === '2' ? 2 : 1);
    return got.ok === true ? emit(got) : refuse({ reason: got.reason, detail: got.detail, hint: 'fix what the detail names, then re-run; the prompt was not written' });
  }
  let pre = get('--pre');
  const stories = typeof get('--stories') === 'string' ? get('--stories').split(',').filter(Boolean) : [];
  if (pre === undefined && stories.length === 1 && validStoryId(stories[0])) {
    const root = dirname(resolve(dir));
    const sprint = readSprint(agileDir(dir), n);
    if (sprint.ok === false) return refuse({ ...sprint, hint: 'check the sprint record' });
    const target = sprint.record.branch || `cadence/sprint-${n}`;
    const wave = sprintWave(agileDir(dir), id);
    if (!wave.ok || !wave.stories.some((s) => s.id === stories[0] && s.status === 'in-progress') || readCurrentBranch(root) !== target) {
      return refuse({ reason: 'not-in-wave', detail: `resume an in-progress story on ${target}`, hint: 'read sprint wave first' });
    }
    const branch = `cadence/sprint-${n}-${stories[0]}`;
    const tip = readBranch(root, branch);
    if (tip.ok === false) return refuse(tip);
    const absent = { reason: 'no-commit', detail: `${branch} has no unmerged commits`, hint: 'check the recorded range before continuing' };
    if (!tip.sha) return refuse(absent);
    const base = mergeBaseOf(root, 'HEAD', tip.sha);
    if (base.ok === false) return refuse(base);
    if (base.sha === tip.sha) return refuse(absent);
    if (!base.sha) return refuse({ reason: 'git-failed', detail: `${branch} shares no base with ${target}`, hint: 'check the story branch' });
    pre = base.sha;
  }
  if (typeof pre !== 'string' || !/^[0-9a-f]{40}$/.test(pre) || !stories.length || !stories.every(validStoryId)) {
    return refuse({ reason: 'bad-args', detail: 'sprint wave-settle needs --stories in wave order and --pre with the full pre-wave HEAD unless recovering one story', hint: 'pass what the build-wave workflow names, then re-run; nothing was written' });
  }
  return emit(await waveSettle(dir, n, { pre, stories, outDir: out }));
}

/**
 * The plan-wave workflow's two calls: the prep main makes and each step its clerk runs.
 * @param {string} key @param {string} dir @param {(flag: string) => string | undefined} get
 */
function planRunCall(key, dir, get) {
  const id = get('--id');
  if (typeof id !== 'string' || !validSprintNumber(id)) return refuse({ reason: 'bad-args', detail: `${key} needs --id with a sprint number`, hint: 'add --id with the sprint number, then re-run; nothing was written' });
  const refused = recordRefusal(dir);
  if (refused) return refuse(refused);
  const out = get('--out-dir');
  if (typeof out !== 'string' || !/^[A-Za-z0-9._/-]+$/.test(out) || !statSync(out, { throwIfNoEntry: false })?.isDirectory()) {
    return refuse({ reason: 'bad-args', detail: `${key} needs --out-dir naming the run's scratch directory`, hint: 'pass the scratch directory this run made, then re-run; nothing was written' });
  }
  const story = get('--story');
  if (story !== undefined && !validStoryId(story)) return refuse({ reason: 'bad-args', detail: `${key} --story needs a story ID like ST-1`, hint: 'pass a story ID, then re-run; nothing was written' });
  if (key === 'sprint plan-prep') {
    const root = get('--main-root');
    if (typeof root !== 'string' || !root) return refuse({ reason: 'bad-args', detail: 'sprint plan-prep needs --main-root with the main tree\'s root', hint: 'add --main-root, then re-run; nothing was written' });
    const from = get('--from');
    if (from !== undefined && (story === undefined || !PLAN_FROM.includes(from))) return refuse({ reason: 'bad-args', detail: `sprint plan-prep --from takes ${PLAN_FROM.join(', ')} and needs --story`, hint: 'pass --story with --from, then re-run; nothing was written' });
    const got = planPrep(dir, Number(id), { mainRoot: root, outDir: out, ...(story !== undefined ? { story } : {}), ...(from !== undefined ? { from } : {}) });
    return got.ok === true ? emit(got) : refuse({ reason: got.reason, detail: got.detail, hint: got.hint || 'fix what the detail names, then re-run; nothing was written' });
  }
  const step = get('--step');
  if (story === undefined || typeof step !== 'string' || !PLAN_STEPS.includes(step)) {
    return refuse({ reason: 'bad-args', detail: `sprint plan-step needs --story and --step, one of ${PLAN_STEPS.join(', ')}`, hint: 'pass what the plan-wave workflow names, then re-run; nothing was written' });
  }
  return emit(planStep(dir, Number(id), story, step, out));
}

const argv = process.argv.slice(2);
const arg = rowReader(argv, CONTRACTS['agile.mjs']);
const key = subcommandKey(argv, CONTRACTS['agile.mjs']);

try {
  if (argv[0] === 'check') check(planningDir(arg('check', '--dir')));
  else if (argv[0] === 'start') start(planningDir(arg('start', '--dir')), arg('start', '--expect'));
  else if (argv[0] === 'stage-switch') stageSwitch(planningDir(arg('stage-switch', '--dir')));
  else if (argv[0] === 'convert') convertCall(planningDir(arg('convert', '--dir')));
  else if (argv[0] === 'setup') emit({ ok: true, ...setupOpen(planningDir(arg('setup', '--dir')), Boolean(arg('setup', '--save-base'))) });
  else if (argv[0] === 'step') stepCall(planningDir(arg('step', '--dir')));
  else if (argv[0] === 'release-branch') releaseBranchCall(planningDir(arg('release-branch', '--dir')), arg('release-branch', '--version'));
  else if (key === 'initiative list') databaseCall(arg(key, '--dir'), ['initiative', 'list']);
  else if (key === 'epic intake') epicIntakeCall(arg(key, '--dir'), arg(key, '--payload'));
  else if (key === 'story range') storyRangeCall(planningDir(arg(key, '--dir')), { id: arg(key, '--id'), first: arg(key, '--first'), last: arg(key, '--last'), start: arg(key, '--start'), expectFirst: arg(key, '--expect-first'), expectToken: arg(key, '--expect-token'), repo: arg(key, '--repo') });
  else if (key === 'story tree-check') treeCheckCall(planningDir(arg(key, '--dir')), arg(key, '--id'));
  else if (key === 'sprint ready') readyCall(planningDir(arg(key, '--dir')), arg(key, '--set'));
  else if (key === 'story size') storySizeCall(planningDir(arg(key, '--dir')), arg(key, '--id'), arg(key, '--max-tasks'), arg(key, '--max-bytes'));
  else if (key === 'story brief') {
    storyBriefCall(planningDir(arg(key, '--dir')), Object.fromEntries(['--id', '--sprint', '--role', '--out-dir', '--main-root'].map((flag) => [flag, arg(key, flag)])));
  } else if (key === 'sprint plan-prep' || key === 'sprint plan-step') {
    const flags = Object.fromEntries(['--id', '--main-root', '--out-dir', '--story', '--from', '--step'].filter((f) => f in CONTRACTS['agile.mjs'][key]).map((f) => [f, arg(key, f)]));
    planRunCall(key, planningDir(arg(key, '--dir')), (flag) => flags[flag]);
  } else if (key === 'sprint wave-prep' || key === 'sprint wave-settle' || key === 'sprint wave-check' || key === 'sprint wave-state' || key === 'sprint wave-outside' || key === 'sprint exec-prompt') {
    const flags = Object.fromEntries(['--id', '--main-root', '--pre', '--stories', '--out-dir', '--story', '--round'].filter((f) => f in CONTRACTS['agile.mjs'][key]).map((f) => [f, arg(key, f)]));
    await waveRunCall(key, planningDir(arg(key, '--dir')), (flag) => flags[flag]);
  }
  else if (key === 'sprint wave') waveCall(planningDir(arg(key, '--dir')), arg(key, '--id'));
  else if (key === 'sprint review') reviewCall(planningDir(arg(key, '--dir')), arg(key, '--id'));
  else if (key === 'sprint retro') retroCall(planningDir(arg(key, '--dir')), arg(key, '--id'));
  else if (key === 'release gather') releaseGatherCall(planningDir(arg(key, '--dir')));
  else if (key === 'release notes') releaseNotesCall(planningDir(arg(key, '--dir')), arg(key, '--version'));
  else if (key === 'release files') releaseFilesCall(planningDir(arg(key, '--dir')), arg(key, '--version'));
  else if (key === 'release write') releaseWriteCall(planningDir(arg(key, '--dir')), arg(key, '--version'));
  else if (key === 'release merge' || key === 'release tag' || key === 'release close') releaseStepCall(planningDir(arg(key, '--dir')), arg(key, '--version'), /** @type {'merge' | 'tag' | 'close'} */ (key.slice('release '.length)));
  else if (key === 'sprint lessons') lessonsCall(planningDir(arg(key, '--dir')), arg(key, '--id'));
  else if (key === 'sprint promote') promoteCall(planningDir(arg(key, '--dir')), Object.fromEntries(['--id', '--lesson', '--commit', '--repo'].map((flag) => [flag, arg(key, flag)])));
  else if (key === 'sprint retro-write') retroWriteCall(planningDir(arg(key, '--dir')), arg(key, '--id'), arg(key, '--payload'));
  else if (key === 'sprint standing') standingCall(planningDir(arg(key, '--dir')), arg(key, '--id'));
  else if (key === 'sprint branch') sprintBranchCall(planningDir(arg(key, '--dir')), arg(key, '--id'));
  else if (key === 'sprint merge-back') mergeBackCall(planningDir(arg(key, '--dir')), arg(key, '--id'));
  else if (key === 'sprint catch-up') catchUpCall(planningDir(arg(key, '--dir')), arg(key, '--id'));
  else if (key === 'sprint landing-start') landingStartCall(planningDir(arg(key, '--dir')), arg(key, '--id'), arg(key, '--back'));
  else if (key === 'sprint landing-pick') landingPickCall(planningDir(arg(key, '--dir')), arg(key, '--id'), arg(key, '--settled') === true);
  else if (key === 'sprint landing-suite') await landingSuiteCall(planningDir(arg(key, '--dir')), arg(key, '--id'), arg(key, '--retry') === true);
  else if (key === 'sprint landing-finish') landingFinishCall(planningDir(arg(key, '--dir')), arg(key, '--id'));
  else if (key === 'sprint landing-drop') landingDropCall(planningDir(arg(key, '--dir')), arg(key, '--id'));
  else if (argv[0] === 'fix-branch') fixBranchCall(planningDir(arg('fix-branch', '--dir')), arg('fix-branch', '--slug'));
  else if (argv[0] === 'pull-in') pullInCall(planningDir(arg('pull-in', '--dir')));
  else if (key in RECORD_CALLS) {
    recordCall(key, planningDir(arg(key, '--dir')), Object.fromEntries(RECORD_CALLS[key].map((flag) => [flag, arg(key, flag)])));
  } else {
    emit({ ok: false, reason: 'usage', detail: 'subcommand: check|start|setup|step|release-branch [--dir <.planning>] | stage-switch [--dir <.planning>] | convert [--dir <.planning>] | fix-branch --slug <slug> | pull-in | initiative list | epic add|intake|show|close | story add|edit|show|move|result|hold|unhold|brief|size|split|range|tree-check | sprint add|add-story|fix-story|show|move|outcome|ready|wave|wave-prep|wave-settle|wave-outside|wave-check|wave-state|exec-prompt|plan-prep|plan-step|review|retro|retro-write|lessons|promote|standing|branch|merge-back|landing-start|landing-pick|landing-suite|landing-finish|landing-drop|catch-up | backlog show|add|move|cut|drop|edit | release gather|files|write|notes|merge|tag|close' });
  }
} catch (e) {
  emitCaught(e);
}
