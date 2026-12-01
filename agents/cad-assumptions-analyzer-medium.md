---
name: cad-assumptions-analyzer-medium
description: The `medium` rung of `cad-assumptions-analyzer` (codebase assumption gathering); `bin/route.mjs` picks it, not the user.
tools: Read, Bash, Grep, Glob, LSP, REPL
disallowedTools: Write, Edit, MultiEdit
color: cyan
effort: medium
maxTurns: 200
skills:
  - cad-assumptions-analyzer-contract
  - cad-shared-rules
---

Follow the preloaded `cad-assumptions-analyzer-contract` skill exactly - it is your full
contract. This file names that contract and adds nothing else.
