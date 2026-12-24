# tad

**tad is an open, transparent, easily accessible database.** Open: plain text in git, under a free licence,
readable and changeable by anyone with an editor, nothing hidden in a binary store. Transparent: every row is
checked against tables declared as data, every change is a reviewable one-line diff. Easily accessible: no
server to run, no schema migration to learn - one small program, and the data opens in any tool.

**tad** keeps a small database as plain text in git, with three ways into the same data: **files** you can
read and diff (one JSON object per line, one file per table, so a change to one row is a one-line diff),
**text** you can reshape with jq and Miller, and **SQL** with joins (DuckDB), every change brought back to
the same canonical files. That is tad's whole concern: what is done with the data - pages, the observatory, anything else -
belongs to the tools that use it (`2026-11-12-tad-is-text-as-data`). Why, and what was weighed: the research `why-tad-exists` in this repository's data. Each repository
declares its tables as data in `tables.toml`, and tad checks every row against it, keeps the files
in one canonical form, and edits a row only when the result still checks out.

```
tad init DIR                   # start a bare database: tables.toml, data/, tad pinned to this release, the check CI runs
tad check                      # every row, every rule across tables, and every named statement parsed and bound
tad canon                      # rewrite data/ in canonical form (only when it checks out)
tad set TABLE --key ID --set field=value ...   # add or update one row, checked; nothing kept that breaks a rule
tad sql "SELECT ..." [--file F]   # ask the data in SQL (DuckDB): a query changes nothing; a change is kept only if every rule holds
tad query NAME --PARAM V ...    # (tad q) run queries/NAME.sql: a named query; it reads, and changes nothing
tad record NAME --PARAM V ...   # (tad r) run records/NAME.sql: a named record; kept only if every rule holds
                                # sql, q, r: rows as a box at a terminal, as csv through a pipe (--format box|csv|json|line|... to choose); `changed: TABLE` on stderr
tad fmt                        # lay out the base's .sql canonically (sql-formatter, style in .sql-formatter.json); never refuses
tad statements [queries|records]   # the named statements this place keeps, with their parameters
tad view build DIR [--engine local]   # the base as a static folder any web server serves: its tables as they are, a manifest, a page that asks them with DuckDB-Wasm in the reader's browser (tables, rows, links, named queries, read-only SQL); --engine local keeps the engine in the folder
tad view serve [DIR] [--listen ADDR]  # a folder (default: the base, built) on this machine, for a look before it is published
tad export sqlite|duckdb FILE  # the base as one database file any tool opens, with its keys: sqlite carries every declared key, duckdb the primary keys alone
tad completions bash|zsh|fish|nushell; tad man   # derived from the command line's contract (argenv)
tad engine                     # install the SQL engine tad uses: DuckDB's pinned binary, checked by fingerprint
tad declare --from-sql schema.sql   # translate a DuckDB schema into a declaration (refusing what it does not know)
```

## Starting a database

`tad init DIR` (`.` for here) starts a bare database and nothing of a domain: `tables.toml` with no table
yet, `data/`, `bin/install-tad.sh` pinning the release of tad that started it (the download checked
against the release's checksums), `.github/workflows/tad.yml` - the check CI runs: every row and rule
hold and the files are canonical. Where any of these files is there already it writes nothing. A knowledge base - standing tables for decisions, research and work, the about link, the
named queries an agent answers by - is grown on top of it by
[ideal-knowledge-base](https://github.com/grenudi/ideal-knowledge-base), which pins tad as tad's own
consumers do. This took the place of text-as-data-template's scaffold (decision `2026-11-17-tad-init`).

## Where the base is

tad, run anywhere inside a repository, finds its base by itself - no start line or CI step has to cd.
It walks up from the current folder to the repository's root for the nearest `tables.toml`; where there
is none, it reads `tad.toml` at the repository's root:

```toml
base = "knowledge-base"   # the folder the base lives in (default: the root)
```

The folder's name is free; one outside the repository is refused. `tad init DIR` in a folder of a
repository writes this `tad.toml` where there is none yet, and nothing for a base at the root; it puts
`bin/install-tad.sh` and `.github/workflows/tad.yml` at the repository's root, where GitHub reads a
workflow and the workflow's steps run without a cd - in the folder only beside a `tad.toml` that names
another base (decision `2026-12-09-init-puts-ci-at-the-root`). With
`--tables` given, tad looks for nothing (decision `2026-12-02-a-base-may-live-in-a-folder`).

## Named statements

What a place asks of its data, and how it writes it, is kept as SQL files beside `tables.toml`:
`queries/NAME.sql` read and change nothing (one that would change a table is refused); `records/NAME.sql`
write, and what they write is kept only if every row and rule still checks out, as with `tad sql`. The
leading comment is the statement's header: its first line says what it does, and each line beginning
`--NAME` declares a parameter as it is given on the command line, with its type (the declaration's
types), `?` when it may be left out (null), or `= DEFAULT` (`today` for a date):

```sql
-- A decision, with what was rejected.
-- --project   string        the place it is of
-- --decision  string
-- --rejected  string?
-- --date      date = today
INSERT INTO decisions (id, project, date, decision, rejected)
VALUES ($date || '-' || $project, $project, $date, $decision, $rejected);
```

`tad r decision --project lab-tools --decision "..."` runs it. In the body `$NAME` (`$run_at` for
`--run-at`) is written by tad as a literal of its type - a value that is not of its type is refused,
and a string can never close its quotes - and never inside quoted text or a comment. A new statement is
a file in the same change as the work that needs it: tad is not released for it. The shell completions
ask tad for the names as they complete them (`tad statements queries`), so they are always the place's own.

## Laying out the statements

`tad fmt` lays out every `.sql` in the base's `queries/` and `records/` the same way, by
[sql-formatter](https://github.com/sql-formatter-org/sql-formatter) (dialect DuckDB): each clause on its own
line, one argument a line in a long call, `AND`/`OR` leading, `||` chains one operand a line with the operator
leading; keywords, names and the leading `--` header are kept as written. It runs sql-formatter as a pinned
binary tad installs for itself on first use (checked by fingerprint, like DuckDB; `TAD_SQL_FORMATTER` names
another), writes a file back only where it changed, and says each one on stderr (`laid out: queries/next.sql`).

The style is a file in each folder, `.sql-formatter.json` (sql-formatter's own options). Where a folder has none,
`tad fmt` writes the default and adds it to git; one that is there is read as it is, so a base fine-tunes its
layout there. A new layout is written only where it still parses in DuckDB: the formatter's own output is checked
by DuckDB's parser, which runs none of it (sql-formatter puts adjacent strings split across lines on one line, a
syntax error). tad fmt asks tad's DuckDB (`TAD_DUCKDB` names another), installing it the first time a file would
change, so a base laid out already needs none. It never refuses: a file the formatter cannot parse, one whose header
comment would change or whose layout would not parse, a formatter that cannot be installed, a git that will not add -
each is said, the file left as it is, and the exit is 0.
A CI step that runs `tad fmt` and then checks `git diff` catches what was not committed (`tad init` writes one).
It is no check of the statements: `tad check` is.

## Checking the statements

`tad check` checks the rows and then every `.sql` in `queries/` and `records/`: each file's header is read as
`tad q` and `tad r` read it, each `$NAME` written as a stand-in literal of its type, and each of its statements
parsed and bound by tad's DuckDB under `EXPLAIN` against the declared tables - nothing runs, but a `CREATE`,
`ALTER` or `DROP` in the empty database in memory, so that what follows it can name what it makes. So a
statement that does not parse, or that names a table, column or function that is not there, is a problem, named
by file and line, and the exit is 1:

```
queries/author-waits.sql:14: Binder Error: Referenced column "waits_kind" not found in FROM clause!
```

While it binds, DuckDB may read or write no file, reach no network, read no environment and fetch no
extension, so a check of a statement touches nothing. What cannot be bound without what the check does not have -
a file the statement reads, a URL, an extension, a name a parameter chooses, or what a statement before it
could not make for one of these reasons - is parsed only, and said on stderr (`parsed, not bound: ...`); it is
no problem. A base with statements needs DuckDB for it (`TAD_DUCKDB`, else tad's pinned one, installed when it is not there); where there is
none, the check fails rather than say all is well. A base with no statements needs none.

## The declaration

`tables.toml` declares each table (after Frictionless Data's [Table Schema](https://specs.frictionlessdata.io/table-schema/)):
its `key`, and its `fields` - each with a `name`, a `type` (`string`, `integer`, `number`, `boolean`,
`date`, `datetime` or `list`), and as needed `required`, `enum`, `pattern`, `starts_with`, `minimum`
and `maximum`. A table may also say which pairs of fields must differ (`distinct`) and which field a
given field requires (`requires`). A table may allow fields it does not name (`extra_fields = true`, for a shared minimum that
projects extend) and name the field a new row is dated by (`dated`, filled with today by `tad set`). Rules across tables: `unique_ids` (ids unique across tables),
`references` (a field names a row of other tables), `appears_in` (every row is cited somewhere) and
`no_mirror` (a symmetric relation is not recorded both ways). A row is named by the table's key when that is one field, else by `id`.

## The web viewer

`tad view build DIR` writes a plain static folder: the base's tables as they are in git (`data/TABLE.json`,
byte for byte), a manifest tad makes from the declaration (`tad-view.json`: the load script, the references,
the named queries with their typed parameters), and a small page that runs the load script in
[DuckDB-Wasm](https://github.com/duckdb/duckdb-wasm) in the reader's browser. The reader sees the tables, their
rows, the links along the declared references, the named queries as forms, and can write free SQL - read-only,
a statement the engine itself does not read as one that only reads is not run. Nothing is kept; reload and it is
as it was. The engine is single-threaded, so no COOP/COEP header is asked of the host: any static host serves
the folder. Run again with nothing changed, the build writes nothing; it never writes in the base's own
folders. The viewer's title is one presentation key of `tables.toml`:

```toml
[site]
title = "My base"
```

### Seeing it: `tad view serve`

A browser will not start a worker or fetch a file from `file://`, so the folder needs a server. `tad view serve [DIR]`
is the smallest one - Rust's standard library alone, nothing to install: it answers GET and HEAD for the files of
DIR (`.wasm` as `application/wasm`, `.js`, `.json` and `.html` with their types), and nothing outside it - not
by `..`, however it is encoded, not by a link out of the folder, and not a name with a dot in front (`.env`,
`.git/...`). It is for a look on this machine and holds to that: a request's head must arrive within ten
seconds, at most 64 connections are answered at once, and a `Host` that is not this machine's (or the address
listened on) is refused, so that a page of another site whose name was rebound to 127.0.0.1 cannot read the
folder. With no DIR it builds the base into a scratch folder - one per base, `view/` under tad's own folder
(`TAD_HOME`), made for the user alone (mode 0700, its owner checked), named by a hash of the base's place and
built again in place each run - and serves that. It listens on `127.0.0.1` at a free port and prints the
address alone on stdout; `--listen ADDR` (`HOST:PORT`, or a port on this machine alone) names another, and an
address that is not this machine's is warned of on stderr. It runs until stopped.

```
$ tad view serve
http://127.0.0.1:41873/
```

### The engine: the CDN's, or the folder's own

By default the page loads the pinned DuckDB-Wasm from jsDelivr (about 7 MB on a visitor's first visit, cached
after) and DuckDB-Wasm fetches its json extension from extensions.duckdb.org. `tad view build DIR --engine local`
keeps both in the folder instead: the pinned bundle (the module, the wasm and worker of each of the eh and mvp
bundles) and the json extension's wasm are downloaded once into tad's own folder (`TAD_HOME`), checked by SHA-256
- a file that does not match is never used - and copied into `DIR/engine/`, and the page loads them from there:
nothing is asked of jsDelivr or of DuckDB's host, which is what an offline or air-tight host needs. The cost is
size: measured, the engine is 80.6 MB (`duckdb-mvp.wasm` 41.3 MB, `duckdb-eh.wasm` 35.9 MB, the rest 3.4 MB), 80.9
MB with the oco/ base, the largest file within GitHub Pages' 100 MB file limit; a reader's browser fetches one of
the two wasm files, about 36 MB, uncompressed unless the host compresses. So the CDN stays the default, and
`--engine local` is for the host that must not depend on others. Every file is held to its pinned SHA-256 again
as it is copied, and read before the first file of the build is written, so that a failure leaves no half
folder. Where the last build kept the engine, `engine/` is the build's own: a later build removes what is in it
and is not the engine now - the files of an older pin, or all of it when the build takes the CDN - and nothing
outside `engine/`. `tad view serve` takes `--engine` too, with no DIR.

### Publishing

The folder is the whole product; where it is served is the host's concern, and tad depends on none. Publishing a
base on the web is its owner's decision: these are recipes, turned on nowhere.

**GitHub Pages, from a workflow** - three steps: tad from the repository's pinned release (`bin/install-tad.sh`,
which `tad init` writes and `bin/update-pins.sh` moves; the pin must be a release that has `tad view`), the build,
and Pages' two actions. In the repository's settings, Pages' source is "GitHub Actions". Copy this to
`.github/workflows/pages.yml`:

```yaml
name: pages
on:
  push:
    branches: [main]
  workflow_dispatch:
permissions:
  contents: read
  pages: write
  id-token: write
concurrency:
  group: pages
  cancel-in-progress: true
jobs:
  deploy:
    runs-on: ubuntu-latest
    environment:
      name: github-pages
      url: ${{ steps.deployment.outputs.page_url }}
    steps:
      - uses: actions/checkout@v7
      - name: tad, from its pinned release
        run: TAD_DEST="$HOME/.local/bin" ./bin/install-tad.sh && echo "$HOME/.local/bin" >> "$GITHUB_PATH"
      - name: the viewer
        run: tad view build _site
      - uses: actions/upload-pages-artifact@v5
        with:
          path: _site
      - id: deployment
        uses: actions/deploy-pages@v5
```

Add `--engine local` to the build step for a site that loads nothing from other hosts (80 MB; Pages' site limit
is 1 GB). The build needs no DuckDB: it only reads files. For a base in a folder of the repository, tad finds it
(see "Where the base is"); the workflow needs no `cd`.

**GitHub Pages, with no CI** - build locally into the folder Pages serves (`docs/` on the branch Pages is set to,
or a branch of its own) and commit it:

```
tad view build docs
git add docs && git commit -m "the viewer"
```

Pages' source is then "Deploy from a branch" and that folder. Whether the folder is current is a check of its own:
a build into a scratch folder is identical to it (`tad view build /tmp/check && diff -r /tmp/check docs`), which
a hook or a CI step can require.

**Any other static host** - Codeberg Pages, a web server's directory, an object store: `tad view build DIR` where it
serves from, or copy the built folder there. Nothing is asked of the host beyond serving files with their types
(`.wasm` as `application/wasm`, `.js` as JavaScript - the usual defaults); `tad view serve` shows what it will see.

## A database file: `tad export`

`tad export sqlite FILE` and `tad export duckdb FILE` write the base as one database file, for any tool that opens
SQLite or DuckDB - a graphical viewer draws the relations from its keys (DbGate, for one, set up in
[grenudi/tad-dbgate](https://github.com/grenudi/tad-dbgate)). Only what `tables.toml` declares becomes a key:

- **SQLite** carries every key: each table's `key` as its PRIMARY KEY, and a FOREIGN KEY for each
  `[[rules.references]]` and each table it names. The keys are declared and not enforced: the rows go in with foreign
  keys off, as SQLite leaves them unless a reader turns them on. A reference into a table keyed by several fields
  points at its `id` (tad names such a row by its id), which is unique only with the rest of the key - SQLite would
  refuse that key if it were enforced. This is the file that shows the relations.
- **DuckDB** carries the PRIMARY KEYs alone: DuckDB enforces every foreign key, and refuses one into several tables or
  into an id that is not unique on its own. It's the file for DuckDB's SQL.
- **Lists are never keys.** A `list` field, or a text holding several ids (comma-separated), is never a key: SQL
  relates one value to one row. A reference that can't become a key is named in a `no key:` line.

Values keep their declared types; in SQLite, dates are ISO text, booleans 0 or 1, and lists their JSON. Only declared
fields go in: a table with `extra_fields` is named in a `not in the file:` line. The export is as good as the base -
run `tad check` first: SQLite takes a value of the wrong type as it is, where DuckDB refuses it. The file is written
beside FILE first and replaces it only once whole, so a failed export leaves the old file as it was; a journal or
write-ahead log left beside the old file is removed with it, so that it is not replayed into the new one.

## Using it

A repository installs tad from a pinned release, checking it against the release's checksums
(see `bin/install-tad.sh` in any of the repositories below), and its CI runs `make verify`.
Releases are built by the [package conveyor](https://github.com/linux-package-distribution-oco/conveyor)
for x86_64 and aarch64: tarballs, `.deb` and `.rpm`, with checksums and signed provenance.

A pinned version is kept current by `bin/update-pins.sh`, run weekly on the lab machine: for each repository listed in
`consumers` it moves the pin, re-canonicalizes, and lands the change only if that repository's CI passes. It does so in a
worktree of its own (`build/tad-VERSION` under `${AGENT_WORKTREES:-~/.local/share/agent-worktrees}/REPO/`), removed
when it is done: a repository's shared clone under `~/Projects` is only fetched, never switched.

In use by: [linux-phone-oco/docs](https://github.com/linux-phone-oco/docs),
[software-engineering-canon](https://github.com/creation-guidelines/software-engineering-canon),
[ideal-project-playbook](https://github.com/creation-guidelines/ideal-project-playbook) and
[git-rhizoid.github.io](https://github.com/git-rhizoid/git-rhizoid.github.io).

## History

tad began as a Python engine on DuckDB, vendored into each repository. On 2026-11-11 it was rewritten
in Rust and proven equal before any repository switched: the same verdicts on all four repositories
and on sixteen deliberately broken copies, the same canonical bytes, the same edits, and the same 74
documents in both formats, byte for byte. The vendored copies had drifted (three of four were older);
the switch ended that. The Python engine's last version is in this repository's history at
commit 02da2bc (https://github.com/creation-guidelines/tad-engine/tree/02da2bc/engine).

## Licence

[0BSD](LICENSE).
