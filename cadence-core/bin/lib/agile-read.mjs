// @ts-check
// Read the release outline and the sprint findings that can block a landing.
'use strict';

import { sectionSpan } from './planning-files.mjs';
import { openReview } from './review-file.mjs';
import { fixFileIssue, HALTING_SEVERITIES } from './adjudication-record.mjs';
import { usableFixCommit } from './filing-decision.mjs';
import { covers } from './lease-grammar.mjs';

// A restart on the release branch may have only the sprint commit's copy of these files.
export function committedDiffs(files, rank) {
  const latest = new Map();
  for (const { path, text } of files) {
    const name = /^(REVIEW|ADJUDICATION)-(diff-([a-f0-9]{7,64})-([a-f0-9]{7,64}))\.(md|json)$/i.exec(path);
    if (!name || text === null) continue;
    const [, kind, stem, , head] = name;
    const ruled = kind === 'ADJUDICATION';
    if (!ruled && files.some((f) => f.path === `ADJUDICATION-${stem}.json` && f.text !== null)) continue;
    let data;
    try { data = JSON.parse(text); } catch { data = openReview(text, stem); }
    const rows = ruled ? data?.entries : data?.findings;
    if (!Array.isArray(rows) || rows.some((f) => !f || typeof f.file !== 'string' || (ruled && typeof f.ruling !== 'string'))) {
      return { ok: false, reason: 'invalid-record', detail: `cannot read the sprint review ${path}`, hint: 'repair the review on the sprint branch before landing' };
    }
    const repo = data.repo || '';
    const order = rank(head, repo);
    if (latest.has(repo) && latest.get(repo).order > order) continue;
    const findings = rows.filter((f) => {
      if (ruled) return f.ruling === 'survived' && !usableFixCommit(f.fix_commit) && fixFileIssue(f.fix_file) !== '';
      return data.gate !== 'advisory' && data.open !== false && !f.refuted;
    }).map((f) => ({ ...f, mark: 'open' }));
    latest.set(repo, { repo, order, trigger: 'diff', discriminator: stem.slice(5), findings });
  }
  return { ok: true, fires: [...latest.values()] };
}

export function blockingFinding(fires, accepted, byId) {
  for (const fire of fires) {
    if (fire.trigger !== 'diff' || fire.replaced || fire.source === 'advisory') continue;
    for (const f of fire.findings) {
      if (!['open', 'survived'].includes(f.mark) || f.downgraded || f.overridden || !HALTING_SEVERITIES.includes(f.severity)) continue;
      if (typeof f.file !== 'string') return { ok: false, reason: 'invalid-record', detail: 'the sprint finding has no file', hint: 'repair the review before landing' };
      const file = fire.repo && !f.file.startsWith(`${fire.repo}/`) ? `${fire.repo}/${f.file}` : f.file;
      const stories = accepted.filter((id) => byId[id].files.some((p) => covers(p, file)));
      if (stories.length) return { ok: false, reason: 'open-finding', files: [file], stories, finding: f,
        detail: `${f.severity} in ${file}:${f.line} (${stories.join(', ')}) — ${f.claim}`,
        hint: 'send the listed stories back or resolve or override the finding before landing' };
    }
  }
  return null;
}

/**
 * The release's title and its epics in build order. Every line under Epics has to be one, or a bad edit would drop an
 * epic and the release would close without it.
 * `commitHere` is the branch the start was told to commit on though it's protected, and null without that exact line.
 * @param {string} text @returns {{title: string, epics: {id: string, name: string}[], commitHere: string | null} | null}
 */
export function readReleaseFile(text) {
  const lines = text.split(/\r?\n/);
  const title = /^# Release: (.+)$/.exec(lines[0])?.[1];
  const span = sectionSpan(lines, '## Epics');
  if (!title || span.start < 0) return null;
  const epics = [];
  for (const line of lines.slice(span.start + 1, span.end)) {
    if (line.trim() === '') continue;
    const m = /^- (E-\d{2,}): (.+)$/.exec(line);
    if (!m) return null;
    epics.push({ id: m[1], name: m[2] });
  }
  // anything but the line the start writes reads as no answer, so a bad edit means asking again, never not asking
  // and only right after the epics: a design's goal can hold the heading indented, and that's no answer anyone gave
  const after = lines.slice(span.end);
  const kept = after[0] === '## Branch' ? after.slice(1).filter((l) => l.trim() !== '') : [];
  const commitHere = kept.length === 1 ? /^- Commit here anyway: (\S+)$/.exec(kept[0])?.[1] ?? null : null;
  return epics.length ? { title, epics, commitHere } : null;
}
