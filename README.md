# DataRelay M0/M1/M2

这是当前范围内可运行的 Rust Cargo workspace。M2 在 M1 之上提供多个独立路由，使用 Tokio TCP 定长收帧、Bytes 组帧缓冲、Serde JSON 配置和 UDP 输出。Engine 启动时先完整解析并校验配置，校验失败不会绑定监听端口。

## 目录

- engine 提供配置模型、路径化校验、整数编解码、转换和 Engine CLI。
- tools 提供独立 relay-send TCP 发送端和 relay-recv UDP 接收端。
- config/thermal-demo.json 是合成 thermal-demo 配置。
- docs/route-inventory.csv 是三路实际资料登记表，当前缺项明确为待测。
- docs/environment-baseline.md 是平台、工具链和未验证范围。
- evidence/m1-test-results.md 保存 T01–T05 的实测记录。
- scripts/m2_acceptance.py 会动态选端口并启动独立 Engine、relay-send、relay-recv 进程，结果实际写入 evidence/m2_acceptance.json。

## 快速运行

在 Windows PowerShell 中依次执行以下命令。

cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace
$recv = Start-Process ./target/debug/relay-recv.exe -ArgumentList '--bind','127.0.0.1:16001','--count','2','--timeout-ms','5000' -NoNewWindow -PassThru
$engine = Start-Process ./target/debug/datarelay-engine.exe -ArgumentList '--config','config/thermal-demo.json' -NoNewWindow -PassThru
./target/debug/relay-send.exe --addr 127.0.0.1:15001 --chunks '07|0109|07FFDD'
Wait-Process $recv
Stop-Process $engine -Force

动态端口的完整验收命令是：

python scripts/m1_acceptance.py

脚本会自动选择回环端口并实际启动三个独立进程，覆盖 T02、T03、T04 和七种 T05 配置错误，结果写入 evidence/m1_acceptance.json。relay-send 的 | 分隔每次 TCP 写入，因而可以复现拆包。正式测试请先启动接收端，再等待 Engine 的 LISTENING 行。

## M2 运行时

M1 的 config/thermal-demo.json 和 datarelay-engine --config <path> 命令保持兼容。M2 配置可以声明多个 outputs 与 routes，三条路由可以订阅同一 input。输入支持 tcp_listen 与 udp_listen，TCP 按连接独立组帧，连接断开时残帧清理，UDP 每个 datagram 都是一个完整帧。UDP 应用层分片通过 fragmentation 配置明确拒绝。

每条 route 可设置 enabled: false 或用 CLI --pause <route-id> 暂停。队列 mode 支持 fifo 与 latest-only，状态快照以 STATUS JSON 输出，含 received、accepted、rejected、sent、dropped、queue_full、frame_replaced、parse_errors、send_failures、queue_depth、last_error、frame_sent 和 packet_sent。M2 不做应用层分片，所以两种发送计数当前相等，字段保持分开避免把分片模型伪装成帧计数。日志同时显示 bind、target 和 engine-host-loopback，因此 127.0.0.1 始终按 Engine 所在主机解释。

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace
python scripts/m2_acceptance.py
python scripts/m2_performance.py
```

## 配置规则

M1 支持 tcp_listen + framing.fixed_bytes 输入和 udp_send 输出。M2 的 queue.when_full 只支持 drop_newest，backpressure 会在校验阶段明确拒绝。latest-only 始终最多保留一帧，max_bytes 在替换前后都严格限制。UDP fixed_bytes 上限为 65507 字节，与 64 KiB 接收缓冲和 UDP 最大 datagram payload 一致。协议字段支持 u8、i8、u16le/be、i16le/be、u32le/be、i32le/be。字段偏移、宽度、重叠、引用、端口、固定长度、ID、队列参数和未知关键字段在监听前检查。映射按 raw * multiply + add 在 i128 中计算，再检查目标整数范围。on_overflow 当前只接受 reject_frame，溢出帧计数增加且不发送，后续帧继续处理。

M2 仍不实现 TCP 输出、长度字段组帧、分隔符、浮点、位域、管理 API、Studio、远程发布以及 MapObj 的语义帧头、CRC、时间校验、目标过滤、数量上限、补零和应用层分片。TCP 输入可通过 connection_policy=single-active 限制为单活连接。未覆盖项写入 evidence/m2_acceptance.json。

## 热样例

- 07 01 09 → 07 00 5A 0A
- 07 FF DD → 07 00 A2 FE
- 07 0F A0 的 4000 × 10 = 40000 超出 i16，拒发并记录 FRAME_REJECTED。
- 输入拆成 07、01 09 时不提前发送，补齐后只发一条 UDP 报文。
- 一次 TCP 写入连续两帧时按固定长度逐帧输出，连接断开时残留字节丢弃且新连接从空缓冲开始。

## 质量边界

已在 Windows x86-64 执行格式、静态检查、单元测试、构建和 M2 真实 TCP/UDP 回环。Ubuntu、ARM64、Orin、现场网络没有执行。仓库局部 Git 身份 DataRelay Bot <datarelay-bot@localhost> 是本地开发占位身份。没有设置远程、推送、PR、上传或读取其他项目资料。

## M4 MapObj runtime deployment

The M4 engine integrates the M3 MapObj TCP decoder with the runtime. Use `config/m4-three-link-sanitized.json` for a sanitized PC/Orin three-route example and `python scripts/m4_acceptance.py` for real engine, sender, and receiver processes. `--check-config`, `--version`, and `STATUS` output remain available. Windows startup is `scripts/start-m4.ps1`; Linux deployment is `deploy/datarelay-engine.service`. Deployment limits and rollback steps are in `docs/m4-runtime-deployment.md`.
