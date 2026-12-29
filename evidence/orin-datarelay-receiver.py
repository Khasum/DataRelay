import json, socket, sys, time, struct, zlib
bind=sys.argv[1]; port=int(sys.argv[2]); expected=int(sys.argv[3]); timeout=float(sys.argv[4]); log=sys.argv[5]
s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM); s.setsockopt(socket.SOL_SOCKET,socket.SO_RCVBUF,4*1024*1024); s.bind((bind,port)); s.settimeout(timeout); rows=[]; start=time.monotonic_ns(); peer=None
while len(rows)<expected:
 try: data,peer=s.recvfrom(65535)
 except socket.timeout: break
 recv_ns=time.monotonic_ns()
 if len(data)!=4: rows.append({'invalid_len':len(data),'recv_mono_ns':recv_ns,'hex':data.hex()}); continue
 sensor=data[0] | data[1]<<8; centi=struct.unpack('<h',data[2:])[0]
 rows.append({'seq':sensor,'recv_mono_ns':recv_ns,'output_hex':data.hex(),'output_crc32':f'{zlib.crc32(data)&0xffffffff:08x}','sensor':sensor,'centi_c':centi})
end=time.monotonic_ns(); s.close()
with open(log,'w',encoding='utf-8') as f:
 for row in rows: f.write(json.dumps(row,sort_keys=True)+'\n')
print(json.dumps({'direction':'windows_engine_to_orin','local':f'{bind}:{port}','peer':f'{peer[0]}:{peer[1]}' if peer else None,'frames_received':len(rows),'expected':expected,'start_mono_ns':start,'end_mono_ns':end,'elapsed_ms':(end-start)/1e6,'log':log,'rc':0},sort_keys=True))