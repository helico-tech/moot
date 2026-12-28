# ADR 0010: config.toml, and toml

Status: accepted, 28 December 2026. (0009 is that of the log, which is built after this one.)

## Context

moot has 8 settings and gets 6 more with the log. Some are options and variables, some variables only, and one stands in a file of
our own form. The service of Homebrew can have no options, and what stands in its file the commands in a terminal do not see.

## Decision

- One table in `moot-server` has each setting once. Option, variable, key, help and page come from it. No code reads a `MOOT_`
  variable but the one that reads the table. Beside it are `MOOT_CONFIG`, `MOOT_TEST_*`, and two that only the home on
  Cloudflare has, because it has no terminal: `MOOT_SETUP_KEY` and `MOOT_RESCUE_KEY`.
- Option, variable, file, default. One file: typed, that of the project, `MOOT_CONFIG`, that of the machine. A typed `--data` alone
  means no file.
- In a project no variable counts. One that names another server stops the commands that open a data folder: moot does not guess
  which one somebody means. The file of a project cannot open moot to the network, make it write elsewhere or send anything.
- `config.toml` has no secret in it, only the path of one.
- What somebody with the stolen session of an admin must not change is in the file. All else is an operation.
- `toml` 1.2.3 (MIT or Apache-2.0), only its features `parse` and `std`, without serde: it gives the line of each key. 5 crates in the program.
- `strsim` 0.11.1 (MIT) by name, for "Did you mean". It was in the program already, through clap.

Not chosen:

- **`figment`, `config`.** They lay several sources over each other, which is what we do not want, and bring serde for 14 texts.
- **30 lines of our own for `name = "value"`.** No crate, but a file called `.toml` that is not read as TOML is a trap: quotes,
  escapes, `#` in a value.
- **Lines `NAME=value`, as in 0.5.0.** systemd, Docker and Homebrew each read quotes in them in another way.
- **YAML, JSON.** YAML makes `no` a boolean, JSON has no comments.

## What follows

- `.moot/settings` is read where there is no `config.toml`. moot never changes it. New projects get `config.toml`.
- In a project `MOOT_DATA` is an error where it counted before, and `MOOT_MAX_UPLOAD` and `MOOT_OIDC_…` no longer count.
- The program grows from 17,431,584 to 17,613,856 bytes, 0.18 MB. The budget is 20 MB. `clap` no longer reads variables, so its feature `env` is gone.
- The names of the settings are part of what moot promises. A change stands in the CHANGELOG.
