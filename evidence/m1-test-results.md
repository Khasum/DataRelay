# M0/M1 实际验收记录

执行日期：2026-12-28。构建环境是 Windows 11 x86-64，Rust 1.96.0 MSVC。动态回环脚本会为每个 T02–T04 选择空闲 TCP 和 UDP 端口，先启动独立 relay-recv，再启动 Engine，再用独立 relay-send 发送，完整原始输出保存在 m1_acceptance.json。

## T01 · 三路用途与容量

结果：前置不满足，按 M0 规则保留缺口。docs/route-inventory.csv 已建立三路独立登记行，绑定方、目标、帧长、5/10/30/60 Hz 配对、突发、可丢策略、P99 起止点、网卡和真实样本均为待测。当前仅有 thermal-demo 合成帧，未将假设极值拼成性能承诺。

## T02 · 黄金字节

命令：

    cargo build --workspace
    python scripts/m1_acceptance.py

实际输入由独立 relay-send 写入同一 TCP 连接两段 07 01 09 和 07 FF DD。独立 relay-recv 收到恰好两条 UDP 报文，依次为：

    RECV n=1 bytes=4 hex=07 00 5A 0A
    RECV n=2 bytes=4 hex=07 00 A2 FE

结果：通过。Engine 日志显示两次 FRAME_ACCEPTED，输出与字节向量逐字节一致。

## T03 · TCP 边界

实际输入写入序列是 07、01 09、07 01、09、07 01 09、07 FF DD，覆盖 1+2、2+1 和连续两帧。输出是四条 UDP 报文，按序为：

    07 00 5A 0A
    07 00 5A 0A
    07 00 5A 0A
    07 00 A2 FE

结果：通过。残帧没有提前发出，四帧不重不漏，Engine 日志的 n=1..4 与接收端顺序一致。

## T04 · 异常与恢复

第一连接写入 07 0F A0 07 01。前 3 字节构成溢出帧，后 2 字节是断线残留。Engine 记录：

    FRAME_REJECTED n=1 rejected=1 input=07 0F A0 reason=overflow output field 'centi_c' value 40000 outside -32768..32767

第一连接关闭后，第二连接完整写入 07 FF DD。独立接收端只收到：

    RECV n=1 bytes=4 hex=07 00 A2 FE

结果：通过。溢出计数恰好加一且没有 UDP 输出，新连接未继承旧残帧，后续正常帧恢复。

## T05 · 配置拒绝

每个文件都单独执行 datarelay-engine --config，退出码均为 2，校验发生在监听之前。实际诊断如下：

| 文件 | 结果 |
|---|---|
| duplicate-id.json | protocols[2].id: duplicate temp-a@1 |
| bad-reference.json | inputs[0].protocol: unknown reference missing@9 |
| field-overrun.json | protocols[0].fields[1].offset: range 2..4 exceeds protocol bytes 3 |
| length-mismatch.json | inputs[0].framing.fixed_bytes: 4 must equal protocol temp-a@1 bytes 3 |
| port-zero.json | inputs[0].bind: port 0 is not allowed |
| unsupported-mode.json | inputs[0].mode: unsupported udp_listen，M1 只支持 tcp_listen |
| unknown-key.json | config JSON: unknown field unexpected |

Get-NetTCPConnection -LocalPort 15001 在无效配置执行后没有返回监听记录。完整原始输出和动态端口见 m1_acceptance.json。

## 总结

D01–D05 已在合成样例上完成。M1 通过 T02、T03、T04、T05，T01 的资料采集表已建立但真实现场数据仍缺失。未运行 Ubuntu 重测、ARM64 构建、Orin 真机、千兆/万兆外部链路、三路并发、现场 P99 或真实协议样本。
