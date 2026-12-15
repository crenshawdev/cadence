# /cad-land: publishing a release

Step 2 of `/cad-land`. `/cad-release` merged the release into the main branch here, the
answer's `base` and `{base}` below, and tagged it, and the remote doesn't have all of it. The `release` call says what is missing. The
tag goes last, because pushing it starts the release job on a commit the remote has to
hold already.

**`action: "push"`.** Ask, with none recommended:

- header: "Release"
- question: "Release {tag} is on your local {base} and not on the remote. Do you want to publish it?"
- options:
  - "Push {base} - send the release to the remote"
  - "Leave it local - publish nothing now"

Push with `git push origin '<refspec>'`.

**`action: "request"`.** The release has to reach the base through a request. `because`
says why: `protected`, `testing-policy` or `auto-close`. Ask, with none recommended:

- header: "Release"
- question: "Release {tag} is on your local {base} and not on the remote. How do you want to publish it?"
- options:
  - "Open a request - from a branch at the release commit into {base}"
  - "Push {base} directly - {base} is a protected branch, and this sends the release straight to it" - only when the answer has a `refspec`
  - "Leave it local - publish nothing now"

For the request, make the branch when `exists` is false, with
`git branch '<the answer's branch>' <sha>`, push it with
`git push origin '<that branch>'`, and open the request as
`${CLAUDE_PLUGIN_ROOT}/cadence-core/workflows/land-publish.md` says, with that branch.
Then end: say that once it is merged, `/cad-land` again publishes the tag. It has to be a
merge commit, since a squash or a rebase leaves the tagged commit off the base.

**`action: "tag"`,** at once or after a push: fetch with `git fetch origin`, run the
`release` call again, and only when it still answers `tag`, ask:

- header: "Push tag"
- question: "Do you want to send the release tag {tag} to the remote? A release job may start from it."
- options:
  - "Push the tag - send it to the remote"
  - "Keep it local - the tag stays on this machine"

Push it with `git push origin '<refspec>'`.

On a failed push, print what git said and stop. Running `/cad-land` again goes on from
whatever the remote has by then.
