#!/bin/sh
# Brings every repository that uses tad to tad's latest release: the pin in its bin/install-tad.sh
# moved, the data re-canonicalized and the .sql laid out by the new tad, then landed through
# land - so each repository's own CI decides. Run weekly by the lab machine.
#   update-pins.sh [OWNER/REPO...]    (default: the repositories listed in ./consumers)
# Each repository's shared clone under ~/Projects is only fetched, never switched or reset: a pin is moved in a
# worktree of the run's own, branch build/tad-VERSION from origin/main in the worktree home
# (${AGENT_WORKTREES:-~/.local/share/agent-worktrees}/REPO/build/tad-VERSION, the place ideal-agent's branch
# gives a branch), removed when that repository's turn ends, landed or not (decision
# 2026-12-09-update-pins-in-a-worktree-of-its-own).
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
latest=$(gh release list -R creation-guidelines/tad-engine --limit 50 --json tagName -q '[.[].tagName | select(startswith("tad-v"))] | first' | sed 's/^tad-v//')
[ -n "$latest" ] || { echo "update-pins: no tad release found" >&2; exit 1; }
repos="$*"; [ -n "$repos" ] || repos=$(grep -vE '^[[:space:]]*(#|$)' "$here/consumers")
worktrees="${AGENT_WORKTREES:-$HOME/.local/share/agent-worktrees}"
case "$worktrees" in /*) ;; *) echo "update-pins: AGENT_WORKTREES must be an absolute path, not $worktrees" >&2; exit 2 ;; esac
failed=0
for r in $repos; do
	dir="$HOME/Projects/$r"
	[ -d "$dir" ] || { echo "$r: not cloned at $dir" >&2; failed=1; continue; }
	git -C "$dir" fetch -q origin || { echo "$r: could not fetch its origin" >&2; failed=1; continue; }
	# shellcheck disable=SC2016 # the $ is the pin line's own, matched as text
	pin=$(git -C "$dir" show origin/main:bin/install-tad.sh | sed -n 's/^version="\${TAD_VERSION:-\([^}]*\)}"$/\1/p')
	[ -n "$pin" ] || { echo "$r: no pin in bin/install-tad.sh" >&2; failed=1; continue; }
	if [ "$pin" = "$latest" ]; then echo "$r: tad $pin, current"; continue; fi
	# from tad 0.13.0 the changed: line is on stderr, which ikb reads from 0.11.1 on (backlog pins-wait-for-ikb):
	# a base below 0.13.0 whose own ikb pin is older keeps its tad pin, and moves on the first run after its ikb
	# pin has reached 0.11.1; a base already past 0.13.0 moves on, as the change is already in its pin
	# shellcheck disable=SC2016 # the $ is the pin line's own, matched as text
	ikb=$(git -C "$dir" show origin/main:bin/install-ikb.sh 2>/dev/null | sed -n 's/^version="\${IKB_VERSION:-\([^}]*\)}".*$/\1/p')
	if [ -n "$ikb" ] && [ "$(printf '%s\n' 0.13.0 "$latest" | sort -V | head -n 1)" = 0.13.0 ] && [ "$(printf '%s\n' 0.13.0 "$pin" | sort -V | head -n 1)" != 0.13.0 ] && [ "$(printf '%s\n' 0.11.1 "$ikb" | sort -V | head -n 1)" != 0.11.1 ]; then
		echo "$r: tad $pin, waits for its ikb pin ($ikb) to reach 0.11.1 before tad $latest"
		continue
	fi
	wt="$worktrees/$(basename "$dir")/build/tad-$latest"
	# the subshell stops at its first failing command and, however it ends, removes the worktree and its branch
	set +e
	(
		set -e
		# a worktree a killed run left behind is the same branch's: replaced, not added beside
		git -C "$dir" worktree prune
		git -C "$dir" worktree remove --force "$wt" 2>/dev/null || true
		git -C "$dir" worktree add -q -B "build/tad-$latest" "$wt" origin/main || { echo "$r: could not make its worktree at $wt" >&2; exit 1; }
		bin=
		trap 'cd /; git -C "$dir" worktree remove --force "$wt" || echo "$r: could not remove $wt" >&2; git -C "$dir" branch -q -D "build/tad-$latest" 2>/dev/null || true; rm -rf "$bin" || true' EXIT
		trap 'exit 1' INT TERM HUP
		bin=$(mktemp -d)
		cd "$wt"
		sed -i "s/^version=\"\${TAD_VERSION:-$pin}\"\$/version=\"\${TAD_VERSION:-$latest}\"/" bin/install-tad.sh
		grep -q "TAD_VERSION:-$latest}" bin/install-tad.sh || { echo "$r: the pin did not move" >&2; exit 1; }
		TAD_DEST="$bin" TAD_VERSION="$latest" ./bin/install-tad.sh >/dev/null
		# a base started by tad init has no Makefile, and a Makefile may have no canon target (ideal-knowledge-base):
		# then tad itself canonicalizes
		if [ -f Makefile ] && make -n canon >/dev/null 2>&1; then
			PATH="$bin:$PATH" make canon >/dev/null
		else
			"$bin/tad" canon >/dev/null
		fi
		# and the .sql laid out by the new tad's fmt (it never refuses: what it cannot lay out it says and leaves)
		# (a tad without fmt, or a fmt that fails, does not fail the bump)
		"$bin/tad" fmt >/dev/null || echo "$r: tad fmt failed, the .sql stays as it is" >&2
		n=$(git status --porcelain | wc -l)
		if grep -q '^glimpses = ' oco.toml 2>/dev/null; then
			OCOECO_BY="${OCOECO_BY:-tad update-pins}" ocoeco glimpse "tad $latest: the pin moved, the data re-canonicalized" --kind build >/dev/null
			GIT_AUTHOR_NAME="${GIT_NAME:-tad update-pins}" GIT_COMMITTER_NAME="${GIT_NAME:-tad update-pins}" GIT_AUTHOR_EMAIL="${GIT_EMAIL:-agent@creation-guidelines}" GIT_COMMITTER_EMAIL="${GIT_EMAIL:-agent@creation-guidelines}" ocoeco commit >/dev/null
		else
			git add -A
			git -c user.name="${GIT_NAME:-tad update-pins}" -c user.email="${GIT_EMAIL:-agent@creation-guidelines}" commit -qm "build: tad $latest" -m "The pin moves from $pin to $latest; the data re-canonicalized by it ($n files changed)."
		fi
		if land >/dev/null 2>&1; then echo "$r: tad $pin -> $latest, landed ($n files)"; else echo "$r: tad $latest refused by land or its checks; build/tad-$latest stays only as the pull request land opened, if it got that far" >&2; exit 1; fi
	)
	# shellcheck disable=SC2181 # an if around the subshell would turn its set -e off
	[ $? -eq 0 ] || { echo "$r: the move to tad $latest stopped (the lines above say where)" >&2; failed=1; }
	set -e
done
exit $failed
