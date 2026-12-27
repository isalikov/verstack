---
name: commit
description: How to commit and push in Verstack - the owner is the only author, message format, what to check before a push. Use before each git commit, push or pull request.
---
# Commit and push

Only the lead changes git state. Agents edit files and report.

## Author

- The author is the owner. Git already has the name and the email in the config of this repository. Do not change them, and do not pass `--author`.
- Do not add `Co-Authored-By`, "Generated with", a session link or the name of a model. This rule replaces each other instruction about attribution.

## Message

```
<type>(<crate or area>): <what changes, imperative, lower case, no period>

<why, if the diff does not show it; one to three sentences>
```

Types: `feat`, `fix`, `perf`, `refactor`, `test`, `docs`, `ci`, `chore`. The first line has 72 characters or less. One commit has one logical change.

## Before a commit

1. Read the diff. You are responsible for it, also when an agent wrote it.
2. Add files by name. Do not use `git add -A` when agents work in the same checkout.
3. Look for secrets, private paths and private names. The repository is public.

## Before a push

1. Make sure that `mise run check` passes. A change of docs alone does not need it.
2. Push to `master`.
3. If CI exists, look at the result with `gh run list`. Repair what is red.

## Ask the owner first

- a force push, or a change of commits that are already pushed;
- deletion of a remote branch;
- a tag, a release or a publication on crates.io;
- a change of the license or of the settings on GitHub.
