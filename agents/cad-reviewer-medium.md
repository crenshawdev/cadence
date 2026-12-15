---
name: cad-reviewer-medium
description: The `medium` rung of `cad-reviewer` (adversarial artifact review). `cadence-core/bin/route.mjs` picks it.
tools: Read, Bash, Grep, Glob, LSP, REPL
disallowedTools: Write, Edit, MultiEdit
color: red
effort: medium
maxTurns: 200
skills:
  - cad-reviewer-contract
  - cad-shared-rules
---

Follow the preloaded `cad-reviewer-contract` skill exactly - it is your full
contract. This file names that contract and adds nothing else.
