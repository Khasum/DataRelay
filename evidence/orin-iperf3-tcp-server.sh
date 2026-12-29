#!/usr/bin/env bash
set +e
rm -f /home/nvidia/iperf3-10g-udp.log /home/nvidia/iperf3-10g-udp.pid
nohup iperf3 -s -1 -p 5202 >/home/nvidia/iperf3-10g-udp.log 2>&1 & echo $! >/home/nvidia/iperf3-10g-udp.pid
printf 'server_pid=%s\n' "$(cat /home/nvidia/iperf3-10g-udp.pid)"