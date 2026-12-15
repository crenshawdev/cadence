#!/usr/bin/env node
// @ts-check
// the seam over lib/close-decision.mjs: advises cad-land whether to clean up after a land,
// and whether an autonomous close halts before merge on an unfixed risk_surface finding
// --sync checks out and fast-forwards the base before any tag or reap is offered
// one JSON line, exit 0 for all advice; exit 1 only for a malformed call (empty or valueless --dir, bad subcommand)
// gate reads {findings} on stdin; an explicit {"findings":[]} is the only way to say nothing survived
// bad stdin is named, never collapsed to [], and halts under auto_close; unruled reviews halt too
'use strict';

import { readFileSync, readdirSync, statSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { mergeLayers } from './lib/config-merge.mjs';
import { autoCloseLayers } from './lib/repo-auto-close.mjs';
import { emit, emitCaught } from './lib/seam-io.mjs';
import { agileDir, releasesDir, storyRecordsDirs, tagSafeVersion } from './lib/agile-paths.mjs';
import { isBranchName } from './lib/config-value.mjs';
import { readCurrentBranch } from './lib/git-head.mjs';
import { redactAndCap } from './lib/redact-url.mjs';
import { insideRoot } from './lib/contained.mjs';
import { readArtifact } from './lib/why-corpus.mjs';
import { newerRelease } from './lib/release-decision.mjs';
import { readRelease } from './lib/agile-release.mjs';
import { convertingRefusal, onAgilePath, tasksHome } from './lib/project-homes.mjs';
import { decideCleanup, decideGateHalt } from './lib/close-decision.mjs';
// the one statement of what an entry means to a settling fire; here because lib/close-decision.mjs has no deps or I/O
import { unfixedFromEntries } from './lib/filing-decision.mjs';
import { resolveProtectedBranches } from './lib/protected-branches.mjs';
import { refuseBase } from './lib/base-ref.mjs';
// requireFlag raises the refusal the catch at the foot renders; --dir refuses, since wrong-tree advice gets acted on
import { CONTRACTS, rowReader } from './lib/arg-contract.mjs';

/**
 * The branches `git branch --merged <base>` reports at `dir`, or [] if git
 * cannot be read (no repo / bad base) - degrade to empty like git-branch.mjs,
 * never throw.
 */
function readMergedBranches(dir, base) {
  try {
    const out = execFileSync('git', ['-C', dir, 'branch', '--merged', base],
      { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });
    return out.split('\n')
      .map((l) => l.replace(/^[*+ ]+/, '').trim()) // strip the `* `/`+ ` markers
      .filter(Boolean);
  } catch { return []; }
}

/**
 * What the caller named on `unruled`, and the one place a malformed one is decided. Absent reads as `[]`.
 * Present but not a list used to coerce to `[]` too, which let an autonomous merge run past the fifth-state halt.
 * Now it fails closed: one member stands for the malformation, so `unruled-review` halts as a named review would.
 *
 * That member names the value's type, never the value: the payload is untrusted, so its bytes stay off stdout.
 *
 * @param {unknown} value
 * @returns {unknown[]}
 */
function readUnruled(value) {
  if (value === undefined || value === null) return [];
  if (Array.isArray(value)) return value;
  return [`(unruled: ${typeof value}, not a list of review paths)`];
}

/**
 * The adjudication entries from stdin, the reviews nothing ruled, and which unreadable state was seen.
 * All four used to collapse to `[]`, which read as "no surviving blocker" for a payload nobody parsed.
 *
 * `findings` carries the `ADJUDICATION-risk_surface*.json` entries, not raw review findings.
 *
 * Empty stdin is unreadable too: a forgotten pipe is the likeliest operator error, so the gate wants an explicit
 * `{"findings":[]}`. A bare array still reads as the entries list.
 *
 * @returns {{findings: Array<Record<string, any>>, unreadable: string|null, unruled: unknown[]}}
 */
function readFindings() {
  let raw = '';
  try { raw = readFileSync(0, 'utf8'); }
  catch { return { findings: [], unreadable: 'stdin-unreadable', unruled: [] }; }
  raw = raw.trim();
  if (!raw) return { findings: [], unreadable: 'stdin-empty', unruled: [] };
  let parsed;
  try { parsed = JSON.parse(raw); }
  catch { return { findings: [], unreadable: 'malformed-json', unruled: [] }; }
  if (Array.isArray(parsed)) return { findings: parsed, unreadable: null, unruled: [] };
  if (parsed && Array.isArray(parsed.findings)) {
    return { findings: parsed.findings, unreadable: null,
      unruled: readUnruled(parsed.unruled) };
  }
  return { findings: [], unreadable: 'not-a-findings-payload', unruled: [] };
}

function runGit(dir, ...args) {
  return execFileSync('git', ['-C', dir, ...args], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
}

function cleanup(dir, branchArg, baseArg, mergedArg, sync) {
  // warnings ride the envelope: a torn layer means this advice is the default cleanup, not the user's
  const { config, tornLayers, warnings } = mergeLayers(join(dir, '.planning', 'config.json'));
  const git = config.git || {};
  const onLandCleanup = git.on_land_cleanup !== false; // default true
  // one coercion for all readers, so protected_branches: "release" also makes release the base, like git-guard
  const protectedBranches = resolveProtectedBranches(git);
  const base = baseArg !== undefined ? baseArg : (git.base_branch || protectedBranches[0]);
  // the base is checked before any git read spends it. A refusal is advice to skip and wins over --merged true
  // baseRefused is how /cad-land step 1 tells this skip from the on_land_cleanup off one
  const refused = refuseBase(dir, base);
  if (refused) {
    return emit({ ok: true, action: 'skip', returnToBase: false, pull: false, reap: false,
      baseRefused: true, branch: null, reason: `${refused}: leave HEAD and the branch in place`,
      base, warnings });
  }
  // a 4.5.1 agile project's branch lives in its release folder, which this Cadence no longer reads
  const converting = convertingRefusal(join(dir, '.planning'));
  if (converting !== null) {
    return emit({ ok: true, action: 'skip', returnToBase: false, pull: false, reap: false,
      baseRefused: false, branch: null,
      reason: `${converting.hint}: leave HEAD and the branch in place`, base, warnings });
  }
  const remote = runGit(dir, 'remote').split('\n').includes('origin') ? 'origin' : null;
  if (sync && onLandCleanup) {
    const stop = (reason) => emit({ ok: false, action: 'halt', reason, base, remote, warnings, reap: false, pull: false,
      returnToBase: false, hint: 'resolve the sync failure and retry before tagging or deleting the source branch' });
    if (tornLayers.length) return stop(warnings.join(', '));
    if (mergedArg !== 'true' || !isBranchName(base)) return stop('sync requires --merged true and a valid base branch');
    if (!remote) return stop('no origin remote to pull from');
    try {
      runGit(dir, 'checkout', '--no-overwrite-ignore', base);
      if (readCurrentBranch(dir) !== base) return stop('checkout did not reach the base branch');
      runGit(dir, 'pull', '--ff-only', '--no-tags', remote, base);
    } catch (e) { return stop(redactAndCap(e.message)); }
  }
  const mergedList = readMergedBranches(dir, base);
  const agile = onAgilePath(join(dir, '.planning')) ? agileDir(join(dir, '.planning')) : null;
  const closed = agile === null ? null : newestClosed(agile, warnings);
  // The source must be captured before switching branches and must still be merged into the base.
  const branch = isBranchName(branchArg) && branchArg !== base && !protectedBranches.includes(branchArg)
    && mergedList.includes(branchArg) ? branchArg : null;
  const mergedIntoBase = mergedArg !== undefined
    ? mergedArg === 'true'
    : (branch !== null && mergedList.includes(branch));
  const decision = decideCleanup({ onLandCleanup, mergedIntoBase, branch });
  emit({ ok: true, ...decision, base, remote, synced: sync && onLandCleanup, warnings, ...(agile !== null ? { release: closed } : {}) });
}

/**
 * The newest closed release, `{version, title}`, for the land's tag and branch, or null before any close. The highest
 * version wins, since a fresh clone gives every folder one mtime; mtime only orders folders that aren't semver.
 * A folder name is untrusted, so one git wouldn't take as a tag is passed over and named; a record that can't be trusted answers a null title, never a failure.
 * @param {string} agile @param {string[]} warnings
 */
function newestClosed(agile, warnings) {
  /** @type {string[]} */
  let names = [];
  try { names = readdirSync(releasesDir(agile)).filter((n) => !n.startsWith('.')); } catch { /* no close yet */ }
  const candidates = [];
  for (const v of names) {
    if (!tagSafeVersion(v)) { warnings.push(`releases/${JSON.stringify(v)} is not a version git takes as a tag, so the land neither tags nor names a branch from it`); continue; }
    try { candidates.push({ version: v, at: statSync(join(releasesDir(agile), v)).mtimeMs }); } catch { /* gone since the read */ }
  }
  const newest = candidates.sort(newerRelease)[0];
  if (!newest) return null;
  // the title comes from the record the script wrote (D-11); a record the reader refuses, or that isn't this folder's, names no title
  const got = readRelease(agile, newest.version);
  return { version: newest.version, title: got.ok === true ? got.record.title : null };
}

function branchFindings(dir, base) {
  const planning = join(dir, '.planning');
  const findings = [], unruled = [];
  const failed = (why) => ({ findings, unruled, unreadable: why });
  const invalid = refuseBase(dir, base);
  if (invalid) return failed(invalid);
  try {
    let target;
    try { target = runGit(dir, 'rev-parse', '--verify', `${base}^{commit}`); }
    catch { target = runGit(dir, 'rev-parse', '--verify', `refs/remotes/origin/${base}^{commit}`); }
    const commits = runGit(dir, 'rev-list', 'HEAD', '--not', target, '--').split('\n').filter(Boolean);
    const belongs = (sha) => typeof sha === 'string' && /^[a-f0-9]{7,64}$/.test(sha) && commits.some((id) => id.startsWith(sha));
    const records = storyRecordsDirs(agileDir(planning));
    if (records.failed.length) return failed(records.failed[0].path);
    const tasks = tasksHome(planning).path;
    if (insideRoot(planning, tasks)) {
      for (const entry of readdirSync(tasks, { withFileTypes: true })) if (entry.isDirectory()) records.dirs.push(join(tasks, entry.name));
    }
    for (const folder of records.dirs) {
      if (!insideRoot(planning, folder)) return failed(folder);
      const names = readdirSync(folder);
      const ruled = new Set();
      for (const name of names.filter((n) => /^ADJUDICATION-risk_surface-.*\.json$/.test(n))) {
        const file = join(folder, name);
        const stem = name.slice('ADJUDICATION-'.length, -5);
        const head = stem.replace(/-r\d+$/, '').split('-').at(-1);
        if (/^[a-f0-9]{7,64}$/.test(head) && !belongs(head)) continue;
        let record;
        try { record = JSON.parse(readArtifact(file).text || 'null'); } catch { return failed(file); }
        if (!record) return failed(file);
        if (record.repo || !belongs(record.head_id || head)) continue;
        ruled.add(stem);
        if (record.gate === 'advisory') continue;
        if (!Array.isArray(record.entries)) return failed(file);
        findings.push(...record.entries);
      }
      for (const name of names.filter((n) => /^REVIEW-risk_surface-.*\.md$/.test(n))) {
        const stem = name.slice('REVIEW-'.length, -3);
        const round = (s) => Number(/-r(\d+)$/.exec(s)?.[1] || 1);
        if ([...ruled].some((s) => s.replace(/-r\d+$/, '') === stem.replace(/-r\d+$/, '') && round(s) >= round(stem))) continue;
        const file = join(folder, name);
        const head = stem.replace(/-r\d+$/, '').split('-').at(-1);
        if (/^[a-f0-9]{7,64}$/.test(head) && !belongs(head)) continue;
        const text = readArtifact(file).text;
        if (!text) return failed(file);
        if (text.trimStart().startsWith('{')) {
          try { if (Array.isArray(JSON.parse(text)?.findings)) continue; } catch { return failed(file); }
        }
        const end = /^Range: .*\.\.([0-9a-f]{7,64})$/m.exec(text)?.[1];
        if (belongs(end || head)) unruled.push(file);
      }
    }
    return { findings, unruled, unreadable: null };
  } catch (e) { return failed(redactAndCap(e.message)); }
}

function gate(dir, base) {
  // the halt replaces the human who was switched off, and that happens only when both layers opt in
  // so it reads the same autoCloseLayers answer as git-publish authorized; two values once merged a blocker on GitLab
  // the merge runs for its warnings alone: a torn layer reads as not opted in, which isn't the same as no chain
  const { warnings } = mergeLayers(join(dir, '.planning', 'config.json'));
  const autoClose = autoCloseLayers(dir).authorized;
  const { findings, unreadable, unruled } = base ? branchFindings(dir, base) : readFindings();
  // classified here only: halting is what's genuinely unfixed, haltingSurvivors the same shape a person already cleared
  const { halting, haltingSurvivors } = unfixedFromEntries(findings);
  const decision = decideGateHalt({ autoClose, findings: halting, unreadable,
    unruled, overridden: haltingSurvivors });
  emit({ ok: true, ...decision, warnings });
}


const argv = process.argv.slice(2);
const cmd = argv[0];
/** This script's declared rows. A subcommand's own row wins over the `'*'` row, where flags every arm takes live. */
const ROWS = CONTRACTS['land-cleanup.mjs'];
/** One flag of `sub`, read through its declared row. The row owns the rule; this just adapts our argv. */
const arg = rowReader(argv, ROWS);

try {
  // --dir refuses when empty, valueless or flag-shaped, so gate refuses before reading stdin; the rest fall back
  if (cmd === 'cleanup') {
    cleanup(arg('cleanup', '--dir') || process.cwd(),
      arg('cleanup', '--branch'), arg('cleanup', '--base'), arg('cleanup', '--merged'), arg('cleanup', '--sync'));
  } else if (cmd === 'gate') {
    gate(arg('gate', '--dir') || process.cwd(), arg('gate', '--base'));
  } else {
    emit({ ok: false, reason: 'usage',
      detail: 'subcommands: cleanup [--dir <path>] [--branch <name>] [--base <name>] [--merged <true|false>] [--sync] | gate [--dir <path>] [--base <ref>]' });
  }
} catch (e) {
  emitCaught(e);
}
