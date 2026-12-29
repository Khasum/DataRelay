#!/usr/bin/env bash
set +e
printf '=== timestamp ===\n'; date -Is
printf '=== route_to_windows_10g ===\n'; ip route get 192.168.16.33; echo route_rc=$?
printf '=== ping_windows_10g_100 ===\n'; ping -c 100 -W 1 192.168.16.33 2>&1; echo ping_rc=$?
printf '=== df_probe_from_orin ===\n'; ping -M do -s 8972 -c 4 192.168.16.33 2>&1; echo df8972_rc=$?
printf '=== end ===\n'; date -Is