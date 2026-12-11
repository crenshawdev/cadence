// @ts-check
// agile-plan-size.mjs - a story's plan sized against the ceilings the caller passes (D-19): the story form of `plan-size`, reading no config and writing nothing
// the task count is planTaskTitles' on the story's `plan`, and the declared bytes are measured as planning/plan-size.mjs measures a plan's: regular files only,
// a path that adds nothing counted apart, since a total alone misleads when the files aren't made yet
// plan-size's requirement count has no story form: a story holds no requirement list to count
'use strict';

import { lstatSync } from 'node:fs';
import { isAbsolute, join, resolve } from 'node:path';
import { readStory, underAgileLock } from './agile-records.mjs';
import { planTaskTitles } from './planning-files.mjs';

/**
 * The bytes a story's `files` declare and how many declared paths added none. A path that is rooted or has a `..` step is counted absent without a look.
 * @param {string} repoRoot @param {string[]} files
 * @returns {{bytes: number, absent: number}}
 */
function declaredBytes(repoRoot, files) {
  let bytes = 0;
  let absent = 0;
  for (const rel of files) {
    if (isAbsolute(rel) || rel.split('/').includes('..')) { absent += 1; continue; }
    let st;
    try { st = lstatSync(join(repoRoot, rel)); } catch { absent += 1; continue; }
    if (!st.isFile()) { absent += 1; continue; }
    bytes += st.size;
  }
  return { bytes, absent };
}

/**
 * One story's figures against the ceilings given; a ceiling that is null is not compared, and with none compared `within` is null, not true.
 * @param {string} agile @param {string} id @param {number | null} maxTasks @param {number | null} maxBytes
 */
export function storyPlanSize(agile, id, maxTasks, maxBytes) {
  return underAgileLock(agile, () => {
    const had = readStory(agile, id);
    if (had.ok === false) return had;
    const tasks = planTaskTitles(had.record.plan).length;
    // the paths are the project root's, the planning folder's parent, which is what plan-size's own derivation reaches
    const { bytes, absent } = declaredBytes(resolve(agile, '..', '..'), had.record.files);
    /** @type {{kind: string, story: string, measured: number, ceiling: number, detail: string}[]} */
    const over = [];
    /** @type {string[]} */
    const compared = [];
    if (maxTasks !== null) {
      compared.push('max_tasks');
      if (tasks > maxTasks) over.push({ kind: 'plan-too-many-tasks', story: id, measured: tasks, ceiling: maxTasks, detail: `${id}'s plan carries ${tasks} tasks, ceiling ${maxTasks}` });
    }
    if (maxBytes !== null) {
      compared.push('max_bytes');
      if (bytes > maxBytes) over.push({ kind: 'plan-too-many-bytes', story: id, measured: bytes, ceiling: maxBytes, detail: `${id} declares ${bytes} bytes, ceiling ${maxBytes}` });
    }
    return {
      ok: /** @type {const} */ (true), story: id, tasks, bytes, absent,
      ...(maxTasks !== null ? { max_tasks: maxTasks } : {}),
      ...(maxBytes !== null ? { max_bytes: maxBytes } : {}),
      over, compared, within: compared.length ? over.length === 0 : null,
    };
  });
}
