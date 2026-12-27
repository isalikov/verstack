"""Stops three mistakes before a Bash command runs:

1. a heavy command outside the queue of scripts/heavy;
2. a commit with AI attribution;
3. a change of git state by an agent that is not the lead.

This guards against accidents, not against intent. If a command cannot be parsed, it is allowed.
"""

import json
import os
import re
import shlex
import sys

HEAVY = {
    "cargo": {
        "b", "bench", "build", "c", "check", "clippy", "d", "doc", "fix", "install", "llvm-cov", "miri",
        "nextest", "package", "publish", "r", "run", "rustc", "rustdoc", "t", "test",
    },
    "docker": {"build", "buildx"},
}
LEAD_ONLY = {
    "am", "checkout", "cherry-pick", "clean", "commit", "merge", "pull", "push", "rebase", "reset",
    "restore", "revert", "stash", "switch",
}
WRAPPERS = {"caffeinate", "command", "env", "exec", "nice", "nohup", "time"}
GIT_OPTIONS_WITH_VALUE = {"-C", "-c", "--git-dir", "--work-tree"}
ATTRIBUTION = re.compile(r"co-authored-by:.*(claude|anthropic)|generated with.*claude|claude-session:", re.I)
HEREDOC = re.compile(r"<<-?\s*(['\"]?)(\w+)\1[^\n]*\n.*?^\s*\2\s*$", re.S | re.M)


def segments(command):
    """Splits a command line into simple commands. Quoted text stays whole."""
    lexer = shlex.shlex(command, posix=True, punctuation_chars=";&|()\n")
    lexer.whitespace = " \t\r"
    lexer.whitespace_split = True
    lexer.commenters = ""
    current = []
    for token in lexer:
        if token and not token.strip(";&|()\n"):
            yield current
            current = []
        else:
            current.append(token.strip())
    yield current


def unwrap(words):
    """Removes variables and wrappers such as `env A=1`, `nice -n 10` or `mise x --`."""
    while words:
        name = os.path.basename(words[0])
        if re.match(r"\w+=", words[0]) or name in WRAPPERS:
            words = words[1:]
            while words and re.match(r"-|\d+$", words[0]):
                words = words[1:]
        elif name == "mise" and len(words) > 1 and words[1] in {"x", "exec"} and "--" in words:
            words = words[words.index("--") + 1:]
        else:
            break
    return words


def subcommand(words):
    rest = iter(words[1:])
    for word in rest:
        if word in GIT_OPTIONS_WITH_VALUE:
            next(rest, None)
        elif not word.startswith(("-", "+")):
            return word
    return ""


def problem(command, is_agent):
    for words in map(unwrap, segments(HEREDOC.sub("", command).replace("\\\n", " "))):
        if not words:
            continue
        name = os.path.basename(words[0])
        if name in {"bash", "sh", "zsh"} and "-c" in words[:-1]:
            found = problem(words[words.index("-c") + 1], is_agent)
            if found:
                return found
        action = subcommand(words)
        if action in HEAVY.get(name, ()):
            return (
                f"`{name} {action}` is heavy and must wait in the queue. Run `scripts/heavy {name} {action} ...` "
                "with a timeout of 600000 ms. Check only the crate that you change (`-p <crate>`)."
            )
        if name == "git" and is_agent and action in LEAD_ONLY:
            return f"Only the lead runs `git {action}`. Report your change to the lead."
        if name in {"git", "gh"} and action in {"commit", "pr"} and ATTRIBUTION.search(command):
            return "Commits and pull requests have no AI attribution. Remove those lines. See the skill `commit`."
    return None


def main():
    try:
        event = json.load(sys.stdin)
        reason = problem(event["tool_input"]["command"], bool(event.get("agent_id")))
    except (KeyError, TypeError, ValueError):
        return
    if reason:
        json.dump(
            {
                "hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "permissionDecision": "deny",
                    "permissionDecisionReason": reason,
                }
            },
            sys.stdout,
        )


main()
