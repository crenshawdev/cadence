// @ts-check
// agile-release-write.mjs - `release write`: the release's one record, `releases/<version>/release.json`, made under the agile lock from the stories the gather lists at that moment (D-11, D-19)
// and the three calls that carry a written release to main and close it: `release merge`, `release tag` and `release close`, each one a call of its own so a stop between two is finished by the next run (D-18)
// no git child here: agile.mjs hands the git reads over, as it does for the retrospective's write
'use strict';

import { lstatSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { releaseRecord, releasesDir, tagSafeVersion } from './agile-paths.mjs';
import { gatherLocked, parseRelease, readRelease, renderNotes } from './agile-release.mjs';
import { underAgileLock, writeTogether } from './agile-records.mjs';

/** @typedef {{ok: false, reason: string, detail: string, hint?: string}} Refused */

/** @param {string} detail @param {string} hint @param {string} reason @returns {Refused} */
const no = (detail, hint, reason) => ({ ok: false, reason, detail, hint });

/**
 * Write release `version`'s record. Every check comes before the write (D-20): the version is one git takes as a tag, is no tag yet and no folder under `releases/` yet; HEAD is on the release
 * branch; and the gather lists a story. The record names the commit the release branch was at when the gather read it, and the write is refused if the branch moved since, so a branch that moves on afterwards puts no later story into this release's merge (D-16, D-18).
 * It changes no story, sprint, epic or backlog record (D-14). The model hands over the version and nothing else (D-11).
 * A release written and not finished (D-18) refuses a second record beside it, with one exception: its own re-cut while its merge is not made and its record is committed, which rewrites the record in place with the stories the gather lists now and a new commit.
 * @param {string} agile @param {string} version @param {() => any} gitFor the git reads `reviewStanding` makes
 * @param {{branch: string, current: () => string, tip: () => any, tagged: (version: string) => any}} reads the release branch's name, the branch HEAD is on, the commit the release branch is at, and whether a tag exists
 */
export function writeRelease(agile, version, gitFor, reads) {
  if (!tagSafeVersion(version)) {
    return no(`${JSON.stringify(version)} is not a version git takes as a tag, a folder name and a tag at once`, 'give --version a version like 1.0.0, then re-run; nothing was written', 'bad-version');
  }
  return underAgileLock(agile, () => {
    const folder = join(releasesDir(agile), version);
    let recut = false;
    if (lstatSync(folder, { throwIfNoEntry: false }) !== undefined) {
      const first = gatherLocked(agile, gitFor);
      if (first.ok === false) return first;
      recut = first.unfinished?.version === version && first.unfinished.next === 'merge' && committed(agile, version, gitFor());
      if (!recut) {
        return no(`${version} is already a folder under releases/, and a release is never rewritten`, 'give --version a version no release has used, then re-run; nothing was written', 'version-taken');
      }
    }
    const taken = () => no(`${version} is already a tag or has a tag under it, and a tag is never moved`, 'give --version a version no tag has used, then re-run; nothing was written', 'version-taken');
    const tagged = reads.tagged(version);
    if (tagged.ok === false) return tagged;
    if (tagged.exists) return taken();
    const off = () => {
      const on = reads.current();
      return on === reads.branch ? null : no(`HEAD is on ${on || 'no branch'}, and a release is made on the release branch ${reads.branch}`, `run git switch ${reads.branch}, then re-run; nothing was written`, 'wrong-branch');
    };
    const early = off();
    if (early !== null) return early;
    // the cut is the commit the release branch was at when gitFor read it, and every git read of the gather asks about that commit; the sprint and story records come from the working tree
    const seen = gitFor();
    if (seen?.ok === false) return seen;
    const cut = seen?.releaseTip ?? null;
    if (cut === null) return no(`the release branch ${reads.branch} has no commit`, 'run agile.mjs release-branch, then re-run; nothing was written', 'no-release-branch');
    const got = gatherLocked(agile, gitFor, recut ? version : undefined);
    if (got.ok === false) return got;
    if (got.epics.length === 0) {
      return no('nothing has been accepted since the last release, so there is nothing to release', 'finish a sprint\'s review first, then re-run; nothing was written', 'nothing-to-release');
    }
    // a second record beside a release whose merge is not made would put two releases into one merge (D-18)
    if (!recut && got.unfinished) {
      const u = got.unfinished;
      return no(`the release ${u.version} is written and not finished, and ${version} would be a second record beside it`, `run agile.mjs release ${u.next} --version ${u.version} to finish it, then re-run; nothing was written`, 'release-unfinished');
    }
    // a branch that moved while the gather ran holds a merge the stories above don't, and a HEAD switched away isn't on the release branch any more
    const at = reads.tip();
    if (at.ok === false) return at;
    if (at.sha !== cut) {
      return no(`the release branch ${reads.branch} moved from ${cut} to ${at.sha} while the release was gathered`, 'run the release again; nothing was written', 'release-moved');
    }
    const late = off();
    if (late !== null) return late;
    // a tag fetched or made while the gather ran is as taken as one that was there at the start
    const now = reads.tagged(version);
    if (now.ok === false) return now;
    if (now.exists) return taken();
    const record = { version, title: `Release ${version}`, cut_at: cut, epics: got.epics };
    const written = writeTogether(agile, [{ path: releaseRecord(agile, version), text: `${JSON.stringify(record, null, 2)}\n` }]);
    return written.ok === false ? written : { ok: /** @type {const} */ (true), record };
  });
}

/**
 * Whether the record's commit is made, which is what a re-cut replaces: a record still only in the working tree is a write another run may be making, and is no cut to take back.
 * @param {string} agile @param {string} version @param {any} g the gather's git reads, which hold a `pin` once there is an unfinished release to find
 */
function committed(agile, version, g) {
  const got = readRelease(agile, version);
  if (got.ok === false) return false;
  const pin = g.pin(version, got.record.cut_at);
  return pin.ok && pin.sha !== null;
}

/**
 * The git reads the three calls make, handed over from agile.mjs. `pin` is the release's commit: with the records committed the newest commit on the release branch that changed the record, else
 * the record's `cut_at`; `standing` is where that commit stands on main and what the version is as a tag. Its `merge` is the release's commit on main: the commit of the version's annotated tag when main holds it and it holds the pin, however
 * main took the release, else the merge commit of Cadence's on main's first-parent line; `own` says the tag is on it.
 * @typedef {{branch: string, main: string | undefined, commitDocs: boolean, current: () => string, tip: () => any, pin: (version: string, cutAt: string | null) => any,
 *   accept: (version: string, cutAt: string | null, sha: string) => any, mainTip: () => any,
 *   recordText: (sha: string, version: string) => any, standing: (version: string, pin: string | null, mainTip?: string) => any, contains: (tip: string, sha: string) => any,
 *   outside: (mainTip: string, cutAt: string, pin: string, version: string) => any, merge: (sha: string, version: string, mainTip: string) => any,
 *   makeTag: (version: string, commit: string, text: string) => any, tagState: (version: string) => any, remote: () => any, remoteTip: (remote: string) => any,
 *   hasCommit: (sha: string) => boolean, deleteRemote: (remote: string, at: string) => any, deleteLocal: (at: string) => any}} ReleaseGit
 */

/**
 * The release's record and the commit it merges from. The record is read from the working file when it is there, else from the copy the release branch's commit holds, since with the
 * records committed it reaches main's working tree only once the merge lands. `text` is the working file's, null when the copy was read.
 * @param {string} agile @param {string} version @param {ReleaseGit} g @param {string} nothing what the refusal says was not made
 */
function found(agile, version, g, nothing) {
  const work = readRelease(agile, version);
  if (work.ok === false && work.reason !== 'no-record') return work;
  let record = work.ok ? work.record : null;
  const at = g.pin(version, record?.cut_at ?? null);
  if (at.ok === false) return at;
  if (record === null && g.commitDocs && at.sha !== null) {
    const copy = g.recordText(at.sha, version);
    if (copy.ok === false) return copy;
    if (copy.text !== null) {
      const parsed = parseRelease(copy.text, version, `the copy of the record that ${at.sha} holds`);
      if (parsed.ok === false) return parsed;
      record = parsed.record;
      // the copy's own cut_at is known only now: the commit the lookup returned is the one judged, not a second lookup's
      const held = g.accept(version, record.cut_at, at.sha);
      if (held.ok === false) return held;
    }
  }
  if (record === null) {
    return no(`there is no release ${version}: no record is in the working tree or in the release branch's commit`, `run agile.mjs release write --version ${version} on the release branch, then re-run; ${nothing}`, 'no-release');
  }
  let text = null;
  if (work.ok) {
    try { text = readFileSync(releaseRecord(agile, version), 'utf8'); } catch { text = null; }
  }
  return { ok: /** @type {const} */ (true), record, pin: /** @type {string | null} */ (at.sha), text };
}

/** @param {string} version */
const badVersion = (version) => no(`${JSON.stringify(version)} is not a version git takes as a tag`, 'give --version the version the release was written under, then re-run; nothing was made', 'bad-version');

/**
 * `release merge` (D-16, D-18): the release's commit into main as one merge commit naming the version, with HEAD on main. The commit is the pin fixed when the record was committed, never the release
 * branch's commit now, so a branch that moved on is no part of this release; and a second run finds main holding it and merges nothing.
 * @param {string} agile @param {string} version @param {ReleaseGit} g
 */
export function mergeRelease(agile, version, g) {
  if (!tagSafeVersion(version)) return badVersion(version);
  return underAgileLock(agile, () => {
    const nothing = 'nothing was merged';
    if (g.main === undefined) return no('git.protected_branches is empty, so there is no main to merge into', 'name main first in git.protected_branches, then re-run; nothing was merged', 'no-main');
    const at = g.tip();
    if (at.ok === false) return at;
    if (at.sha === null) return no(`the release branch ${g.branch} doesn't exist`, `run agile.mjs release-branch, then re-run; ${nothing}`, 'no-release-branch');
    const on = g.current();
    if (on !== g.main) {
      return no(`HEAD is on ${on || 'no branch'}, and the release merges into ${g.main}`, `run git switch --no-overwrite-ignore ${g.main}, then re-run; ${nothing}`, 'wrong-branch');
    }
    const got = found(agile, version, g, nothing);
    if (got.ok === false) return got;
    const { record, pin, text } = got;
    if (g.commitDocs) {
      // the commit is the one the record was committed in, and the file must be that commit's, or the merge would carry a record the working file isn't
      const copy = pin === null ? { ok: /** @type {const} */ (true), text: null } : g.recordText(pin, version);
      if (copy.ok === false) return copy;
      if (pin === null || (text !== null && copy.text !== text)) {
        return no(`the record for ${version} is not committed as it stands`, `run the commit step: commit releases/${version}/release.json on ${g.branch}, then switch to ${g.main} and re-run; ${nothing}`, 'record-uncommitted');
      }
    }
    // main's commit, read once: where the release stands, what the merge would apply and the merge itself all speak of this one
    const mainAt = g.mainTip();
    if (mainAt.ok === false) return mainAt;
    const st = g.standing(version, pin, mainAt.sha);
    if (st.ok === false) return st;
    const base = { ok: /** @type {const} */ (true), version, release_branch: g.branch, main: g.main };
    if (st.merged) return { ...base, merged: false, commit: null, detail: `${g.main} already holds the release's commit, so nothing was merged` };
    if (st.tag.kind !== 'none') {
      return no(`${version} is already a tag or has a tag under it, and a tag is never moved`, `give --version a version no tag has used, or delete the stray tag with git tag -d '${version}', then re-run; ${nothing}`, 'version-taken');
    }
    // what the merge applies beyond the record's own folder, set against what merging the commit the record was cut at would: a change the record doesn't list would ride this version's merge
    const out = g.outside(mainAt.sha, record.cut_at, /** @type {string} */ (pin), version);
    if (out.ok === false) return out;
    if (out.paths.length > 0) {
      return { files: out.paths, ...no(`the release branch changed ${out.paths.join(', ')} since the record was cut at ${record.cut_at}, and the record doesn't list what that brought`,
        `re-cut the record: run agile.mjs release write --version ${version} on ${g.branch}, commit it, then re-run; ${nothing}`, 'release-changed') };
    }
    const done = g.merge(/** @type {string} */ (pin), version, mainAt.sha);
    if (done.ok === false) return done;
    return { ...base, merged: done.merged, commit: done.commit };
  });
}

/**
 * A tag that is not this release's: lightweight, annotated on a commit that main doesn't hold or that lacks the release's commit (or, with Cadence's merge commit found, not on it), or only a name with a tag under it. Never moved or deleted by these calls.
 * @param {string} version @param {{merge: string | null, tag: {kind: string, commit: string | null}}} st @param {string} nothing
 */
function stray(version, st, nothing) {
  const kind = { annotated: 'an annotated tag', lightweight: 'a lightweight tag', under: 'a name with a tag under it' }[/** @type {'annotated' | 'lightweight' | 'under'} */ (st.tag.kind)];
  const expected = st.merge === null ? "main doesn't hold the release's commit yet" : `the release's merge commit is ${st.merge}`;
  return no(`${version} is ${kind}${st.tag.commit === null ? '' : ` naming ${st.tag.commit}`}, and ${expected}, so it is not this release's tag`, `delete it with git tag -d '${version}' if it can go, then re-run; ${nothing}`, 'stray-tag');
}

/**
 * `release tag` (D-17, D-18): an annotated tag named the version on the release's merge commit on main, its message the notes rendered from the record. Found from main's first-parent line and never
 * from the release branch's commit now; an existing tag is never moved, and the release's own is answered as already made, wherever on main it sits: an annotated tag that main holds and that holds the release's commit counts, a host's request merge included.
 * @param {string} agile @param {string} version @param {ReleaseGit} g
 */
export function tagRelease(agile, version, g) {
  if (!tagSafeVersion(version)) return badVersion(version);
  return underAgileLock(agile, () => {
    const nothing = 'nothing was tagged';
    const got = found(agile, version, g, nothing);
    if (got.ok === false) return got;
    const st = g.standing(version, got.pin);
    if (st.ok === false) return st;
    if (!st.merged || st.merge === null) {
      return no(`${g.main} doesn't hold the release's commit, so there is no merge commit to tag`, `with HEAD on ${g.main}, run agile.mjs release merge --version ${version}, then re-run; ${nothing}`, 'not-merged');
    }
    const base = { ok: /** @type {const} */ (true), version, tag: version, main: g.main, commit: st.merge };
    if (st.own) return { ...base, made: false, detail: `${version} is already the release's tag, so no tag was made` };
    if (st.tag.kind !== 'none') return stray(version, st, nothing);
    // with no release branch the record's commit can't be asked whether it was made there, so what main holds may be a record committed on main alone: a tag is made only where the branch can say
    const at = g.tip();
    if (at.ok === false) return at;
    if (at.sha === null) return no(`the release branch ${g.branch} doesn't exist, so there is no telling whether the release's commit was made on it`, `run agile.mjs release-branch, then re-run; ${nothing}`, 'no-release-branch');
    // a tag is never moved, so its notes are the committed record's: a working copy that differs from the pin's is not what the release was made from
    if (g.commitDocs && got.text !== null) {
      const copy = got.pin === null ? { ok:  (true), text: null } : g.recordText(got.pin, version);
      if (copy.ok === false) return copy;
      if (copy.text !== got.text) {
        return no(`the record for ${version} in the working tree differs from the committed one, and a tag is never moved`, `restore releases/${version}/release.json to the committed copy (git restore), then re-run; ${nothing}`, 'record-uncommitted');
      }
    }
    const made = g.makeTag(version, st.merge, renderNotes(got.record));
    return made.ok === false ? made : { ...base, made: true };
  });
}

/**
 * `release close`: the released version's branch deleted on its remote and here, since every release gets a branch of its own and none is reused. Only a branch the version's own tag
 * holds is deleted, so no commit goes with it, and one already gone is passed over, so a stopped close is finished by the next. agile.mjs clears both release names after.
 * @param {string} agile @param {string} version @param {ReleaseGit} g
 */
export function closeRelease(agile, version, g) {
  if (!tagSafeVersion(version)) return badVersion(version);
  return underAgileLock(agile, () => {
    const nothing = 'nothing was deleted';
    if (g.current() === g.branch) {
      return no(`HEAD is on ${g.branch}, and a branch HEAD is on can't be deleted`, `run git switch --no-overwrite-ignore ${g.main ?? 'main'}, then re-run; ${nothing}`, 'wrong-branch');
    }
    const at = g.tip();
    if (at.ok === false) return at;
    let tagged;
    if (at.sha !== null) {
      const got = found(agile, version, g, nothing);
      if (got.ok === false) return got;
      const st = g.standing(version, got.pin);
      if (st.ok === false) return st;
      if (st.tag.kind === 'none') return no(`${version} is not a tag yet`, `run agile.mjs release tag --version ${version}, then re-run; ${nothing}`, 'not-tagged');
      if (!st.own) return stray(version, st, nothing);
      tagged = st.tag.commit;
      const held = g.contains(tagged, at.sha);
      if (held.ok === false) return held;
      if (!held.held) {
        return no(`${g.branch} holds ${at.sha} which the tag ${version} doesn't hold`,
          `save the extra commits on another branch first, then delete ${g.branch} once it can go and re-run. ${nothing}`, 'release-diverged');
      }
    } else {
      // the branch is gone, so there is no commit to pin the release from: its annotated tag is what says it was released
      const tag = g.tagState(version);
      if (tag.ok === false) return tag;
      if (tag.kind !== 'annotated') return no(`${version} is not an annotated tag, and ${g.branch} is gone`, `run agile.mjs release tag --version ${version}, then re-run; ${nothing}`, 'not-tagged');
      tagged = tag.commit;
    }
    const r = g.remote();
    if (r.ok === false) return r;
    let remoteDeleted = false;
    if (r.remote !== null) {
      const there = g.remoteTip(r.remote);
      if (there.ok === false) return there;
      if (there.sha !== null) {
        const held = g.hasCommit(there.sha) ? g.contains(tagged, there.sha) : { ok: /** @type {const} */ (true), held: false };
        if (held.ok === false) return held;
        if (!held.held) {
          return no(`${g.branch} on ${r.remote} is at ${there.sha.slice(0, 10)}, which the tag ${version} doesn't hold`,
            `fetch it and save its extra commits on another branch first, then delete it with git push ${r.remote} --delete ${g.branch} once it can go, then re-run; ${nothing}`, 'remote-diverged');
        }
        const gone = g.deleteRemote(r.remote, there.sha);
        if (gone.ok === false) return gone;
        remoteDeleted = true;
      }
    }
    let deleted = false;
    if (at.sha !== null) {
      const gone = g.deleteLocal(at.sha);
      if (gone.ok === false) return gone;
      deleted = true;
    }
    return { ok: /** @type {const} */ (true), version, release_branch: g.branch, deleted, remote: r.remote, remote_deleted: remoteDeleted };
  });
}
