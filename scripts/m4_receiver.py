from __future__ import annotations
import argparse, json, socket, time
p=argparse.ArgumentParser(); p.add_argument('--bind',required=True); p.add_argument('--count',type=int,default=36); p.add_argument('--timeout-ms',type=int,default=8000); p.add_argument('--out',required=True); a=p.parse_args()
h,a_port=a.bind.rsplit(':',1); s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM); s.bind((h,int(a_port))); s.settimeout(a.timeout_ms/1000)
packets=[]; error=None; started=time.time()
while len(packets)<a.count:
 try: packets.append(s.recvfrom(65535)[0])
 except Exception as e: error=str(e); break
result={'bind':a.bind,'count':len(packets),'sizes':[len(x) for x in packets],'hex':[x.hex() for x in packets],'error':error,'elapsed_ms':round((time.time()-started)*1000,3)}
open(a.out,'w',encoding='utf-8').write(json.dumps(result))
s.close()
