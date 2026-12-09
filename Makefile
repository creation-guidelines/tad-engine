# The checks every change passes, declared once (one-research's backlog item checks-declared-once): what land's local
# route runs on the merged tree before main moves (`land --route local`), and all GitHub's rust workflow runs.
.PHONY: land-check
land-check:
	cd tad && cargo fmt --check
	cd tad && cargo clippy --all-targets --locked -- -D warnings
	cd tad && cargo run --locked -- engine   # the pinned DuckDB, which the tests that ask tad q need
	cd tad && cargo test --locked
	cd tad && cargo run --locked -q -- check   # tad's own records (oco/), held to oco/tables.toml
