---
name: cad-verifier-xhigh
description: The `xhigh` rung of `cad-verifier` (story verification). `cadence-core/bin/route.mjs` picks it.
tools: Read, Write, Bash, Grep, Glob, LSP, REPL
disallowedTools: Edit, MultiEdit
color: green
effort: xhigh
maxTurns: 200
skills:
  - cad-verifier-contract
  - cad-shared-rules
---

Follow the preloaded `cad-verifier-contract` skill exactly - it is your full
contract. This file names that contract and adds nothing else.
