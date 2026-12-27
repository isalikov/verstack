---
name: plain-language
description: Rules for all text in Verstack, by the principles of ASD-STE100 Simplified Technical English - docs, comments, commits, agent briefs, reports and interface text. Use before you write or review text.
---
# Plain language

We use the principles of ASD-STE100. We do not use its full dictionary, so do not write that a text "complies with STE100".

## Words

- One word has one meaning, and one thing has one name. The names are in `docs/ARCHITECTURE.md`.
- Use the common word: "use", not "utilize"; "start", not "initiate"; "help", not "facilitate".
- Keep exact technical names: `rust-analyzer`, rope, language server.
- Do not put more than three nouns together.
- Do not use words that prove nothing: robust, seamless, powerful, blazing fast. Give a measurement or nothing.

## Verbs

- Use the active voice. Say who does the action.
- Use the present, the past or the future simple tense.
- Use a verb, not a noun made from it: "index the project", not "perform indexing of the project".

## Sentences

- An instruction has 20 words or less, a description 25 or less.
- One sentence has one idea. One instruction has one action.
- Put the condition first: "If the server stops, start it again."
- Keep the articles.
- A paragraph has one topic and six sentences or less. The main point is first.
- Use a list for three or more equal items, and numbers when the order matters.

## Where

| Text | Also |
|---|---|
| Comments in code | Say why, not what. No comment is better than an obvious one. |
| Interface | Use the names that JetBrains users know: "Find Usages", "Search Everywhere". Tell the user what went wrong and what to do. |
| Agent reports | What is done, what you ran and what it said, what you did not check. |
| Answers to the owner | In Russian, by the same principles: short sentences, verbs, no officialese. |
