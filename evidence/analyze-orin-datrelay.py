import json,struct,zlib,statistics,sys
send=[json.loads(x) for x in open('evidence/orin-sender.jsonl',encoding='utf-8') if x.strip()]
recv=[json.loads(x) for x in open('evidence/orin-receiver.jsonl',encoding='utf-8') if x.strip()]
byseq={r['seq']:r for r in recv if 'seq' in r}; rows=[]; crc_bad=[]
for s in send:
 r=byseq.get(s['seq']);
 if not r: continue
 expected=struct.pack('<Hh',s['seq'],s['deci_c']*10); expected_crc=f'{zlib.crc32(expected)&0xffffffff:08x}'; ok=(r.get('output_hex')==expected.hex() and r.get('output_crc32')==expected_crc)
 if not ok: crc_bad.append({'seq':s['seq'],'expected_hex':expected.hex(),'actual_hex':r.get('output_hex'),'expected_crc32':expected_crc,'actual_crc32':r.get('output_crc32')})
 rows.append({'seq':s['seq'],'send_mono_ns':s['send_mono_ns'],'recv_mono_ns':r['recv_mono_ns'],'latency_us':(r['recv_mono_ns']-s['send_mono_ns'])/1000,'crc_ok':ok})
lat=sorted(x['latency_us'] for x in rows)
def pct(p):
 if not lat:return None
 k=(len(lat)-1)*p; lo=int(k); hi=min(lo+1,len(lat)-1); return lat[lo]+(lat[hi]-lat[lo])*(k-lo)
expected_seq=set(range(len(send))); got_seq=set(byseq); missing=sorted(expected_seq-got_seq); unexpected=sorted(got_seq-expected_seq)
out={'direction':'Orin sender -> Windows Engine 192.168.16.34:15001 -> Orin receiver 192.168.16.32:16001','engine_commit':'48827a6','config':'evidence/orin-physical-config.json','frames_sent':len(send),'frames_received':len(recv),'matched':len(rows),'missing_sequences':missing,'unexpected_sequences':unexpected,'loss_count':len(send)-len(rows),'loss_pct':(len(send)-len(rows))*100/len(send),'crc_bad_count':len(crc_bad),'crc_bad':crc_bad,'latency_us_p50':pct(.5),'latency_us_p99':pct(.99),'latency_us_min':min(lat) if lat else None,'latency_us_max':max(lat) if lat else None,'rows':rows,'sender_summary':json.loads(open('evidence/orin-sender.stdout.log').read()),'receiver_summary':json.loads(open('evidence/orin-receiver.stdout.log').read()),'engine_stdout':'evidence/orin-engine.stdout.log','engine_stderr':'evidence/orin-engine.stderr.log','engine_forced_termination':True}
json.dump(out,open('evidence/orin-physical-datrelay-analysis.json','w',encoding='utf-8'),indent=2)
print(json.dumps({k:out[k] for k in ['frames_sent','frames_received','matched','loss_count','crc_bad_count','latency_us_p50','latency_us_p99','latency_us_min','latency_us_max']},indent=2))