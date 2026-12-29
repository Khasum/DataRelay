#!/usr/bin/env bash
set +e
if [ -f /home/nvidia/native-cross-engine.pid ]; then ep=$(cat /home/nvidia/native-cross-engine.pid); kill -TERM "$ep" 2>/dev/null; krc=$?; wait "$ep" 2>/dev/null; wrc=$?; echo kill_rc=$krc; echo wait_rc=$wrc; else echo pid_missing; fi
cat /home/nvidia/native-cross-engine.stdout
cat /home/nvidia/native-cross-engine.stderr