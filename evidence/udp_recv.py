import json, socket, sys, time, struct
bind=sys.argv[1]; port=int(sys.argv[2]); idle=float(sys.argv[3]); expected=int(sys.argv[4]); size=int(sys.argv[5])
s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM); s.setsockopt(socket.SOL_SOCKET,socket.SO_RCVBUF,8*1024*1024); s.bind((bind,port)); s.settimeout(idle)
print(json.dumps({'listen':f'{bind}:{port}','ready':True,'expected':expected}),flush=True); seen=set(); total=0; peer=None; start=time.monotonic(); error=''
while True:
 try: b,peer=s.recvfrom(65535)
 except socket.timeout: break
 except Exception as e: error=repr(e); break
 total+=len(b)
 if len(b)>=8: seen.add(struct.unpack('!Q',b[:8])[0])
elapsed=time.monotonic()-start; missing=max(0,expected-len(seen)); print(json.dumps({'peer':f'{peer[0]}:{peer[1]}' if peer else None,'local':f'{bind}:{port}','datagrams_received':len(seen),'datagrams_expected':expected,'missing':missing,'duplicates_or_repeats':total//size-len(seen) if size else None,'bytes':total,'elapsed_s':elapsed,'mbps':total*8/elapsed/1e6 if elapsed else 0,'loss_pct':missing*100/expected if expected else 0,'error':error,'rc':0 if not error else 1},sort_keys=True),flush=True); s.close()