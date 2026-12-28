# 0008 One table for the web app, the command line and agents

Status: accepted

## Context

Until 0.6.0 each row of the operation table said whether it was a tool for agents, and the command line had no operation of the server but
one. Of 84 operations 48 were closed to an agent, and 28 of those to a terminal too, most of them for safety. So whoever worked in a
terminal could read that a channel was made, and not take somebody out of the workspace. An agent could not say why it could not do
something: the tool was not there.

A flag per place also grows by itself. Each new operation is closed somewhere, because that is the careful answer, and nobody opens it
later.

## Decision

- **An operation is what somebody can do, and everything that somebody can do is in all three:** the web app, the command line and MCP.
  What you may do depends on who you are and what your key may do, and never on where you ask.
- **Rights protect, and not leaving out.** Each row has one word that says what a token needs for it: `read`, `write`, `manage`,
  `passkey` or `browser`. `ops::call`, which all three go through, checks it. So the refusals are the same, word for word.
- **There is no word for "not here",** and a row without a word does not compile.
- **What only a page and its browser say to each other is a step,** in a small table of its own: the challenge of a passkey, the public
  key for pushes. HTTP only. The list is closed. A step that a person could want by itself is an operation.
- **The build proves it.** The commands are the rows, the tools are the rows, the steps are the list in the contract. From M5-16 the web app
  is held to it too.

Not chosen:

- **A flag per place, with a reason beside it.** That is what we had, with the reasons. Nobody reads them when the thing is not there.
- **Only what is harmless for agents.** An agent with a shell has the command line anyway, and one that drives a browser is its person. What
  is dangerous asks a person, each time, wherever it comes from.
- **Rights for each operation or each channel.** Nobody chooses those without reading a page. Three levels are what one can choose.

## What follows

- An agent can do more, and it reads what others write. `docs/design/contract.md`, section 1, says what holds that. A token that may manage is
  something that a person has to choose, and it ends by itself (M5-12). For what gives power a person says yes in the browser with a passkey, and
  the program that asked fetches the answer (M5-17).
- Every tool costs an agent room to think: 65 in place of 29. Many clients load a tool when they need it. When it hurts, shorter texts come first.
- A new operation needs its texts, an example, a command, a tool and a place in the web app. `AGENTS.md` has the recipe.
- `invite.show` and `invite.join` belong to the server: who joins is not in the workspace yet, and has no key for it.
- **The server has tokens of its own** (M5-13), in a table of their own, for everybody with an account. A token opens one door: that of its workspace,
  or the server's. So one that leaks from a script in a workspace never reaches somebody's account.

## A workspace can be deleted

[ADR 0003](0003-workspaces.md) said that there is no way to delete a workspace, because nobody asked for it. Now somebody does: whoever makes one
by mistake can make a second one from the command line too, and each holds about 12 files open. So from M5-14 on:

- **A server admin deletes one,** in all three, with a passkey each time. Not its owner: who runs the server decides which workspaces there are, as
  for making one. An owner asks them.
- **It closes at once and is kept for 14 days,** in its folder, with no file of it open. Until then a server admin can restore it, with
  everything in it. Its people see who deleted it. The 14 days are the guard against a stolen session and against an Allow that was
  pressed too fast, so nothing that comes over the network makes them shorter.
- **Then the folder goes, and the address is free.** Until 0.7.0 an address never led to another workspace. Now it can, after 14 days. Nothing of the old one works
  there: its tokens, invites, webhooks and links were in its own database, and the number of a workspace is never used again.
- **There are at most 10 at the same time,** because of the files that each holds open. M6-03 raises that.

Not chosen: a workspace that is archived and can be read (a second word for nearly the same), and one that is gone at once.
