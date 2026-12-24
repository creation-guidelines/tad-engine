# Changelog

## [0.20.0](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.19.1...tad-v0.20.0) (2026-12-24)


### ⚠ BREAKING CHANGES

* library functions now take &Base where they took paths - tad::view::{build, manifest, scratch_folder} and tad::fmt::fmt; tad::statements::RESERVED is gone (statements::reserved()); tad::init::files returns String paths; tad::contract is new public surface. No caller outside tad-engine uses these (checked across ~/Projects). The tad CLI, the layout on disk and tad::{Declaration, check, set, sql::*} are unchanged.

### Features

* tad check parses and binds every named statement ([#178](https://github.com/creation-guidelines/tad-engine/issues/178)) ([4758079](https://github.com/creation-guidelines/tad-engine/commit/4758079661c50a27e93761b1c420022d66a70934))


### Bug Fixes

* a table tad cannot read is an error, never read as empty ([#176](https://github.com/creation-guidelines/tad-engine/issues/176)) ([22034d1](https://github.com/creation-guidelines/tad-engine/commit/22034d18c8c7cf96bc5095985e6150df24028852))


### Code Refactoring

* a base's layout has one owner, base.rs; every module asks it ([#174](https://github.com/creation-guidelines/tad-engine/issues/174)) ([fd6db66](https://github.com/creation-guidelines/tad-engine/commit/fd6db664fe23ae53571aee0cc25918f52b975ddb))

## [0.19.1](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.19.0...tad-v0.19.1) (2026-12-12)


### Bug Fixes

* tad fmt writes a layout only where DuckDB still parses it ([#161](https://github.com/creation-guidelines/tad-engine/issues/161)) ([918a87e](https://github.com/creation-guidelines/tad-engine/commit/918a87ec8ed74334c6bb9cc5d5a9c1379fdbefc6))

## [0.19.0](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.18.0...tad-v0.19.0) (2026-12-12)


### Features

* tad export sqlite|duckdb FILE: the base as a database file with its keys ([#157](https://github.com/creation-guidelines/tad-engine/issues/157)) ([b51cc59](https://github.com/creation-guidelines/tad-engine/commit/b51cc596a29ff206b467fc18d1769c44ad69ef50))

## [0.18.0](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.17.0...tad-v0.18.0) (2026-12-11)


### Features

* tad view serve, a local engine, the viewer tested in Firefox, a Pages recipe ([#151](https://github.com/creation-guidelines/tad-engine/issues/151)) ([2922f62](https://github.com/creation-guidelines/tad-engine/commit/2922f622ddd8f5eca2ed244b2fd841d18f351a00))

## [0.17.0](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.16.0...tad-v0.17.0) (2026-12-11)


### Features

* tad fmt lays out a base's .sql: pinned sql-formatter and a leading-|| pass ([#148](https://github.com/creation-guidelines/tad-engine/issues/148)) ([3e5683b](https://github.com/creation-guidelines/tad-engine/commit/3e5683b9cb6133801f29fa20f8ba9c7d449ba2fc))

## [0.16.0](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.15.0...tad-v0.16.0) (2026-12-11)


### ⚠ BREAKING CHANGES

* tad render is no longer a command. A base whose Makefile, CI or records run tad render or make render fails at its next pin move; its committed docs/ pages are no longer made.

### Features

* tad render and the pages setting are gone: tad is text as data, checked and asked in SQL ([#142](https://github.com/creation-guidelines/tad-engine/issues/142)) ([2ca215a](https://github.com/creation-guidelines/tad-engine/commit/2ca215aabf777f3596276ce59c4e79bc6066cebd))

## [0.15.0](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.14.0...tad-v0.15.0) (2026-12-11)


### Features

* **view:** tad view build DIR writes the base as a static folder the browser asks with DuckDB-Wasm ([#139](https://github.com/creation-guidelines/tad-engine/issues/139)) ([085c04f](https://github.com/creation-guidelines/tad-engine/commit/085c04fc0ac10234f461e6497ede87bc47000f22))


### Bug Fixes

* an engine that ends before reading its script is heard, not a broken pipe ([#135](https://github.com/creation-guidelines/tad-engine/issues/135)) ([351838e](https://github.com/creation-guidelines/tad-engine/commit/351838e594b396d670681ae349bb5e7231cffce7))

## [0.14.0](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.13.0...tad-v0.14.0) (2026-12-09)


### Features

* the environment tad reads is declared in its argenv contract ([#124](https://github.com/creation-guidelines/tad-engine/issues/124)) ([0ab2e4e](https://github.com/creation-guidelines/tad-engine/commit/0ab2e4eb30b49eb5e6bc7d166b69232c746722bc))


### Bug Fixes

* update-pins keeps a base below tad 0.13.0 while its own ikb pin is older than 0.11.1 ([#120](https://github.com/creation-guidelines/tad-engine/issues/120)) ([a958717](https://github.com/creation-guidelines/tad-engine/commit/a9587171f74974c6965405749b346d1e5d7107f9))

## [0.13.0](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.12.0...tad-v0.13.0) (2026-12-09)


### Features

* tad's changed: line goes to stderr, the rows stay alone on stdout ([#114](https://github.com/creation-guidelines/tad-engine/issues/114)) ([bb3f62a](https://github.com/creation-guidelines/tad-engine/commit/bb3f62ae2488b9a66e888f1bf56240d78b7262e8))

## [0.12.0](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.11.0...tad-v0.12.0) (2026-12-09)


### Features

* tad init in a folder puts the pin and the workflow at the repository's root ([#113](https://github.com/creation-guidelines/tad-engine/issues/113)) ([52bb13d](https://github.com/creation-guidelines/tad-engine/commit/52bb13d4b867d390a2f9b6f97618aefa63b53846))


### Bug Fixes

* tad engine installs whole when runs install at once, and leaves a whole install ([#110](https://github.com/creation-guidelines/tad-engine/issues/110)) ([e723e07](https://github.com/creation-guidelines/tad-engine/commit/e723e07a35a7904eba1f064c2546907a65993042))

## [0.11.0](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.10.1...tad-v0.11.0) (2026-12-09)


### Features

* tad q, r and sql write rows as csv when stdout is not a terminal ([#107](https://github.com/creation-guidelines/tad-engine/issues/107)) ([d98b426](https://github.com/creation-guidelines/tad-engine/commit/d98b42631145ce6b080170aa6f03c821c5038251))

## [0.10.1](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.10.0...tad-v0.10.1) (2026-12-09)


### Bug Fixes

* update-pins moves pins in worktrees of its own, never in a follower's shared clone ([#104](https://github.com/creation-guidelines/tad-engine/issues/104)) ([14d7bbf](https://github.com/creation-guidelines/tad-engine/commit/14d7bbfb3c2a9675127a01cc8c4c85bb8e85f6d5))

## [0.10.0](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.9.0...tad-v0.10.0) (2026-12-08)


### Features

* tad publishes the schemas of tables.toml and tad.toml; tad init names it ([#100](https://github.com/creation-guidelines/tad-engine/issues/100)) ([61d8bb1](https://github.com/creation-guidelines/tad-engine/commit/61d8bb1d9f41bf66db257af22ff44c5a94daef1d))

## [0.9.0](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.8.0...tad-v0.9.0) (2026-12-07)


### Features

* pages = "on-demand" in tad.toml: render writes no pages, --docs DIR makes them ([#97](https://github.com/creation-guidelines/tad-engine/issues/97)) ([c93b7b5](https://github.com/creation-guidelines/tad-engine/commit/c93b7b566d743f7e3c9a43814fe72f533af5da31))

## [0.8.0](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.7.1...tad-v0.8.0) (2026-12-02)


### Features

* tad finds its base anywhere in a repository: walk up for tables.toml, else tad.toml's base ([#95](https://github.com/creation-guidelines/tad-engine/issues/95)) ([109e0d4](https://github.com/creation-guidelines/tad-engine/commit/109e0d41da12cadce85b0585a7e5f1f6505c8712))

## [0.7.1](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.7.0...tad-v0.7.1) (2026-11-17)


### Bug Fixes

* the table's one-field key names its rows to references (doc) ([#91](https://github.com/creation-guidelines/tad-engine/issues/91)) ([326eb0f](https://github.com/creation-guidelines/tad-engine/commit/326eb0f3d46626a9f9f5256b76d2d4369c8d2b6f))

## [0.7.0](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.6.0...tad-v0.7.0) (2026-11-17)


### Features

* tad init starts a bare database: declaration, data/, the pinned release, the CI check ([#85](https://github.com/creation-guidelines/tad-engine/issues/85)) ([c4b0dd8](https://github.com/creation-guidelines/tad-engine/commit/c4b0dd86c94d810832fdb378a898cb48855b7c6e))

## [0.6.0](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.5.0...tad-v0.6.0) (2026-11-17)


### Features

* named statements run by name with typed parameters; a command line declared with argenv ([#82](https://github.com/creation-guidelines/tad-engine/issues/82)) ([dca53ce](https://github.com/creation-guidelines/tad-engine/commit/dca53ceb978afadefaa726a7aeb814366f6e19d2))

## [0.5.0](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.4.0...tad-v0.5.0) (2026-11-12)


### Features

* tad engine: tad installs its own pinned DuckDB, fingerprint checked ([#72](https://github.com/creation-guidelines/tad-engine/issues/72)) ([49c2072](https://github.com/creation-guidelines/tad-engine/commit/49c2072fca6736622eb52eb5f1b8b48ae310a006))
* tad sql: SQL over the declared tables, DuckDB as the adapter ([#69](https://github.com/creation-guidelines/tad-engine/issues/69)) ([52b7c77](https://github.com/creation-guidelines/tad-engine/commit/52b7c77d26edddae4a0f132f0e90973539bec87e))


### Bug Fixes

* tad sql proven equal to the Python engine; takes comments and --file ([#71](https://github.com/creation-guidelines/tad-engine/issues/71)) ([f928832](https://github.com/creation-guidelines/tad-engine/commit/f92883278e921f2a098d19f16e4ed4ac14fda626))

## [0.4.0](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.3.0...tad-v0.4.0) (2026-11-11)


### Features

* check_row, extra fields and dated rows - what ocoeco's shared language needs ([#56](https://github.com/creation-guidelines/tad-engine/issues/56)) ([ed98ffb](https://github.com/creation-guidelines/tad-engine/commit/ed98ffb3f4550a37945832f1af211f5ab89bcdf0))

## [0.3.0](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.2.0...tad-v0.3.0) (2026-11-11)


### Features

* **render:** presentation declared as data - site, pages, groups, labels, relation words ([#53](https://github.com/creation-guidelines/tad-engine/issues/53)) ([579d729](https://github.com/creation-guidelines/tad-engine/commit/579d7295352c73cabe3305dc56497efca4492ec3))

## [0.2.0](https://github.com/creation-guidelines/tad-engine/compare/tad-v0.1.0...tad-v0.2.0) (2026-11-11)


### Features

* **render:** the notice on every page names tad, not the retired Python renderer ([#49](https://github.com/creation-guidelines/tad-engine/issues/49)) ([5e4f67d](https://github.com/creation-guidelines/tad-engine/commit/5e4f67d2efd69f34d8c33129abab0e45a15caed5))
