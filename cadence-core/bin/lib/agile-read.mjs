// @ts-check
// agile-read.mjs - what the open release.md lists; branch-advice.mjs is its one reader now, since land-cleanup.mjs reads a closed release's release.json
// pure: text in, values out, and null for anything that isn't a release file
'use strict';

import { sectionSpan } from './planning-files.mjs';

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
