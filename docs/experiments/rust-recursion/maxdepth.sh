#!/bin/bash
# usage: maxdepth.sh <binary> <variant> <stack_mib> <cap> ; prints largest working n (within ~1%)
bin=$1; v=$2; mib=$3; cap=$4
ok(){ $bin $v $1 $mib >/dev/null 2>&1; }
lo=1000; ok $lo || { echo "fails at 1000"; exit; }
hi=$lo
while :; do hi=$((hi*2)); if [ $hi -gt $cap ]; then ok $cap && { echo ">=$cap"; exit; }; hi=$cap; ok $hi && { echo ">=$cap"; exit; }; break; fi; if ok $hi; then lo=$hi; else break; fi; done
while [ $((hi-lo)) -gt $((lo/100+1)) ]; do mid=$(( (lo+hi)/2 )); if ok $mid; then lo=$mid; else hi=$mid; fi; done
echo $lo
