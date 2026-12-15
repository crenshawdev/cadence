# cad-docs-verify workflow

Check what the docs claim against the code. This command reports and changes
nothing. A wrong "stale" sends someone to break a correct page, so when you can't
tell, say "unverifiable".

## 1. Choose the pages

`$ARGUMENTS` is a path or a glob. With none, take `README.md`, the other user pages
at the root and everything under `docs/`.

Leave out `.planning/`, changelogs and history pages, which describe the past on
purpose, and generated output such as a built book: find the source it is built
from (`book.toml`, the site's config) and check that. List the pages you will check.

## 2. Collect the claims

Take the statements the repository can prove or disprove, each with its page and
line:

- **Paths and links:** files, folders and the pages a link points to.
- **Commands:** install, build, run and test lines, and the names of scripts.
- **Names:** functions, classes, flags, environment variables, config keys.
- **Facts about behavior:** a default, a count, a version, "X does Y".

Leave opinion and intent alone.

## 3. Check each one

Use the cheapest check that settles it, and batch the ones that don't depend on
each other.

- **A link** is relative to the page that holds it, not to the project's root. A
  path in prose or in a command is relative to where the page tells the reader to
  be, and that is the root unless it says otherwise.
- **A command:** read the script, the manifest entry or the code that parses its
  flags. Don't run it. Many scripts act before they look at their arguments, so
  `--help` isn't safe either.
- **A name:** search the source for its definition, not just for a mention.
- **A behavior:** read the code and compare.

## 4. Report

Start with one line of counts: `N accurate, M stale, K unverifiable`. Then one table
for each page, stale claims first:

`claim | location | verdict | correct value`

- **accurate:** the code confirms it.
- **stale:** the code contradicts it. Give the correct value when the code shows it,
  and the file and line you took it from.
- **unverifiable:** it needs the program running, an outside service or somebody's
  judgment. Say which.

End there. The table holds what a fix needs.
