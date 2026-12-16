#!/bin/bash
# best.sh <tag> <question numbers...> : the desk's best Haiku configuration.
# RUNS independent searches (each with its team stage), a revise pass over
# each run's answer, then one merge of the revised answers.
#
# Holdout result (desk questions 1 2 4 6 8 9 11 12 13 14 15 17 18 21 22 23,
# blind, one grader per two questions, 2026-12-14): one run 65.5%, one run
# revised 69.9%, merge of three plain runs 80.5%, merge of three revised
# runs 84.1%; the key-emails-only ceiling 81.4% in the same grading round.
# About $2.15 a question with RUNS=3.
#
# Env: DOOR, SEARCH_DOOR (as small.sh), RUNS (3), ASKER (as merge.sh).
set -u
HERE=$(cd "$(dirname "$0")" && pwd); GAME=$(dirname "$HERE")
TAG=${1:?tag}; shift
[ -n "${ASKER:-}" ] || ASKER="the person asking, who works from this whole collection of mail (it is no one person's mailbox)"
export ASKER
runs=()
for i in $(seq 1 "${RUNS:-3}"); do
  CEILING=0 REACH=0 bash "$HERE/small.sh" "$TAG-$i" "$@" > "$GAME/runs/$TAG-$i.small.log" 2>&1 &
  runs+=("$TAG-$i-team-rev")
done
wait
for i in $(seq 1 "${RUNS:-3}"); do
  bash "$GAME/team/revise.sh" "$TAG-$i-team" > "$GAME/runs/$TAG-$i-rev.log" 2>&1 &
done
wait
bash "$GAME/team/merge.sh" "$TAG" "${runs[@]}"
