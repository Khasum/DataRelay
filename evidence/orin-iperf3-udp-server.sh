#!/usr/bin/env bash
set +e
rm -f /home/nvidia/iperf3-10g-tcp.log /home/nvidia/iperf3-10g-tcp.pid
nohup iperf3 -s -1 -p 5201 >/home/nvidia/iperf3-10g-tcp.log 2>&1 & echo $! >/home/nvidia/iperf3-10g-tcp.pid
printf 'server_pid=%s\n' "$(cat /home/nvidia/iperf3-10g-tcp.pid)"