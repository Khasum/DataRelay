# DataRelay M0/M1

这是当前范围内可运行的 Rust Cargo workspace。M1 只实现一个独立路由实例，使用 Tokio TCP 定长收帧、Bytes 组帧缓冲、Serde JSON 配置和 UDP 输出。Engine 启动时先完整解析并校验配置，校验失败不会绑定监听端口。

## 目录

- engine 提供配置模型、路径化校验、整数编解码、转换和 Engine CLI。
- tools 提供独立 relay-send TCP 发送端和 relay-recv UDP 接收端。
- config/thermal-demo.json 是合成 thermal-demo 配置。
- docs/route-inventory.csv 是三路实际资料登记表，当前缺项明确为待测。
- docs/environment-baseline.md 是平台、工具链和未验证范围。
- evidence/m1-test-results.md 保存 T01–T05 的实测记录。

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

## 配置规则

M1 支持 tcp_listen + framing.fixed_bytes 输入和 udp_send 输出。协议字段支持 u8、i8、u16le/be、i16le/be、u32le/be、i32le/be。字段偏移、宽度、重叠、引用、端口、固定长度、ID、队列参数和未知关键字段在监听前检查。映射按 raw * multiply + add 在 i128 中计算，再检查目标整数范围。on_overflow 当前只接受 reject_frame，溢出帧计数增加且不发送，后续帧继续处理。

超出 M1 的模式（UDP 输入、TCP 输出、长度字段组帧、分隔符、浮点、位域、共享输入、三路运行时、管理 API、Studio、远程发布）会在配置校验阶段显式拒绝或因数量限制报错。

## 热样例

- 07 01 09 → 07 00 5A 0A
- 07 FF DD → 07 00 A2 FE
- 07 0F A0 的 4000 × 10 = 40000 超出 i16，拒发并记录 FRAME_REJECTED。
- 输入拆成 07、01 09 时不提前发送，补齐后只发一条 UDP 报文。
- 一次 TCP 写入连续两帧时按固定长度逐帧输出，连接断开时残留字节丢弃且新连接从空缓冲开始。

## 质量边界

已在 Windows x86-64 执行格式、静态检查、单元测试、构建和真实 TCP→UDP 回环。Ubuntu、ARM64、Orin、真实三路和现场网络没有执行。没有推送、PR、上传或读取其他项目资料。
