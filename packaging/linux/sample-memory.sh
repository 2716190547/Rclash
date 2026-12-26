#!/usr/bin/env bash
# Read a single existing process. Do not launch, terminate or reconfigure a proxy.
set -euo pipefail
if [[ $# != 1 || ! $1 =~ ^[1-9][0-9]*$ ]]; then
  echo "Usage: $0 PID" >&2
  exit 2
fi
# Pin the proc directory so PID reuse cannot silently change the process.
cd "/proc/$1"
if [[ ! -r smaps_rollup ]]; then
  echo "Cannot read /proc/$1/smaps_rollup" >&2
  exit 1
fi
printf 'elapsed_s,rss_kib,pss_kib,uss_kib,pss_anon_kib,peak_rss_kib,threads\n'
while [[ -r smaps_rollup ]]; do
  awk -v elapsed="$SECONDS" '
    /^(Rss|Pss|Private_Clean|Private_Dirty|Pss_Anon|VmHWM|Threads):/ { value[$1] = $2 }
    END {
      if (!("Pss:" in value)) exit 1
      printf "%d,%s,%s,%d,%s,%s,%s\n", elapsed, value["Rss:"], value["Pss:"],
        value["Private_Clean:"] + value["Private_Dirty:"], value["Pss_Anon:"],
        value["VmHWM:"], value["Threads:"]
    }
  ' smaps_rollup status
  sleep 5
done
