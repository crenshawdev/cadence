---
name: cad-reviewer-xhigh
description: The `xhigh` rung of `cad-reviewer` (adversarial artifact review). Cadence's program picks it.
tools: Read, Bash, Grep, Glob, LSP, REPL
disallowedTools: Write, Edit, MultiEdit
color: red
effort: xhigh
maxTurns: 200
skills:
  - cad-reviewer-contract
  - cad-shared-rules
---

Follow the preloaded `cad-reviewer-contract` skill exactly - it is your full
contract. This file names that contract and adds nothing else.
