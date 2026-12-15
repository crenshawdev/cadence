// @ts-check
// story-files.mjs - the files list a story's record declares, as the lease check and the risk floor both read it
// no category matcher here: risk-diff's `scanDeclared` decides what a path means
// everything fails open and the caller closes: `found` and `clean` travel with the list so route.mjs stands the floor
// down only for a story that read clean
'use strict';

import { basename, resolve } from 'node:path';
import { agileDir, storyIdOfFile, storyRecord } from './agile-paths.mjs';
import { readStory } from './agile-records.mjs';

// prefix on every warning; route.mjs relays them verbatim, so this says which came from the floor's disk read
const W = 'risk floor: ';

/**
 * The story-scope face: the files list in a story's JSON record, read the way the lease check reads it (`storyRecordFiles`,
 * D-10, D-21). A valid record is found and clean, and an empty list is undeclared. A file that
 * is no valid story record is found and not clean, so the floor is raised on a story whose lease can't be proved.
 * `story` is the path from the planning root.
 * @param {string} planningRoot
 * @param {string} story
 * @returns {{files: string[], warnings: string[], found: number, clean: number,
 *   undeclared: string[]}}
 */
export function declaredStoryFiles(planningRoot, story) {
  const acc = { files: [], warnings: [], found: 1, clean: 0, undeclared: [] };
  const got = storyRecordFiles(planningRoot, story);
  if (got.ok === false) {
    acc.warnings.push(`${W}${story} is not a valid story record (${got.detail}); no risk surface was computed from it`);
    return acc;
  }
  acc.clean = 1;
  if (!got.files.length) acc.undeclared.push(story);
  acc.files = [...new Set(got.files)];
  return acc;
}

/**
 * A story file's files list as the lease and the risk floor both read it (D-10, D-21): the story's ID comes from the file name,
 * the file must be the record that ID has, and the record is read through the library's validated read. A refusal names why.
 * @param {string} planningRoot
 * @param {string} story the path from the planning root
 * @returns {{ok: true, files: string[]} | {ok: false, detail: string}}
 */
export function storyRecordFiles(planningRoot, story) {
  const id = storyIdOfFile(basename(story));
  if (id === null) return { ok: false, detail: `${story} carries no story ID in its name, so it is no story record` };
  const agile = agileDir(planningRoot);
  const named = storyRecord(agile, id);
  if (resolve(planningRoot, story) !== resolve(named)) return { ok: false, detail: `${story} is not ${named}, the record ${id} has` };
  const got = readStory(agile, id);
  return got.ok === false ? { ok: false, detail: got.detail } : { ok: true, files: got.record.files };
}
