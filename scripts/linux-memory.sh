#!/usr/bin/env bash
set -euo pipefail
scenario=${1:?usage: bash scripts/linux-memory.sh SCENARIO APP_PID [CORE_PID]}
shift
(( $# >= 1 && $# <= 2 )) || exit 2
role=app
for pid in "$@"; do
  [[ $pid =~ ^[1-9][0-9]*$ ]] || exit 2
  awk -v when="$(date -u +%FT%TZ)" -v scenario="$scenario" -v role="$role" -v pid="$pid" '
    $1 == "Rss:" {rss=$2}
    $1 == "Pss:" {pss=$2}
    $1 == "Private_Clean:" || $1 == "Private_Dirty:" {private+=$2}
    END {
      if (rss == "" || pss == "") exit 1
      printf "%s\t%s\t%s\t%d\t%d\t%d\t%d\n", when,scenario,role,pid,rss,pss,private
    }' "/proc/$pid/smaps_rollup"
  role=core
done
