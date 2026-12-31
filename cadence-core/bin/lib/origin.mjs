// @ts-check
// origin.mjs - the host and the owner/name an origin URL carries, which is what a project's section is named after
'use strict';

/** A hostname with a control character or a line separator in it is refused, not cleaned: a stripped one would print as what the user configured. */
const NOT_ONE_LINE = /[\u0000-\u001f\u007f-\u009f\u2028\u2029]/;

/** `scheme://[user@]host[:port]`, the host captured. */
const AUTHORITY = /^[A-Za-z][A-Za-z0-9+.-]*:\/\/(?:[^@/]*@)?([^/:]+)(?::\d+)?/;

/**
 * `https://host[:port]/owner/repo` and the scp-shaped `[user@]host:owner/repo`, or null for anything else.
 * @param {string} url @returns {{host: string, path: string} | null}
 */
function splitOrigin(url) {
  // scp: the colon splits host from path, so a `/` right after it is a schemeless URL, not scp syntax
  const found = new RegExp(AUTHORITY.source + '\\/(.+)$').exec(url) || /^(?:[^@/]*@)?([^/:]+):(?!\/)(.+)$/.exec(url);
  if (!found || NOT_ONE_LINE.test(found[1])) return null;
  return { host: found[1].toLowerCase(), path: found[2] };
}

/**
 * @param {unknown} originUrl the `git remote get-url origin` text, or ''/null
 * @returns {{host: string|null, slug: string|null}} the slug needs an owner and a name both
 */
export function readOrigin(originUrl) {
  const parts = splitOrigin(typeof originUrl === 'string' ? originUrl.trim() : '');
  if (!parts) return { host: null, slug: null };
  const segments = parts.path.replace(/\.git$/, '').replace(/^\/+|\/+$/g, '').split('/').filter(Boolean);
  return { host: parts.host, slug: segments.length >= 2 ? segments.join('/') : null };
}
