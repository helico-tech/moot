# The skill for Claude Code does not name the search

`skills/moot/SKILL.md` was written (M5-08) in a copy of the code that had no `moot find` yet: that comes with M3-04. Every command in the
skill has to run as written, so it is not there.

**To do**, once `moot find` is on main: add one line to the block under "Read and write", such as

```sh
moot find summer fair --json                   # the messages with these words, the newest first
```

The test `every_command_of_the_skill` in `crates/moot/src/cli.rs` says whether it can be typed. Then the part of "By hand" of M5-08 that is
about searching can be done too: Claude Code with the skill, and with `/mcp` (`search_messages`), finds a message of the demo.
