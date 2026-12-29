import json,struct,zlib
send=[json.loads(x) for x in open('evidence/orin-native-loop-send.jsonl') if x.strip()]
recv=[json.loads(x) for x in open('evidence/orin-native-loop-recv.jsonl') if x.strip()]
by={r['seq']:r for r in recv if 'seq' in r}; rows=[]; bad=[]
for s in send:
 r=by.get(s['seq']);
 if not r: continue
 expected=struct.pack('<Hh',s['seq'],s['deci_c']*10); crc=f'{zlib.crc32(expected)&0xffffffff:08x}'; ok=r.get('output_hex')==expected.hex() and r.get('output_crc32')==crc
 if not ok: bad.append(s['seq'])
 rows.append((r['recv_mono_ns']-s['send_mono_ns'])/1000)
rows.sort(); pct=lambda p: rows[int((len(rows)-1)*p)] if rows else None
out={'frames_sent':len(send),'frames_received':len(recv),'matched':len(rows),'loss_count':len(send)-len(rows),'crc_bad_count':len(bad),'missing_sequences':sorted(set(range(len(send)))-set(by)),'p50_us':pct(.5),'p99_us':pct(.99),'min_us':min(rows) if rows else None,'max_us':max(rows) if rows else None,'direction':'Orin native Engine local 127.0.0.1 TCP->UDP','analysis_clock':'same Orin monotonic clock'}
json.dump(out,open('evidence/orin-native-loop-analysis.json','w'),indent=2); print(json.dumps(out,indent=2))