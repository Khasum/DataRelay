# M0 环境与验收基线

## 环境快照

| 项目 | 本轮记录 |
|---|---|
| 日期 | 2026-12-28 |
| 平台 | Windows 11 Pro 64-bit，版本 10.0.26300 |
| CPU | 13th Gen Intel(R) Core(TM) i7-13700F |
| 内存 | 约 128 GiB |
| Rust | rustc 1.96.0 x86_64-pc-windows-msvc |
| Cargo | cargo 1.96.0 |
| 检查工具 | rustfmt 1.9.0，clippy 0.1.96 |
| WSL | Ubuntu 24.04.3 LTS，WSL2，x86_64 |
| 交叉编译 | WSL 中发现 aarch64-linux-gnu-gcc，本轮未安装 Rust ARM target，未做 ARM 构建 |
| Orin / 现场设备 | 未连接，未验证 |
| 链路样本 | 未收到真实三路端点、帧长、频率、P99、丢帧策略或旧程序版本 |

## 口径与缺口

docs/route-inventory.csv 是三路逐路登记表。每路的绑定方、目标、帧长、5/10/30/60 Hz 配对、突发、可丢策略、P99 起止点和完整帧要求仍标为待测。当前 M0 只用公开方案中的合成 thermal-demo 推进 M1，不能替代现场数据，也不将 30 MB × 60 Hz 等不相关极值拼成能力承诺。

本轮只在 Windows 本机执行真实 TCP/UDP 回环。Ubuntu 24.04 仅确认可用，未在 WSL 重跑；Orin、ARM64 真实构建、千兆/万兆外部链路、真实三路并发与现场 P99 均未运行。

## M0 证据

- samples/thermal-input.hex 保存两个输入帧和预期输出。
- config/thermal-demo.json 是第 6 章配置的可运行版本。
- evidence/m1-test-results.md 记录 T01–T05 的实际命令、输入、输出和结果。
- Cargo.lock 由本 workspace 生成，依赖版本可重复解析。
