import json, socket, sys, time, struct
host=sys.argv[1]; port=int(sys.argv[2]); count=int(sys.argv[3]); size=int(sys.argv[4])
payload=b'U'*(size-8); s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM); s.setsockopt(socket.SOL_SOCKET,socket.SO_SNDBUF,4*1024*1024)
start=time.monotonic();
for seq in range(count): s.sendto(struct.pack('!Q',seq)+payload,(host,port))
elapsed=time.monotonic()-start; s.close(); print(json.dumps({'direction':'sender_to_receiver','peer':f'{host}:{port}','datagrams_sent':count,'payload_bytes':size,'elapsed_s':elapsed,'mbps':count*size*8/elapsed/1e6,'pps':count/elapsed,'rc':0},sort_keys=True))