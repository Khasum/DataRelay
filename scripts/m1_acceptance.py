import copy
import json
import queue
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ENGINE = ROOT / "target" / "debug" / "datarelay-engine.exe"
SEND = ROOT / "target" / "debug" / "relay-send.exe"
RECV = ROOT / "target" / "debug" / "relay-recv.exe"
BASE = json.loads((ROOT / "config" / "thermal-demo.json").read_text(encoding="utf-8-sig"))


_used_ports = set()


def free_port():
    # Windows may briefly retain a just-closed endpoint. Retry and avoid
    # selecting the same numeric port for concurrent TCP/UDP cases.
    for _ in range(20):
        s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        try:
            s.bind(("127.0.0.1", 0))
            p = s.getsockname()[1]
        except OSError:
            continue
        finally:
            s.close()
        if p not in _used_ports:
            _used_ports.add(p)
            return p
    raise RuntimeError("could not select a free loopback port after retries")


def reader(proc, out):
    for line in proc.stdout:
        out.put(line.rstrip())


def wait_line(proc, q, needle, timeout=8):
    end = time.time() + timeout
    seen = []
    while time.time() < end:
        try:
            line = q.get(timeout=max(0.05, end - time.time()))
        except queue.Empty:
            break
        seen.append(line)
        if needle in line:
            return seen
    raise RuntimeError(f"process did not report {needle}: {seen}")


def run_case(name, receiver_count, sends):
    tcp, udp = free_port(), free_port()
    cfg = copy.deepcopy(BASE)
    cfg["inputs"][0]["bind"] = f"127.0.0.1:{tcp}"
    cfg["outputs"][0]["target"] = f"127.0.0.1:{udp}"
    with tempfile.TemporaryDirectory(prefix=f"datarelay-{name}-") as d:
        config = Path(d) / "config.json"
        config.write_text(json.dumps(cfg), encoding="utf-8")
        recv = subprocess.Popen(
            [str(RECV), "--bind", f"127.0.0.1:{udp}", "--count", str(receiver_count), "--timeout-ms", "10000"],
            cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace",
        )
        rq = queue.Queue()
        threading.Thread(target=reader, args=(recv, rq), daemon=True).start()
        receiver_log = wait_line(recv, rq, "READY")
        engine = subprocess.Popen(
            [str(ENGINE), "--config", str(config)],
            cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace",
        )
        eq = queue.Queue()
        threading.Thread(target=reader, args=(engine, eq), daemon=True).start()
        engine_log = wait_line(engine, eq, "LISTENING")
        for chunks in sends:
            completed = subprocess.run(
                [str(SEND), "--addr", f"127.0.0.1:{tcp}", "--chunks", chunks],
                cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace", check=True,
            )
            engine_log.append(completed.stdout.strip())
        try:
            recv.wait(timeout=12)
        except subprocess.TimeoutExpired:
            recv.kill()
            raise RuntimeError(f"{name}: receiver timeout")
        engine.terminate()
        try:
            engine.wait(timeout=2)
        except subprocess.TimeoutExpired:
            engine.kill()
        rest = []
        while not rq.empty():
            rest.append(rq.get_nowait())
        while not eq.empty():
            rest.append(eq.get_nowait())
        receiver_log.extend(rest)
        return {"name": name, "receiver_exit": recv.returncode, "log": receiver_log + engine_log}


def invalid_cases():
    cases = []
    x = copy.deepcopy(BASE); x["protocols"].append(copy.deepcopy(x["protocols"][0])); cases.append(("duplicate-id", x))
    x = copy.deepcopy(BASE); x["inputs"][0]["protocol"] = "missing@9"; cases.append(("bad-reference", x))
    x = copy.deepcopy(BASE); x["protocols"][0]["fields"][1]["offset"] = 2; cases.append(("field-overrun", x))
    x = copy.deepcopy(BASE); x["inputs"][0]["framing"]["fixed_bytes"] = 4; cases.append(("length-mismatch", x))
    x = copy.deepcopy(BASE); x["inputs"][0]["bind"] = "127.0.0.1:0"; cases.append(("port-zero", x))
    x = copy.deepcopy(BASE); x["inputs"][0]["mode"] = "udp_listen"; cases.append(("unsupported-mode", x))
    x = copy.deepcopy(BASE); x["unexpected"] = True; cases.append(("unknown-key", x))
    results = []
    for name, cfg in cases:
        with tempfile.TemporaryDirectory(prefix=f"datarelay-invalid-{name}-") as d:
            path = Path(d) / "bad.json"
            path.write_text(json.dumps(cfg), encoding="utf-8")
            p = subprocess.run([str(ENGINE), "--config", str(path)], cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace")
            results.append({"name": name, "exit": p.returncode, "stderr": p.stderr.strip() or p.stdout.strip()})
    return results


def main():
    if not ENGINE.exists() or not SEND.exists() or not RECV.exists():
        raise SystemExit("run cargo build --workspace first")
    results = [
        run_case("T02", 2, ["070109|07FFDD"]),
        run_case("T03", 4, ["07|0109|0701|09|070109|07FFDD"]),
        run_case("T04", 1, ["070FA00701", "07FFDD"]),
    ]
    bad = invalid_cases()
    assert all(x["receiver_exit"] == 0 for x in results)
    assert all(x["exit"] == 2 for x in bad)
    print(json.dumps({"m1": results, "t05": bad}, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
