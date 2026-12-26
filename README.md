# LaptopVBass

**专为笔记本扬声器设计的超轻量纯 Rust 原生桌面控制台 — 为 `LaptopVBass 算法` 与 `Equalizer APO` 提供零后台驻留的一键配置、频响校准与健康诊断。**

**Ultra-lightweight pure-Rust native Windows GUI for `LaptopVBass Algorithm` & `Equalizer APO` — zero background RAM when closed.**

> **当前状态 / Status：`0.1.0-alpha`** — 早期版本持续迭代中。

---

## 三层解耦架构 / Three-Layer Decoupled Architecture

LaptopVBass 采用彻底解耦的三层设计，职责清晰、互不捆绑：

| 层级 | 组件 | 仓库 / 来源 | 协议 | 说明 |
|---|---|---|---|---|
| **控制界面层** | `LaptopVBass.exe` | 本仓库 [`PoorSstudent/LaptopVBass`](https://github.com/PoorSstudent/LaptopVBass) | MIT | 极简纯 Rust 原生 GUI（`egui`/`eframe` + `glow`，无 Electron/WebView2/`wgpu`），默认关闭即完全退出（**0 MB 内存 / 0% CPU 后台**），零自启项 |
| **算法核心层** | `LaptopVBass.dll` | [`PoorSstudent/LaptopVBass-Core`](https://github.com/PoorSstudent/LaptopVBass-Core) | MIT | 零依赖纯 Rust Win64 VST 2.4 虚拟低音与扬声器保护插件，可独立更新 |
| **系统宿主层** | `Equalizer APO` | [SourceForge 官方原版](https://sourceforge.net/projects/equalizerapo/) | GPL v2 | 安装包内附带未修改的官方安装包（仅在未检测到时静默安装；已安装则直接跳过） |

---

## 功能亮点 / Features

### 首页（日常开箱即用）
- **虚拟低音总开关**：关闭时仅停止 Pre-EQ 虚拟低音合成，首页三段音色、15 段 EQ 与 Post-EQ 扬声器保护依然生效。
- **虚拟低音强度**：直观滑块 `0 – 200%`（高级设置可解锁至 `300%`）。
- **±4 dB 三段音色**：低音（Bass）、中音（Mid）、高音（Treble）傻瓜式微调，步进 `0.5 dB`，避免过调失真。
- **交互式对数扫频校准（220 → 60 Hz）**：按人耳对数音高拖动滑块试听低频滚降（支持 `Space` 启停、`←`/`→` 微调），自动推导分频点 `Cutoff`、箱体谐振 `BoxF0` 与保护阈值 `Protect`；**不会覆盖**你已调好的三段音色和 15 段 EQ。
- **状态健康指示灯（🟢 / 🟠 / 🔴）**：
  - 🟢 一切正常，正在为内置扬声器增强；
  - 🟠 引擎可用，但存在冲突软件、当前默认设备为耳机/外接（自动旁路）或尚未校准；
  - 🔴 未检测到 APO/DLL、权限缺失、服务停止或 Windows 更新导致挂载丢失，提供一键诊断与修复。

### 设置 → 高级（精细调校与维护）
- **15 段拖绘 Graphic EQ**：支持鼠标直接拖拽绘线、`±15 dB` 范围、前级增益 `Preamp`、曲线平滑、5 套内置预设以及 JSON 导入/导出分享；支持无损迁移原有 Equalizer APO 31 段 `GraphicEQ`。
- **完整 8 参数 VST2 控制**：运行拓扑（推荐 `Pre → EQ → Post` 夹心模式 / 一体 / 仅前级 / 仅后级）、`Cutoff`、`Bass`、`Warmth`、`IsoAdpt`、`BoxF0`、`Protect`、`Ceiling`（可选后级独立 `BoxF0` / `Protect`）。
- **内置扬声器自动锁定**：默认仅作用于笔记本内置扬声器，插上耳机、蓝牙或外接声卡自动旁路。
- **音效冲突扫描**：只读检测常见系统级音效服务（Dolby / DTS / Nahimic / Waves / Realtek 等），给出绕过建议，不擅自卸载软件。
- **双仓库独立更新器**：分别检查界面（`LaptopVBass`）与算法（`LaptopVBass-Core`）更新，下载强制校验 SHA-256，支持切换 `Alpha / 稳定` 通道与代理配置。
- **零侵入配置管理**：仅通过 `Include: LaptopVBass_managed.txt` 挂载，自动保留 `config.txt.laptopvbass.bak` 备份；日常调参无需管理员权限（UAC）。

---

## English Summary

**LaptopVBass** is an ultra-lean native Windows GUI built in pure Rust (`egui`/`eframe` + `glow`, zero Electron/WebView2/`wgpu`) for tuning **LaptopVBass Algorithm** (`PoorSstudent/LaptopVBass-Core`) on top of **Equalizer APO**.

- **Decoupled 3-layer design**: MIT GUI + MIT zero-dep VST2 DLL + unmodified official Equalizer APO (GPL v2, bundled only if not already installed).
- **Zero-bloat behavior**: No autostart registry keys; exits completely on close by default (`0 MB` RAM / `0%` CPU), with optional tray minimize.
- **Home view**: VBass master switch (keeps Tone / 15-band GEQ / Post-EQ protection active when off), strength (`0–200%`), `±4 dB` Bass/Mid/Treble, interactive logarithmic `220→60 Hz` sine sweep calibration, and `🟢 / 🟠 / 🔴` health dot.
- **Settings → Advanced**: Drag-to-paint 15-band Graphic EQ (`±15 dB`, 5 presets, JSON share, 31-band migration), full 8-param VBass controls, built-in speaker auto-lock (auto-bypass headphones/external DACs), read-only audio conflict scanner, and SHA-256-verified dual-repo updater.
- **Non-destructive config**: Injects a single `Include: LaptopVBass_managed.txt` block while preserving `config.txt.laptopvbass.bak`; installer pre-grants least-privilege ACLs so daily adjustments need zero UAC prompts.

---

## 从源码编译与测试 / Build & Test

需要 Windows 64 位 Rust 工具链（`x86_64-pc-windows-msvc` 或 `x86_64-pc-windows-gnu`）：

```powershell
# 编译 Release 主程序
cargo build --release

# 运行单元测试与沙盒集成测试（不会修改真实的 Equalizer APO 配置）
cargo test
```

若使用 **Inno Setup 6** 构建离线安装包，请先将以下文件放入 `installer/deps/`（或直接运行 `.github/workflows/ci-release.yml` 自动拉取并校验 SHA-256）：
- `installer/deps/LaptopVBass.dll`（来自 [`LaptopVBass-Core` Releases](https://github.com/PoorSstudent/LaptopVBass-Core/releases)）
- `installer/deps/EqualizerAPO64.exe`（来自 [SourceForge 官方 1.4.2](https://sourceforge.net/projects/equalizerapo/files/1.4.2/)）

```powershell
& "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" installer\setup.iss
```

> **提示（MinGW GNU + 非 ASCII 路径）**：在中文路径下使用 GNU 工具链时，可先设置 `$env:CARGO_TARGET_DIR = "$env:TEMP\lvb_app_target"`。

---

## 协议与致谢 / License & Notices

- **LaptopVBass**（本仓库）与 **LaptopVBass 算法**（`PoorSstudent/LaptopVBass-Core`）均基于 **[MIT License](LICENSE)** 开源。
- 安装包内附带的 **Equalizer APO** 为未修改的官方原版，遵循 **GNU GPL v2** 协议；完整源代码可从 [https://sourceforge.net/projects/equalizerapo/](https://sourceforge.net/projects/equalizerapo/) 获取。卸载 LaptopVBass 不会卸载 Equalizer APO。
- 完整的第三方依赖与许可声明见 [installer/THIRD_PARTY_NOTICES.txt](installer/THIRD_PARTY_NOTICES.txt)。
