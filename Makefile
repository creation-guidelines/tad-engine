# The checks every change passes, declared once (one-research's backlog item checks-declared-once): what land's local
# route runs on the merged tree before main moves (`land --route local`), and all GitHub's rust workflow runs.

# Where oco/'s .sql stands: git's status of it and a hash of each .sql and style file, so that a file tad fmt changes
# is seen even where git already called it modified. Read-only: the index is the developer's.
OCO_SQL_STATE = ( git status --porcelain -- oco; find oco \( -name '*.sql' -o -name .sql-formatter.json \) | sort | xargs sha256sum ) | sha256sum

.PHONY: land-check
land-check:
	cd tad && cargo fmt --check
	cd tad && cargo clippy --all-targets --locked -- -D warnings
	cd tad && cargo run --locked -- engine   # the pinned DuckDB, which the tests that ask tad q need
# tad's own .sql laid out by tad fmt (which installs its pinned sql-formatter, as the real-formatter tests below
# need); what it changes was not committed, and fails the check, as the canonical-data diff of tad init's CI does.
# The build comes first, so that a build failure is not read as a layout one.
	cd tad && cargo build --locked -q
	before=$$( $(OCO_SQL_STATE) ) && (cd tad && cargo run --locked -q -- fmt) && test "$$before" = "$$( $(OCO_SQL_STATE) )" || { echo "oco/'s .sql is not laid out as tad fmt does it: run tad fmt in oco/, and commit what it changes"; exit 1; }
	cd tad && cargo test --locked
	cd tad && cargo run --locked -q -- check   # tad's own records (oco/), held to oco/tables.toml
