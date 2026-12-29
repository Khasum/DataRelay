# DataRelay 环境验收记录

记录日期为 2026-12-29，提交分支为 `phase/environment-validation`。本次只新增验收证据，没有修改 Engine 或 Studio 生产源码。

## 结论

- WSL2 Ubuntu 24.04.3 的默认用户为 `khan`，UID 1000，属于 sudo 组。apt 安装 `rustc` 与 `cargo` 成功，版本均为 1.75.0。工作区 Cargo.lock 为 v4，apt Cargo 1.75.0 对其检查、测试和构建均返回 101。
- 用户级 rustup 安装器返回 0 并注册 stable，但 rustc/cargo 组件不可用，当前 shim 的版本查询返回 1。未继续并行修复，避免与其他安装进程竞争。
- Windows M5 工作树为 `cod`，分支 `phase/m5-studio`，提交 `015c39d`。`studio/src-tauri` 首次检查下载 175 个 crates.io crate 行，之后因 `cargo-platform 0.3.5` 要求 rustc 1.97 而当前为 1.96.0 返回 101。只清理该工作树的 `target` 后重试仍返回 101。
- Orin 已通过 SSH 检查。它是 Jetson AGX Orin Developer Kit，Ubuntu 20.04.6、L4T 35.4.1、arm64/aarch64。没有默认路由，DNS 无法解析 Ubuntu、NVIDIA 或 GitHub 主机。apt 更新在 20 秒超时后返回 124，Git 远端查询返回 128，因此 Rust 安装、clone/fetch、ARM64 构建和 DataRelay 进程验收均被阻塞。
- Orin 上运行了一个独立 Python TCP 回环，监听 `127.0.0.1:50915`，发送和接收 `DataRelay-loopback`，返回 0。这是标准 socket 检查，不代表 DataRelay，也不代表物理网卡验证。物理 `eth0` 地址记录为 `192.168.16.32/24`，未进行现场网卡流量验收。

## WSL2 证据

安装前 `rustc` 和 `cargo` 都以 127 退出并报告 command not found。以 WSL root 运行 `apt-get update` 返回 0，`apt-get install -y rustc cargo` 返回 0。安装后为 `rustc 1.75.0 (82e1608df 2023-12-21)` 和 `cargo 1.75.0`。

随后在 `/mnt/c/Users/HK/orca/workspaces/DataRelay/bullhead` 使用 `/usr/bin` 的 apt 工具链运行 `cargo check --workspace`、`cargo test --workspace` 和 `cargo build --workspace`，返回码依次为 101、101、101，错误均为 `lock file version 4 requires -Znext-lockfile-bump`。

用户级 rustup 安装命令为 `curl https://sh.rustup.rs -sSf | sh -s -- -y`。安装器返回 0，`rustup show` 返回 0，但 `rustc --version` 和 `cargo --version` 通过 shim 均返回 1，错误是二进制不适用于当前 stable toolchain。

## Windows M5 Studio 证据

工作树路径为 `C:/Users/HK/orca/workspaces/DataRelay/cod`，清单为 `studio/src-tauri/Cargo.toml`。工具链为 `rustc 1.96.0 (ac68faa20 2026-05-25)`、`cargo 1.96.0 (30a34c682 2026-05-25)`，活动工具链是 `stable-x86_64-pc-windows-msvc`，已安装目标是 `x86_64-pc-windows-msvc`。

首次 `cargo check --verbose` 完成 crates.io 下载，共记录 175 个 `Downloaded` 行，随后返回 101。清理 `cod/studio/src-tauri` 的专属 target 返回 0，重试仍返回 101，原因是 `cargo-platform@0.3.5 requires rustc 1.97`。没有删除全局 Cargo registry/cache。

完整日志位于 [studio-cargo-check-full.log](studio-cargo-check-full.log) 和 [studio-cargo-check-clean.log](studio-cargo-check-clean.log)。

## Orin SSH 证据

SSH 目标是 `nvidia@192.168.16.32`，主机名为 `ubuntu`。`nvidia` 用户 UID 1000，属于 sudo 组，但非交互 sudo 返回 1 并提示需要密码。硬件和系统信息如下。

| 项目 | 结果 |
| --- | --- |
| Jetson 型号 | Jetson AGX Orin Developer Kit |
| Ubuntu | Ubuntu 20.04.6 LTS |
| JetPack/L4T | `nvidia-l4t-core 35.4.1-20230801124926` |
| 架构 | arm64/aarch64 |
| eth0 | `192.168.16.32/24` |
| 默认路由 | 无 |
| rustc/cargo | 均不存在，版本查询返回 127 |
| apt 更新 | 超时返回 124，DNS 解析失败 |
| GitHub 远端查询 | 返回 128，无法解析 github.com |

已通过 SSH 传入源码归档并在 `~/DataRelay-environment-validation` 解包导入，以便区分网络 clone 阻塞与源码可达性。由于 `cargo` 不存在，Engine 和 tools 构建均返回 127。`datarelay-engine --version` 和 `--check-config config/thermal-demo.json` 因二进制不存在均返回 127。M4 acceptance 和物理网卡测试没有冒充执行。

独立回环的 stdout 是 `listen_addr=127.0.0.1:50915; received=b'DataRelay-loopback'`，stderr 为空，返回码为 0。该回环只证明本机 TCP 栈可用。

## 证据文件

- [environment-validation.json](environment-validation.json) 保存结构化结果和每项返回码。
- [studio-cargo-check-full.log](studio-cargo-check-full.log) 保存 Windows 首次下载和失败输出。
- [studio-cargo-check-clean.log](studio-cargo-check-clean.log) 保存 target 清理及重试输出。