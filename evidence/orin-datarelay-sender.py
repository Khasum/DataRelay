import json, socket, sys, time, struct, zlib
host=sys.argv[1]; port=int(sys.argv[2]); count=int(sys.argv[3]); interval_us=int(sys.argv[4]); log=sys.argv[5]
s=socket.socket(socket.AF_INET,socket.SOCK_STREAM); s.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1); start=time.monotonic_ns(); s.connect((host,port)); local=s.getsockname(); rows=[]
for seq in range(count):
    deci=(seq % 1200)-600
    frame=bytes([seq & 0xff])+struct.pack('>h',deci)
    send_ns=time.monotonic_ns(); s.sendall(frame); rows.append({'seq':seq,'send_mono_ns':send_ns,'input_hex':frame.hex(),'input_crc32':f'{zlib.crc32(frame)&0xffffffff:08x}','deci_c':deci})
    if interval_us: time.sleep(interval_us/1e6)
s.shutdown(socket.SHUT_WR); s.close(); end=time.monotonic_ns()
with open(log,'w',encoding='utf-8') as f:
 for row in rows: f.write(json.dumps(row,sort_keys=True)+'\n')
print(json.dumps({'direction':'orin_to_windows_engine','peer':f'{host}:{port}','local':f'{local[0]}:{local[1]}','frames_sent':count,'frame_bytes':3,'start_mono_ns':start,'end_mono_ns':end,'elapsed_ms':(end-start)/1e6,'fps':count/((end-start)/1e9),'log':log,'rc':0},sort_keys=True))