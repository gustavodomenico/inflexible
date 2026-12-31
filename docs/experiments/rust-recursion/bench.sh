#!/bin/bash
# usage: bench.sh <bin> <variant> <n> <mib> [runs]  -> median of time_ms over runs
bin=$1; v=$2; n=$3; mib=$4; runs=${5:-5}
for i in $(seq $runs); do $bin $v $n $mib 2>/dev/null | sed -n 's/.*time_ms=//p'; done | sort -n | awk '{a[NR]=$1} END{ if(NR==0) print "FAIL"; else print a[int((NR+1)/2)] " ms (" NR "/'$runs' ok)"}'
