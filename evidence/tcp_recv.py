import json, socket, sys, time
bind=sys.argv[1]; port=int(sys.argv[2]); idle=float(sys.argv[3])
s=socket.socket(socket.AF_INET,socket.SOCK_STREAM); s.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1); s.bind((bind,port)); s.listen(1); s.settimeout(idle)
print(json.dumps({'listen':f'{bind}:{port}','ready':True}),flush=True)
start=time.monotonic(); total=0
try:
 c,addr=s.accept(); local=c.getsockname(); c.settimeout(idle)
 while True:
  b=c.recv(1048576)
  if not b: break
  total+=len(b)
 c.close(); elapsed=time.monotonic()-start; print(json.dumps({'direction':'client_to_server','peer':f'{addr[0]}:{addr[1]}','local':f'{local[0]}:{local[1]}','bytes':total,'elapsed_s':elapsed,'mbps':total*8/elapsed/1e6,'rc':0},sort_keys=True),flush=True)
except Exception as e:
 print(json.dumps({'error':repr(e),'bytes':total,'rc':1},sort_keys=True),flush=True)
finally: s.close()