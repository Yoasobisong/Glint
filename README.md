# Glint

<p align="center">
  <strong>Windows 原生液态玻璃灵动岛 · 集系统控制、硬件监控、LocalSend 局域网快传、AI 用量与 Agent 悬浮球、实时歌词和全盘快速搜索于一体</strong>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-Edition%202024-orange?logo=rust" alt="Rust" />
  <img src="https://img.shields.io/badge/Platform-Windows%2011%20%2F%2010-0078D6?logo=windows" alt="Windows" />
  <img src="https://img.shields.io/badge/Renderer-D3D11%20HLSL%20%2B%20Direct2D%20%2B%20DirectComposition-blueviolet" alt="Renderer" />
</p>

<p align="center">
  <img src="docs/screenshots/07-collapsed-lyrics.png" alt="Glint 收起态灵动岛：专辑封面、AI 用量环与液态玻璃 Agent 悬浮球" width="420" />
</p>

<p align="center">
  <img src="docs/screenshots/01-controls.png" alt="Glint 控制中心液态玻璃面板" width="840" />
</p>

**Glint** 是一款使用纯 Rust 与原生 Win32 / Direct3D 11 / Direct2D / DirectComposition 打造的 Windows 桌面顶栏灵动岛工具。它通过自定义 HLSL 着色器实时渲染液态玻璃折射、边缘高光、物理流体形变与悬浮微粒球，零 Electron / WebView 依赖，常驻内存轻量且响应迅速。

---

## ✨ 功能总览与界面预览

### 1. 控制中心（Controls）
快速调节 Wi-Fi、蓝牙、屏幕亮度、音量、电源计划（节能 / 平衡 / 性能 / 卓越）、深色模式、保持唤醒与麦克风静音；集成外设（蓝牙耳机 / 2.4G 鼠标等）实时电量环，点击音乐卡片即可一键唤起并聚焦当前播放器（支持托盘最小化的网易云音乐、QQ 音乐及 UWP 应用）。

<p align="center">
  <img src="docs/screenshots/01-controls.png" alt="控制中心" width="820" />
</p>

---

### 2. 硬件监控（Hardware Monitor）
实时监控 CPU 负载 / 频率 / 分核拓扑条、独立显卡（NVML / Windows 引擎）利用率与显存、内存占用与缓存、上下行网速曲线与当日流量、磁盘容量与温度、整机功耗与电池状态，以及实时高占用进程排行。

<p align="center">
  <img src="docs/screenshots/02-monitor.png" alt="硬件监控" width="820" />
</p>

---

### 3. 中转站 & LocalSend 局域网快传（Hub & LocalSend）
内置剪贴板历史（支持文本 / 代码 / 链接 / 颜色 / 图片分类、收藏置顶与搜索）与文件暂存架；完整兼容 **LocalSend** 局域网协议，与手机 / Mac / PC 双向互传文件。传输进行时，岛体底边由 GPU HLSL 着色器实时渲染 **液态玻璃流光管道（Liquid Conduit）**，伴随物理边缘微凸起伏与完成时的翡翠斜光扫过效果。

<p align="center">
  <img src="docs/screenshots/03-hub-localsend.png" alt="中转站与 LocalSend 液态玻璃传输光带" width="820" />
</p>

---

### 4. AI 用量看板（AI Usage）
多供应商 AI 额度与 Token 消耗聚合看板，支持 **Claude、Codex、Antigravity、Cursor、DeepSeek、OpenRouter、New API** 等 20+ 自动化与手动配额源，实时显示 5 小时窗口 / 7 日额度进度条、重置倒计时与收起态迷你进度环。

<p align="center">
  <img src="docs/screenshots/04-usage.png" alt="AI 用量看板" width="760" />
</p>

---

### 5. AI Agent 控制台 & 3D 液态玻璃悬浮球（Agents & Orbs）
自动追踪运行中的 **Claude Code / Codex / Antigravity / DSH** 会话阶段（思考、执行工具、等待确认、完成、出错），在灵动岛旁通过 GPU 渲染 3D 液态玻璃悬浮球（支持多球 Porter-Duff 独立合成，无重叠光晕伪影），展开后可一目了然查看进行中任务与最近记录。

<p align="center">
  <img src="docs/screenshots/05-agents.png" alt="AI Agent 控制台与液态玻璃悬浮球" width="820" />
</p>

---

### 6. 独立音乐页 & 网易云 CDP 同步歌词（Music & Synced Lyrics）
基于 Windows SMTC 捕获封面与曲目信息，并可选开启 **网易云音乐本地 CDP 桥接（零 DLL 注入）**，实现毫秒级时间轴同步、倍速适配、进度条拖拽跳转、播放模式切换与多行同步歌词高亮；收起态下支持宽度随歌词长度平滑缓动自适应。

<p align="center">
  <img src="docs/screenshots/06-music.png" alt="独立音乐页与同步歌词" width="680" />
</p>

---

### 7. 内置全盘快速搜索（Quick Search · `Alt + Space`）
自带类 Everything 的原生全盘文件与程序快速启动器，无需额外安装第三方索引服务：
- 多线程全盘扫描 + 本地二进制缓存持久化 + `ReadDirectoryChangesW` 实时增量文件监听
- 支持中文输入法（原生 Win32 `EDIT`）、真实 Windows Shell 文件图标、Win11 Acrylic 亚克力材质与内置即时计算器
- `Enter` 直接打开 / 复制计算结果，`Ctrl + Enter` 在资源管理器中定位文件，`Esc` 或失焦自动收起
- 可在 **设置 › 常规 › 全盘快速搜索** 自定义快捷键、显示条数、隐藏文件与一键重建索引

---

## ⌨️ 常用交互与快捷键

| 操作 / 快捷键 | 说明 |
| :--- | :--- |
| 鼠标悬停 / 点击顶栏岛体 | 展开或收起灵动岛 |
| 顶栏滚轮滑动 | 左右切换功能页（自动停留在首尾页不循环越界） |
| `Alt + Space` | 呼出 / 隐藏内置全盘快速搜索（可在设置中修改） |
| 右键托盘图标 / 齿轮按钮 | 打开完整设置中心 |

---

## 🏗️ 项目架构

```text
Glint/
├── crates/
│   ├── glint-core/       # 状态机、缓动物理、配置模型、监控/用量/Agent/音乐数据结构
│   ├── glint-render/     # Direct3D 11 + HLSL 液态玻璃着色器 + Direct2D / DirectWrite 封装
│   ├── glint-ui/         # 灵动岛展开/收起排版与各功能页面绘制（含高 DPI 截图生成示例）
│   ├── glint-platform/   # Win32 窗口、DirectComposition、SMTC/CDP、LocalSend、硬件采集、全盘搜索、设置中心
│   └── glint-app/        # 应用入口与主事件循环
├── shaders/
│   └── liquid_glass.hlsl # 液态玻璃折射、边缘高光、Agent 悬浮球与 LocalSend 传输流体光带着色器
└── docs/
    └── screenshots/      # 各模块真实 GPU 离屏渲染截图
```

---

## 🚀 构建与运行

### 环境要求
- Windows 10 / 11 (x64)
- [Rust Toolchain](https://rustup.rs/)（Edition 2024 / stable MSVC）

### 编译发布版本

```powershell
cargo build --release -p glint-app
```

生成的可执行文件位于 `target\release\glint.exe`，直接双击或在终端运行即可。

### 运行测试

```powershell
cargo test --workspace
```

### 重新生成全部 README 截图

```powershell
cargo run --example readme_showcase -p glint-ui -- target/readme_shots
```

---

## 📄 License

本项目仅供学习与个人桌面效率提升使用。
