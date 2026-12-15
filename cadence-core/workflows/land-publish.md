# /cad-land: publishing what the user picks

Step 5 of `/cad-land`, when the unattended chain isn't turned on.

## 1. Check the testing policy

With `testing.scope` set, check the commit that will be published, not the working tree:

```
node "${CLAUDE_PLUGIN_ROOT}/cadence-core/bin/planning.mjs" test-policy check --root <root> --base <base> --commit HEAD
```

Print any weakening in `base.changes`, and any problem, in one line each before the
question.

## 2. Ask

Offer only what can work, with none recommended. Say in one line why an option is
missing.

- **Push** needs a remote. With a policy on and the base checked out, it is missing: a
  commit pushed straight onto the base can't pass the required jobs first.
- **A request** needs a remote, a branch other than the base, and the host's own tool
  signed in: `gh` for GitHub, `glab` for GitLab, `tea` for Forgejo and Gitea.
- **A tag** needs the base checked out, since a pushed release tag starts the release job
  on the commit it names. On an agile project `/cad-release` makes the tag, so it is
  missing there.

- header: "Publish"
- question: "How do you want to publish this work?"
- options:
  - "Push the branch - send the current branch to its remote"
  - "Open a pull or merge request - publish the branch if needed and open a request to merge it on your host"
  - "Tag a release - create a tag on this commit, then ask whether to send it to the remote"
  - "Leave it local - do nothing more"

Do that one thing and no more.

## 3. Do it

**Push:** `git push -u origin '<branch>'`. The push guard asks again when it can reach a
protected branch.

**A request:** write a title and a summary from the commits, show them and ask:

- header: "Request text"
- question: "Open the request with this title and summary?"
- options:
  - "Use this text - open the request as shown"
  - "Change it - you give a new title or summary, and the request opens with those"

Put the summary in a file with the Write tool and the title in single quotes. Push the
branch first, then:

- GitHub: `gh pr create --base '<base>' --head '<branch>' --title '<title>' --body-file <file>`
- GitLab: `glab mr create --target-branch '<base>' --source-branch '<branch>' --title '<title>' --description "$(cat <file>)" --yes`
- Forgejo or Gitea: `tea pr create --base '<base>' --head '<branch>' --title '<title>' --description "$(cat <file>)"`

When a request for this branch is open already, print its link and open none.

**A tag:** ask for its name, with no options to pick from, and say how the project's
earlier tags are spelled:

- header: "Tag name"
- question: "What do you want to name the tag?"

Write the message to a file, run `git tag -a '<name>' -F <file>`, then ask:

- header: "Push tag"
- question: "Do you want to send the tag you just made to the remote?"
- options:
  - "Push the tag - send it to the remote"
  - "Keep it local - the tag stays on this machine"

To push it, `git push origin 'refs/tags/<name>'`.

## 4. Report

Say exactly what was done, with the link, and nothing that wasn't. When a command failed,
print what it said and don't try another way.
