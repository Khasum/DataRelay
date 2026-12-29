#!/usr/bin/env bash
set +e
cd /home/nvidia/DataRelay-native
export PATH=/home/nvidia/.local/rust-1.101.0/bin:$PATH
rm -f /home/nvidia/native-cross-engine.stdout /home/nvidia/native-cross-engine.stderr /home/nvidia/native-cross-engine.pid
./target/debug/datarelay-engine --config /home/nvidia/orin-native-10gbe-cross-config.json >/home/nvidia/native-cross-engine.stdout 2>/home/nvidia/native-cross-engine.stderr &
ep=$!; echo "$ep" >/home/nvidia/native-cross-engine.pid
sleep 1
printf 'engine_pid=%s\n' "$ep"
printf 'engine_alive='; kill -0 "$ep" 2>/dev/null; echo $?
head -n 3 /home/nvidia/native-cross-engine.stdout