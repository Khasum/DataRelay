#!/usr/bin/env bash
set +e
printf '=== timestamp ===\n'; date -Is; printf 'date_rc=%s\n' "$?"
printf '=== ssh_peer_discovery ===\n'; printf 'SSH_CLIENT=%s\n' "$SSH_CLIENT"; peer=$(printf '%s\n' "$SSH_CLIENT" | awk '{print $1}'); printf 'peer_ipv4=%s\n' "$peer"; printf 'peer_rc=%s\n' "$?"
printf '=== identity_and_os ===\n'; hostname; whoami; id; uname -a; cat /etc/os-release; printf 'identity_os_rc=%s\n' "$?"
printf '=== device_model ===\n'; cat /proc/device-tree/model 2>&1; printf '\ndevice_model_rc=%s\n' "$?"
printf '=== tool_availability ===\n'; for c in ip ethtool ss ping iperf3 python3 cargo rustc; do command -v "$c" 2>&1; printf '%s_rc=%s\n' "$c" "$?"; done
printf '=== ip_link ===\n'; ip -br link; printf 'ip_br_link_rc=%s\n' "$?"; ip -details link show; printf 'ip_details_link_rc=%s\n' "$?"
printf '=== ip_addr ===\n'; ip -br addr; printf 'ip_br_addr_rc=%s\n' "$?"; ip addr show; printf 'ip_addr_rc=%s\n' "$?"
printf '=== mtu_per_interface ===\n'; for p in /sys/class/net/*; do i=$(basename "$p"); printf 'interface=%s mtu=' "$i"; cat "$p/mtu"; printf ' mtu_rc=%s\n' "$?"; done
printf '=== routes_ipv4 ===\n'; ip -4 route show; printf 'ip4_route_rc=%s\n' "$?"
printf '=== routes_ipv6 ===\n'; ip -6 route show; printf 'ip6_route_rc=%s\n' "$?"
printf '=== ethtool_per_interface ===\n'; for p in /sys/class/net/*; do i=$(basename "$p"); printf -- '--- interface=%s ---\n' "$i"; ethtool "$i" 2>&1; printf 'ethtool_%s_rc=%s\n' "$i" "$?"; done
printf '=== ping_peer_100 ===\n'; if [ -n "$peer" ]; then ping -c 100 -W 1 "$peer" 2>&1; printf 'ping_100_rc=%s\n' "$?"; else printf 'peer_missing\n'; printf 'ping_100_rc=125\n'; fi
printf '=== iperf3_peer_attempt ===\n'; if [ -n "$peer" ]; then iperf3 -c "$peer" -p 5201 -t 5 -J 2>&1; printf 'iperf3_peer_rc=%s\n' "$?"; else printf 'peer_missing\n'; printf 'iperf3_peer_rc=125\n'; fi
printf '=== listeners ===\n'; ss -lntup 2>&1; printf 'ss_rc=%s\n' "$?"
printf '=== end_timestamp ===\n'; date -Is