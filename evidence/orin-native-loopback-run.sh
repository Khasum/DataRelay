#!/usr/bin/env bash
set +e
cd /home/nvidia/DataRelay-native
export PATH=/home/nvidia/.local/rust-1.101.0/bin:$PATH
rm -f /home/nvidia/native-loop-engine.stdout /home/nvidia/native-loop-engine.stderr /home/nvidia/native-loop-recv.stdout /home/nvidia/native-loop-recv.stderr /home/nvidia/native-loop-recv.jsonl /home/nvidia/native-loop-send.stdout /home/nvidia/native-loop-send.stderr /home/nvidia/native-loop-send.jsonl
./target/debug/datarelay-engine --config /home/nvidia/orin-native-loopback-config.json >/home/nvidia/native-loop-engine.stdout 2>/home/nvidia/native-loop-engine.stderr & ep=$!
printf 'engine_pid=%s\n' "$ep"
sleep 1
python3 /home/nvidia/orin-datarelay-receiver.py 127.0.0.1 16001 200 5 /home/nvidia/native-loop-recv.jsonl >/home/nvidia/native-loop-recv.stdout 2>/home/nvidia/native-loop-recv.stderr & rp=$!
sleep 0.2
python3 /home/nvidia/orin-datarelay-sender.py 127.0.0.1 15001 200 10000 /home/nvidia/native-loop-send.jsonl >/home/nvidia/native-loop-send.stdout 2>/home/nvidia/native-loop-send.stderr
send_rc=$?
wait $rp; recv_rc=$?
kill -TERM $ep 2>/dev/null; wait $ep; engine_rc=$?
printf 'send_rc=%s recv_rc=%s engine_wait_rc=%s\n' "$send_rc" "$recv_rc" "$engine_rc"
cat /home/nvidia/native-loop-engine.stdout
cat /home/nvidia/native-loop-engine.stderr
cat /home/nvidia/native-loop-send.stdout
cat /home/nvidia/native-loop-recv.stdout