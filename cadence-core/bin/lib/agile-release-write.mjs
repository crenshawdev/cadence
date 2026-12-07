// @ts-check
// agile-release-write.mjs - `release write`: the release's one record, `releases/<version>/release.json`, made under the agile lock from the stories the gather lists at that moment (D-11, D-19)
// no git child here: agile.mjs hands the git reads over, as it does for the retrospective's write
'use strict';

import { lstatSync } from 'node:fs';
import { join } from 'node:path';
import { releaseRecord, releasesDir, tagSafeVersion } from './agile-paths.mjs';
import { gatherLocked } from './agile-release.mjs';
import { underAgileLock, writeTogether } from './agile-records.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint?: string}} Refused */

/** @param {string} detail @param {string} hint @param {string} reason @returns {Refused} */
const no = (detail, hint, reason) => ({ ok: false, reason, detail, hint });

/**
 * Write release `version`'s record. Every check comes before the write (D-20): the version is one git takes as a tag, is no tag yet and no folder under `releases/` yet; HEAD is on the release
 * branch; and the gather lists a story. The record names the commit the release branch was at, so a branch that moves on afterwards puts no later story into this release's merge (D-16, D-18).
 * It changes no story, sprint, epic or backlog record (D-14). The model hands over the version and nothing else (D-11).
 * @param {string} agile @param {string} version @param {() => any} gitFor the git reads `reviewStanding` makes
 * @param {{branch: string, current: () => string, tip: () => any, tagged: (version: string) => any}} reads the release branch's name, the branch HEAD is on, the commit the release branch is at, and whether a tag exists
 */
export function writeRelease(agile, version, gitFor, reads) {
  if (!tagSafeVersion(version)) {
    return no(`${JSON.stringify(version)} is not a version git takes as a tag, a folder name and a tag at once`, 'give --version a version like 1.0.0, then re-run; nothing was written', 'bad-version');
  }
  return underAgileLock(agile, () => {
    const folder = join(releasesDir(agile), version);
    if (lstatSync(folder, { throwIfNoEntry: false }) !== undefined) {
      return no(`${version} is already a folder under releases/, and a release is never rewritten`, 'give --version a version no release has used, then re-run; nothing was written', 'version-taken');
    }
    const tagged = reads.tagged(version);
    if (tagged.ok === false) return tagged;
    if (tagged.exists) return no(`${version} is already a tag or has a tag under it, and a tag is never moved`, 'give --version a version no tag has used, then re-run; nothing was written', 'version-taken');
    const on = reads.current();
    if (on !== reads.branch) {
      return no(`HEAD is on ${on || 'no branch'}, and a release is made on the release branch ${reads.branch}`, `run git switch ${reads.branch}, then re-run; nothing was written`, 'wrong-branch');
    }
    const got = gatherLocked(agile, gitFor);
    if (got.ok === false) return got;
    if (got.epics.length === 0) {
      return no('nothing has been accepted since the last release, so there is nothing to release', 'finish a sprint\'s review first, then re-run; nothing was written', 'nothing-to-release');
    }
    const at = reads.tip();
    if (at.ok === false) return at;
    if (at.sha === null) return no(`the release branch ${reads.branch} has no commit`, 'run agile.mjs release-branch, then re-run; nothing was written', 'no-release-branch');
    const record = { version, title: `Release ${version}`, cut_at: at.sha, epics: got.epics };
    const written = writeTogether(agile, [{ path: releaseRecord(agile, version), text: `${JSON.stringify(record, null, 2)}\n` }]);
    return written.ok === false ? written : { ok: /** @type {const} */ (true), record };
  });
}
