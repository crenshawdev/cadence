// @ts-check
// the pure core of git-publish: decides from config and git facts the seam supplies whether a mutating action may run
// decideRequest returns the forge CLI's whole argv, since gh, glab and tea take no -C
// and returns the argv minus the -C <dir> prefix. Total functions, no git, no I/O, nothing throws
// decideReap lives here for the same SAFE_BRANCH rule, and a security regex copied across two modules is how they drift

// safe in a refspec: starts alphanumeric so a leading '-' can't read as an option, and has no ':' to smuggle src:dst
export const SAFE_BRANCH = /^[A-Za-z0-9][A-Za-z0-9._\/-]*$/;
// a bare remote name: no leading '-' and no '/', ':' or '@', so a path or URL can never be the push destination
const REMOTE_NAME = /^[A-Za-z0-9][A-Za-z0-9._-]*$/;

// how the refusal sentences name the user-global file when no path is in hand
const GLOBAL_NAME = 'the user-global config (~/.claude/cadence/config.json, or the file CADENCE_GLOBAL_CONFIG names)';
const SET_IT = '"git": {"auto_close": true}';
// the project's own half: its section of the user-global config, or the old project file until the project is converted
const PROJECT_NAME = "this project's own settings (its section of the user-global config, or its old .planning/config.json before the first command converts it)";

/**
 * Which half of the unattended-close authorization is missing, as a sentence the user can act on, or null.
 *
 * It needs `git.auto_close` true in both the project's own settings and at the top of the user-global config.
 * `reason` stays `auto-close-off` because consumers match it by equality, so the place to fix goes in this sentence.
 * An unreadable file comes first and is never called the missing half, since it may already carry the key.
 *
 * `shared` is the global path resolving to the project's own old file: one layer, so one-sided advice could never work.
 *
 * `overruled` is the project's section saying yes while a leftover old file at `repoFile` still says no: that no keeps it off.
 * `unchecked` is the same yes with a leftover old file there that can't be read or parsed, so its no can't be ruled out.
 *
 * @param {{ repo?: unknown, global?: unknown, shared?: unknown, globalFile?: unknown, repoFile?: unknown }} [layers]
 * @returns {string|null}
 */
export function authorizationDetail(layers) {
  const { repo, global, shared, globalFile, repoFile } = layers && typeof layers === 'object' ? layers : {};
  if (repo === 'set' && global === 'set') return null;
  const torn = [];
  if (repo === 'unreadable') torn.push(PROJECT_NAME);
  if (global === 'unreadable') {
    torn.push(typeof globalFile === 'string' && globalFile
      ? `the user-global config ${globalFile}` : GLOBAL_NAME);
  }
  if (torn.length) {
    return `No unattended publish or merge is authorized: ${torn.join(' and ')} could not be read `
      + 'as a JSON config object, so the git.auto_close opt-in it may carry cannot be proven. '
      + 'Repair that file and re-run.';
  }
  if (repo === 'overruled') {
    const leftover = typeof repoFile === 'string' && repoFile ? repoFile : 'the old .planning/config.json';
    return 'No unattended publish or merge is authorized: this project\'s section of the user-global config sets '
      + `git.auto_close, but the leftover ${leftover} still says no, and a no there keeps it off in this checkout. `
      + 'Delete that file, or change its no, to authorize it here.';
  }
  if (repo === 'unchecked') {
    const leftover = typeof repoFile === 'string' && repoFile ? repoFile : 'the old .planning/config.json';
    return 'No unattended publish or merge is authorized: this project\'s section of the user-global config sets '
      + `git.auto_close, but the leftover ${leftover} could not be read or parsed, so a no in it cannot be ruled out, `
      + 'and git.auto_close stays off in this checkout. Repair that file, or delete it, to authorize it here.';
  }
  if (shared === true) {
    const named = typeof globalFile === 'string' && globalFile ? `the user-global config ${globalFile}` : 'the user-global config';
    return `No unattended publish or merge is authorized: ${named} resolves to this repository's own `
      + '.planning/config.json, so the two layers are one file, and one file cannot authorize it on its own. '
      + 'Point the user-global config at a separate file (CADENCE_GLOBAL_CONFIG, or ~/.claude/cadence/config.json '
      + `when that is unset) and set ${SET_IT} there.`;
  }
  if (repo === 'set') {
    return `${PROJECT_NAME[0].toUpperCase()}${PROJECT_NAME.slice(1)} set git.auto_close, but the top of ${GLOBAL_NAME}`
      + ' does not: a project setting, which can arrive with a clone, cannot authorize an unattended publish or '
      + `merge on its own. Set ${SET_IT} at the top of the user-global config to authorize it on this machine.`;
  }
  if (global === 'set') {
    return 'The top of the user-global config sets git.auto_close, but this project\'s own settings '
      + 'do not: a setting for every project cannot authorize an unattended publish or merge in a '
      + `project that did not opt in. Set ${SET_IT} for this project, in its section of the user-global config `
      + '(/cad-config saves it there), to authorize it here.';
  }
  return 'git.auto_close is set in neither place, so no unattended publish or merge is authorized. '
    + `It needs ${SET_IT} in BOTH ${PROJECT_NAME} and at the top of ${GLOBAL_NAME}; `
    + 'either one alone authorizes nothing.';
}

/**
 * Decide whether the seam may publish the current branch, and build the argv. Total: bad input refuses.
 * Gates run first-failing-wins, and every refuse has `argv:[]`:
 *   1. not both layers opted in -> 'auto-close-off', the one gate with a `detail`
 *   2-6. 'no-branch', 'bad-branch', 'protected-branch', 'bad-remote', 'remote-not-configured'
 *   7. else publish.
 *
 * A `--` precedes the remote so nothing parses as an option:
 * `['push','--set-upstream','--',remote,'refs/heads/<b>:refs/heads/<b>']`.
 *
 * Gate 1 passes exactly when `authorizationDetail` is null, so verdict and sentence agree.
 *
 * @param {{ autoClose?: unknown, currentBranch?: unknown,
 *   protectedBranches?: unknown, remote?: unknown, configuredRemotes?: unknown }} args
 * @returns {{ action:'publish'|'refuse', argv:string[], branch:string|null, remote:string|null, reason:string, detail?:string }}
 */
export function decidePublish({ autoClose, currentBranch, protectedBranches, remote, configuredRemotes } = {}) {
  // both layers must opt in; reason is auto-close-off in every off-state and the detail names the file
  const missing = authorizationDetail(/** @type {any} */ (autoClose));
  if (missing !== null) {
    return { action: 'refuse', argv: [],
      branch: typeof currentBranch === 'string' ? currentBranch : null,
      remote: typeof remote === 'string' ? remote : null,
      reason: 'auto-close-off', detail: missing };
  }
  const protectedList = Array.isArray(protectedBranches) ? protectedBranches : [];
  const remotes = Array.isArray(configuredRemotes) ? configuredRemotes : [];
  const branch = typeof currentBranch === 'string' ? currentBranch : null;
  const rem = typeof remote === 'string' ? remote : null;
  /** @param {string} reason */
  const refuse = (reason) => ({ action: /** @type {const} */ ('refuse'), argv: [], branch, remote: rem, reason });

  if (!branch || branch === 'HEAD') return refuse('no-branch');
  if (!SAFE_BRANCH.test(branch)) return refuse('bad-branch');
  if (protectedList.includes(branch)) return refuse('protected-branch');
  if (!rem || !REMOTE_NAME.test(rem)) return refuse('bad-remote');
  if (!remotes.includes(rem)) return refuse('remote-not-configured');

  // the -- means neither the remote nor the refspec can read as an option
  return {
    action: /** @type {const} */ ('publish'),
    argv: ['push', '--set-upstream', '--', rem, `refs/heads/${branch}:refs/heads/${branch}`],
    branch,
    remote: rem,
    reason: 'sanctioned unattended integration-branch publish',
  };
}

// each forge's own CLI, which opens and merges its requests; the seam never names another program
/** @type {Readonly<Record<string, string>>} */
const FORGE_CLI = Object.freeze({ github: 'gh', gitlab: 'glab', forgejo: 'tea' });
const HEAD_SHA = /^[0-9a-f]{7,40}$/;
const PR_INDEX = /^[1-9][0-9]*$/;

/**
 * Decide whether the seam may open or merge the current branch's request, and build the forge CLI's argv.
 * Total, like decidePublish, and gate 1 is the same both-layer opt-in, since this is the unattended land's own call.
 * Gates run first-failing-wins, and every refuse has `program:null, argv:[]`:
 *   1. 'auto-close-off', the one gate with a `detail`
 *   2-5. 'bad-forge', 'no-branch', 'bad-branch', 'protected-branch'
 *   6. open: 'bad-base'. merge: 'bad-sha' (GitHub's alone takes one), 'bad-index' (Forgejo's alone needs one)
 *   7. else run.
 *
 * A flag a forge doesn't take refuses rather than being dropped, so a merge never quietly loses its head check.
 *
 * @param {{ op?: unknown, forge?: unknown, autoClose?: unknown, currentBranch?: unknown,
 *   protectedBranches?: unknown, base?: unknown, sha?: unknown, index?: unknown }} args
 * @returns {{ action:'run'|'refuse', program:string|null, argv:string[], branch:string|null, reason:string, detail?:string }}
 */
export function decideRequest({ op, forge, autoClose, currentBranch, protectedBranches, base, sha, index } = {}) {
  const branch = typeof currentBranch === 'string' ? currentBranch : null;
  /** @param {string} reason @param {string} [detail] */
  const refuse = (reason, detail) => ({ action: /** @type {const} */ ('refuse'), program: null, argv: [], branch, reason,
    ...(detail ? { detail } : {}) });

  const missing = authorizationDetail(/** @type {any} */ (autoClose));
  if (missing !== null) return refuse('auto-close-off', missing);
  const program = typeof forge === 'string' && Object.hasOwn(FORGE_CLI, forge) ? FORGE_CLI[forge] : null;
  if (!program) return refuse('bad-forge');
  if (!branch || branch === 'HEAD') return refuse('no-branch');
  if (!SAFE_BRANCH.test(branch)) return refuse('bad-branch');
  if ((Array.isArray(protectedBranches) ? protectedBranches : []).includes(branch)) return refuse('protected-branch');

  /** @param {string[]} argv */
  const run = (argv) => ({ action: /** @type {const} */ ('run'), program, argv, branch,
    reason: `sanctioned unattended request ${op}` });

  if (op === 'open') {
    if (typeof base !== 'string' || !SAFE_BRANCH.test(base)) return refuse('bad-base');
    if (program === 'glab') return run(['mr', 'create', '--source-branch', branch, '--target-branch', base, '--fill']);
    return run(program === 'gh'
      ? ['pr', 'create', '--base', base, '--head', branch, '--fill']
      : ['pr', 'create', '--base', base, '--head', branch]);
  }
  if (op !== 'merge') return refuse('bad-op');
  if (sha != null && (program !== 'gh' || typeof sha !== 'string' || !HEAD_SHA.test(sha))) return refuse('bad-sha');
  if (program === 'tea' ? !(typeof index === 'string' && PR_INDEX.test(index)) : index != null) return refuse('bad-index');
  if (program === 'gh') {
    return run(['pr', 'merge', branch, '--merge',
      ...(typeof sha === 'string' ? ['--match-head-commit', sha] : [])]);
  }
  if (program === 'glab') return run(['mr', 'merge', branch, '--yes', '--auto-merge=false']);
  return run(['pr', 'merge', '--style', 'merge', /** @type {string} */ (index)]);
}

export function requestList(program, branch) {
  if (program === 'gh') return ['pr', 'list', '--state', 'open', '--head', branch,
    '--json', 'number,baseRefName,headRefName,headRefOid,url,isCrossRepository'];
  if (program === 'glab') return ['mr', 'list', '--source-branch', branch, '--output', 'json'];
  return ['pr', 'list', '--state', 'open', '--fields', 'index,base,head,url', '--output', 'json'];
}

export function openRequest(text, branch) {
  const rows = JSON.parse(text);
  if (!Array.isArray(rows)) throw new Error('the forge did not return a list of open requests');
  const matches = [];
  for (const row of rows) {
    if (row.state && !/^open(?:ed)?$/i.test(row.state)) continue;
    const source = row.headRefName ?? row.source_branch ?? row.head?.ref ?? row.head;
    if (typeof source !== 'string') throw new Error('the forge did not identify the source branch');
    if (source.split(':').at(-1) !== branch) continue;
    if (row.isCrossRepository || (row.source_project_id && row.source_project_id !== row.target_project_id)
        || (row.head?.repo?.id && row.head.repo.id !== row.base?.repo?.id)) {
      throw new Error('a request from another repository has the same branch name');
    }
    const index = String(row.number ?? row.iid ?? row.index);
    if (!PR_INDEX.test(index)) throw new Error('the forge did not identify the request number');
    matches.push({ index, base: row.baseRefName ?? row.target_branch ?? row.base?.ref ?? row.base,
      head: row.headRefOid ?? row.sha ?? row.head?.sha ?? row['head-commit'],
      url: row.url ?? row.web_url ?? row.html_url ?? '' });
  }
  if (matches.length > 1) throw new Error('multiple requests name this source branch');
  return matches[0] || null;
}

/**
 * Decide whether the seam may delete a merged local integration branch. Total, like decidePublish.
 * Gates run first-failing-wins:
 *   1-3. 'no-branch', 'bad-branch', 'protected-branch'
 *   4. branch === currentBranch -> refuse 'current-branch', a named reason beats git's error
 *   5. exists === false -> skip 'already-absent', so a close stays idempotent
 *   6. else reap.
 *
 * Merged-ness is `land-cleanup.mjs cleanup`'s call, and `git.auto_close` doesn't gate this: nothing is published.
 * The `--` in the argv covers a SAFE_BRANCH regression letting a leading dash through.
 *
 * @param {{ branch?: unknown, currentBranch?: unknown, protectedBranches?: unknown,
 *   exists?: unknown }} args
 * @returns {{ action:'reap'|'skip'|'refuse', argv:string[], branch:string|null, reason:string }}
 */
export function decideReap({ branch, currentBranch, protectedBranches, exists } = {}) {
  const protectedList = Array.isArray(protectedBranches) ? protectedBranches : [];
  const name = typeof branch === 'string' && branch ? branch : null;

  /** @param {'skip'|'refuse'} action
   *  @param {string} reason
   *  @returns {{ action:'skip'|'refuse', argv:string[], branch:string|null, reason:string }} */
  const stop = (action, reason) => ({ action, argv: [], branch: name, reason });

  if (!name) return stop('refuse', 'no-branch');
  if (!SAFE_BRANCH.test(name)) return stop('refuse', 'bad-branch');
  if (protectedList.includes(name)) return stop('refuse', 'protected-branch');
  if (name === currentBranch) return stop('refuse', 'current-branch');
  if (exists === false) return stop('skip', 'already-absent');

  return {
    action: 'reap',
    argv: ['branch', '-D', '--', name],
    branch: name,
    reason: 'merged integration branch reaped locally',
  };
}

/**
 * The mutation gate's classifier: the refusal detail when a layer that could carry `protected_branches` didn't parse.
 *
 * It lives here because git-publish.mjs runs its dispatch at module load and can't be imported to unit-test.
 *
 * It asks about the class, not the channel: refusing on any warning made each new diagnostic stop a land. For a torn
 * layer `readProtectedBranches` fell back to `["main","master"]`, so the protected gate ran on the wrong list.
 * The detail is the merge's own wording where there is one.
 *
 * @param {{ warnings?: unknown, tornLayers?: unknown }} [merged]
 * @returns {string|null}
 */
export function tornLayerRefusal({ warnings, tornLayers } = {}) {
  const torn = (Array.isArray(tornLayers) ? tornLayers : [])
    .filter((f) => typeof f === 'string' && f !== '');
  if (!torn.length) return null;
  const said = (Array.isArray(warnings) ? warnings : [])
    .filter((w) => typeof w === 'string')
    .find((w) => torn.some((f) => w.includes(f)));
  return said || `config layer ${torn[0]} could not be read as a config layer`;
}
