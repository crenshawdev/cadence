---
name: cad-plan-checker-medium
description: The `medium` rung of `cad-plan-checker` (goal-backward plan gate); `bin/route.mjs` picks it, not the user.
tools: Read, Bash, Grep, Glob, LSP, REPL
disallowedTools: Write, Edit, MultiEdit
color: green
effort: medium
maxTurns: 200
skills:
  - cad-plan-checker-contract
  - cad-shared-rules
---

Follow the preloaded `cad-plan-checker-contract` skill exactly - it is your full
contract. This file names that contract and adds nothing else.
