#!/usr/bin/env bash
set +e
for n in 8900 8938 8940 8966 8972; do echo ===payload=$n===; ping -M do -s "$n" -c 2 -W 1 192.168.16.33 2>&1; echo rc=$?; done