# Verstack

Verstack is an open-source IDE for Rust, Go, TypeScript, React and Vue. It works the way JetBrains IDEs work. The IDE itself is written in Rust, and GPUI draws its interface.

The owner writes in Russian. Answer the owner in Russian. Write code, comments, docs, agent briefs and commits in English.

| Read | To learn |
|---|---|
| [docs/PRODUCT.md](docs/PRODUCT.md) | what we make, for whom, and what we do not make |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | layers, crates, dependency rules, decisions |
| [docs/ROADMAP.md](docs/ROADMAP.md) | the current stage, when it is done, the next step |

## Rules

1. **The code is ours.** Other IDEs are a source of ideas, not of code. Skill `spec`.
2. **The owner is the only author.** Commits and pull requests have no trace of an AI: no `Co-Authored-By`, no "Generated with". The lead commits and pushes to `master` without a question. Skill `commit`.
3. **The lead orchestrates.** Agents do the work. They run on Opus 5.5 at xhigh. An agent team is the default for work that splits. Skill `delegate`.
4. **One heavy process at a time on this computer.** This applies to all agents together. Start each build, test run and lint through `scripts/heavy` or `mise run`. A hook stops the others.
5. **Few tests.** Each test guards against a real mistake. Skill `testing`.
6. **Plain language** in all text, by the principles of ASD-STE100. Skill `plain-language`.
7. **Docs tell the truth.** Write only what exists, or mark it as planned. At the end of a session, update `docs/ROADMAP.md`.

Read skill `gpui` before you change code that draws.

## Commands

| Command | Result |
|---|---|
| `mise run check` | everything before a push: format, clippy, tests |
| `mise run lint`, `mise run test`, `mise run fmt` | one part of it |
| `scripts/heavy cargo clippy -p <crate> --all-targets` | a check of one crate while you work |
| `mise run dev [arguments]` | build Verstack in the queue, then start it outside the queue with the arguments |
| `mise run app` | build a release in the queue and put `target/Verstack.app` together, with an ad-hoc signature |

Do not add a command to this file before it works.
