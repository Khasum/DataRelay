from __future__ import annotations
import argparse, socket, time
from pathlib import Path

p=argparse.ArgumentParser(); p.add_argument('--addr',required=True); p.add_argument('--hex-file',required=True); p.add_argument('--split',type=int,default=0); p.add_argument('--delay-ms',type=int,default=0); p.add_argument('--hold-ms',type=int,default=0); p.add_argument('--half',action='store_true'); a=p.parse_args()
addr=a.addr.rsplit(':',1); endpoint=(addr[0],int(addr[1]))
data=bytes.fromhex(Path(a.hex_file).read_text().strip())
s=socket.create_connection(endpoint,timeout=5)
if a.half:
    n=len(data)//2; s.sendall(data[:n]);
    if a.hold_ms: time.sleep(a.hold_ms/1000)
    s.sendall(data[n:])
elif a.split and a.split>0:
    for i in range(0,len(data),a.split):
        s.sendall(data[i:i+a.split])
        if a.delay_ms: time.sleep(a.delay_ms/1000)
else: s.sendall(data)
if a.hold_ms and not a.half: time.sleep(a.hold_ms/1000)
s.close()
