# AGENTS.md - working in tad-engine

**Owner**: `b-te-o--builder--tad-engine--owner` - the standing builder session that keeps this
repository (decision 2026-12-09-one-lasting-owner-per-project in grenudi/ideal-agent); another session
sends it the change - a message, or an upstream item naming creation-guidelines/tad-engine - and does
not land here itself.

This repository is tad: text files in git as a database - tables declared as data, every row checked,
asked in SQL - in Rust (`tad/`), released by release-please and pinned by every knowledge base.

## Where things are

| what | how |
|---|---|
| where tad stands, renewed at each hand-over | `tad q row --id tad-how-it-stands` |
| the work ahead, in the order it is taken (rank) | `tad q next` |
| one record whole | `tad q row --id ID` |
| tad's own records | `oco/` - a tad base (`oco/tables.toml`, `oco/data/`, `oco/queries/`), named by the root's `tad.toml`; the observatory harvests it through `oco.toml` |
| what tad's command line takes | `tad --help`; declared once in `tad/src/contract.rs` (argenv) |

## Changing it

- Its own branch in a worktree of your own, then `land`; `make land-check` is every check, the same one
  GitHub runs (fmt, clippy, the tests, and `tad check` of `oco/`).
- Rust through the IDE; no Python.
- Each change records itself in `oco/data/` in the same commit - the backlog item, the decision with what
  was rejected, the session log - and carries a glimpse (`ocoeco glimpse`), which `land` asks for.
- A release is release-please's PR, landed with `land --release`; followers' pins move with
  `bin/update-pins.sh`.
