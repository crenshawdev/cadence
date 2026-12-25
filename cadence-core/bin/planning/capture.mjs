// @ts-check
// planning/capture.mjs - `capture`: one bullet into Cadence's own queue, under the heading its kind owns
'use strict';

import { readFileSync } from 'node:fs';
import { isAbsolute } from 'node:path';
import { fail, ok } from './core.mjs';
import { CAPTURE_KINDS, appendCapture } from '../lib/capture-file.mjs';
import { redactUrl } from '../lib/redact-url.mjs';

// the heading is not an argument: the append used to be prose, and five bullets were lost to the wrong heading
function cmdCapture(opts) {
  const kind = typeof opts.kind === 'string' ? opts.kind.trim() : '';
  if (!CAPTURE_KINDS.includes(kind)) {
    return fail('bad-args', `capture --kind must be one of ${CAPTURE_KINDS.join(' | ')}`
      + ` (got: ${kind || 'none'})`,
      'send one of the kinds the detail lists - it decides which heading of CAPTURE.md the item is'
      + ' filed under, and the recall walk reads them differently');
  }
  // --text-file is the safe transport: a double-quoted `--text` word lets $(...) run before Node starts
  if ('text-file' in opts && (typeof opts['text-file'] !== 'string' || opts['text-file'].trim() === '')) {
    return fail('bad-args', 'capture --text-file needs a path after it: --text-file <path>',
      'write the sentence to a file and name it after the flag - nothing was captured, so the'
      + ' sentence is not in the queue yet');
  }
  if ('text' in opts && 'text-file' in opts) {
    return fail('bad-args', 'capture takes --text or --text-file, never both',
      'drop one of the two and re-run - keeping both would silently discard one of the sentences'
      + ' you believe was captured');
  }
  let text;
  if (typeof opts['text-file'] === 'string') {
    try {
      text = readFileSync(opts['text-file'].trim(), 'utf8').trim();
    } catch (e) {
      return fail('bad-args',
        `capture --text-file could not be read: ${e && e.message ? e.message : String(e)}`,
        'write the sentence to that path, or point --text-file at the file that already holds it -'
        + ' nothing was captured');
    }
    if (!text) {
      return fail('bad-args', 'capture --text-file names an empty file',
        'put the sentence in that file before re-running - nothing was captured, and an empty file'
        + ' is what a write that never landed looks like');
    }
  } else {
    // parseArgs hands a valueless flag the boolean true, so a bare --text is refused or it would capture "true"
    text = typeof opts.text === 'string' ? opts.text.trim() : '';
    if (!text) {
      return fail('bad-args',
        'capture needs the sentence: --text-file <path> (workflows) or --text "<text>" (typed by hand)',
        'write what should be remembered as one sentence and pass it through --text-file, or --text'
        + ' at a shell - a bare --text arrives here as the word "true" and is refused rather than'
        + ' filed');
    }
  }
  if (typeof opts.file !== 'string' || opts.file.trim() === '') {
    return fail('bad-args', 'capture --file needs a path after it: --file <path to CAPTURE.md>',
      'name the CAPTURE.md of Cadence\'s own queue; a project\'s captures are backlog items, which /cad-backlog add saves - nothing was captured');
  }
  const file = opts.file;
  if (!isAbsolute(file) || (process.env.CADENCE_GLOBAL_CONFIG && !isAbsolute(process.env.CADENCE_GLOBAL_CONFIG))) {
    return fail('bad-args', 'CADENCE_GLOBAL_CONFIG and --file must be absolute paths',
      'use the full path to the user config and its adjacent CAPTURE.md');
  }
  // --file is the /cad-capture --cadence arm and its `host: <origin URL>` can carry credentials, so strip once here
  // ssh://git@host becomes ssh://<redacted>@host, over-redacted and accepted
  const res = appendCapture(file, kind, redactUrl(text));
  if (res.ok === false) {
    return fail(res.reason, res.detail,
      'nothing was captured, so the sentence is not in the queue - make the file the detail names'
      + ' writable and re-run; if another run is holding its lock, let that one finish first');
  }
  ok({ file, kind, bullet: res.bullet, heading: res.heading, created: res.created });
}

export { cmdCapture };
