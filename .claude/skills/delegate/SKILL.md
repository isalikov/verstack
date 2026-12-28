---
name: delegate
description: How the lead of Verstack orchestrates agent teams and subagents - when to start a team, which agent, how to brief, how to keep the laptop alive, how to accept the result. Use before you start any agent.
---
# Delegate

The lead plans, writes contracts, starts agents, accepts results and commits. The lead does not write features.

## Choose the form

| Work | Form |
|---|---|
| Two or more parts that can go at the same time | an agent team: this is the default |
| One closed part with a clear result | one subagent |
| A few edits, or a decision | the lead |

A team has three to five members. More members cost more than they give.

## Choose the agent

| Agent | Work |
|---|---|
| `researcher` | studies behaviour and libraries, writes a specification |
| `engineer` | writes the code of one part and proves that it works |
| `reviewer` | looks for real defects in a finished change |

The definitions in `.claude/agents` set Opus 5.5 and xhigh. Start agents by `subagent_type`. Do not name a model when you start one: that replaces the model of the definition.

## Prepare

1. Divide the work by crates. Two agents never own the same file.
2. Write the contracts first: public types, traits and function signatures between the parts. Commit them. Then the parts can start at the same time.
3. Put the parts in the task list with their dependencies.

## Brief

The agent does not know the conversation. Write:

- the goal and the reason;
- the decisions that are closed;
- the files that the agent owns;
- what to read: docs, a specification, skills;
- how you will check the result.

If you cannot write this, the task is not ready.

An agent reads messages only at the end of its turn. Write into each brief: report after each part, then end the turn. Without this, an agent worked through four parts in one hour and did not see that the first one had a crash. If you must reach an agent in its turn, stop it with `TaskStop` and send a message: it goes on with its memory and its files.

## Keep the computer alive

The laptop has 10 cores and 16 GB of memory. A GPUI build uses most of them.

- One heavy process at a time, for all agents and the lead together. Heavy: build, clippy, tests, benchmarks, a run over a large project.
- `scripts/heavy` makes a queue. A caller waits for up to 9 minutes, then gets exit code 75. Give the Bash call a timeout of 600000 ms.
- No command holds the queue for more than 5 minutes. Cut a longer run, for example a fuzzer, into parts with a separate `scripts/heavy` each, so that the others go between them. A fuzzer of 30 minutes once stopped two engineers.
- A maximum of two engineers write Rust at the same time, in crates that do not depend on each other. In one checkout, half-written code of one breaks the build of the other. The other members read, research or review.
- All agents use the same checkout and the same `target`. Do not use `isolation: worktree`: each worktree compiles GPUI again.
- Before you start a team, look at the load: `uptime` and `memory_pressure | tail -1`. If other work already loads the computer, start fewer agents.
- While the team works, look at the load again at each report. If memory is short, stop the engineers one by one until it is normal.
- When a part is accepted, stop its agent. Do not leave agents and processes without work.

## Accept

1. Read the diff. The report of an agent is a claim, not a proof.
2. Give a change of the text engine, saving, undo, processes or threads to `reviewer`. Give the diff, not your opinion.
3. Run `mise run check` once.
4. Run the application and look at the result, if the change is visible.
5. Commit. Skill `commit`.
