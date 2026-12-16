#!/usr/bin/env node
// @ts-check
// SessionStart hook: shows cadence-core/welcome.txt once, and again only when its text changes
// to tell users something, edit that file and release. A release that leaves it alone stays quiet
// it prints a systemMessage, which the user sees and Claude doesn't, so it costs no tokens
// an internal error prints nothing and exits 0, a greeting is no reason to hold up a session
'use strict';

import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const WIDTH = 58;
const LETTERS = [
  ' ██████╗ █████╗ ██████╗ ███████╗███╗   ██╗ ██████╗███████╗',
  '██╔════╝██╔══██╗██╔══██╗██╔════╝████╗  ██║██╔════╝██╔════╝',
  '██║     ███████║██║  ██║█████╗  ██╔██╗ ██║██║     █████╗',
  '██║     ██╔══██║██║  ██║██╔══╝  ██║╚██╗██║██║     ██╔══╝',
  '╚██████╗██║  ██║██████╔╝███████╗██║ ╚████║╚██████╗███████╗',
  ' ╚═════╝╚═╝  ╚═╝╚═════╝ ╚══════╝╚═╝  ╚═══╝ ╚═════╝╚══════╝',
];
const TAGLINE = 'The model writes the code. Cadence handles the process.';

/** The drawing, for a monospaced font. @param {string} version */
function drawing(version) {
  const left = Math.floor((WIDTH - TAGLINE.length) / 2);
  return [
    ...LETTERS.map((l) => `   ${l}`),
    `  ┌${'─'.repeat(WIDTH)}┐`,
    `  │${(' '.repeat(left) + TAGLINE).padEnd(WIDTH)}│`,
    `  └${` v${version} `.padStart(WIDTH - 3, '─')}───┘`,
  ].join('\n');
}

function main() {
  const data = process.env.CLAUDE_PLUGIN_DATA;
  const entry = process.env.CLAUDE_CODE_ENTRYPOINT || '';
  // nobody reads a headless run's greeting, and showing it there would use up the one showing
  if (!data || entry.startsWith('sdk')) return;

  const text = readFileSync(join(ROOT, 'cadence-core', 'welcome.txt'), 'utf8').trim();
  const shown = join(data, 'welcome-shown.txt');
  if (!text || (existsSync(shown) && readFileSync(shown, 'utf8') === text)) return;

  const { version } = JSON.parse(readFileSync(join(ROOT, '.claude-plugin', 'plugin.json'), 'utf8'));
  // the box only lines up in a terminal
  const head = entry === 'cli' ? `\n${drawing(version)}` : `Cadence v${version}`;
  // saved before it prints: if the save fails it stays quiet, or it would greet every session
  mkdirSync(data, { recursive: true });
  writeFileSync(shown, text);
  process.stdout.write(JSON.stringify({ systemMessage: `${head}\n\n${text}\n` }));
}

try { main(); } catch { /* never hold up a session over a greeting */ }
