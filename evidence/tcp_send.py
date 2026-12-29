import json, socket, sys, time
host=sys.argv[1]; port=int(sys.argv[2]); total=int(sys.argv[3])
block=b'R'*1048576
s=socket.socket(socket.AF_INET,socket.SOCK_STREAM); s.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
start=time.monotonic(); s.connect((host,port)); local=s.getsockname()
sent=0
while sent<total:
    n=min(len(block),total-sent); s.sendall(block[:n]); sent+=n
s.shutdown(socket.SHUT_WR); s.close(); elapsed=time.monotonic()-start
print(json.dumps({'direction':'client_to_server','peer':f'{host}:{port}','local':f'{local[0]}:{local[1]}','bytes':sent,'elapsed_s':elapsed,'mbps':sent*8/elapsed/1e6,'rc':0},sort_keys=True))