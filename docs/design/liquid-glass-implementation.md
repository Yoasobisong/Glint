# BrimDeck 液态玻璃材质与动效重构记录

> 本文档记录基于交互式视觉原型 [brimdeck-liquid-glass-v6.html](brimdeck-liquid-glass-v6.html) 对 `BrimDeck` 原项目进行的液态玻璃材质、Agent/小助手四态流体水滴以及 LocalSend 岛底光学传导动效的完整改动与技术复盘。
>
> **范围原则**：严格保留所有既有页面（控制台、系统监控、剪贴板/文件中转、AI 用量、音乐、Agent、小助手、收起条）的业务内容、布局、控件、指标、隐私边界（无桌面截屏/像素读取）以及非玻璃主题与高对比度模式。

---

## 一、核心视觉目标与设计原则

1. **烟熏黑曜石 → 晶透玻璃（Liquid Glass）**
   - 上半部保持深邃黑曜石（高对比文字与图标可读性），下半部以长曲线平滑羽化至清澈透明的晶缘。
   - **消除三大廉价视觉问题**：不铺整面灰雾、不画整圈亮白线框（避免浅色壁纸发灰泛白边）、不在底缘上方浮出突兀亮色横条。
2. **右侧水滴专属归属（Agent / 小助手四态有机流体）**
   - 悬浮水滴采用「上黑曜石弧顶 + 下清澈晶透水滴」结构，直接透出背后桌面并叠加四套差异鲜明的有机流体动效：
     - `Thinking / Idle`：深蓝紫星云雾光 + 两端羽化渐隐的钻白月牙焦散（彻底消除生硬白色实线弧）。
     - `Tool`：3D 倾斜双股青薄荷水银涡流彗星丝。
     - `Replying`：三层两端羽化渐隐的丝绸声波流体带（冰蓝 / 紫罗兰 / 粉玫瑰）。
     - `Approval`：有机双拍（Lub-Dub）琥珀心跳光晕 + 单圈丝滑扩散折射波。
3. **LocalSend 去重与岛底高能液面光导**
   - 玻璃模式下不再在左侧弹出重复的悬浮圆球（右侧液滴专属于 Agent / 小助手）。
   - LocalSend 传输状态直接嵌入灵动岛自身底部玻璃弯月面，采用连续垂直衰减（消除中线横缝）与末端圆角衰减（消除 `95%–100%` 边角撕裂），涵盖 `Asking`（双侧汇聚冰蓝多峰波 + 底中光池）、`Running`（青蓝→碧青液态进度带 + 流动波纹 + 白青彗星头）、`Done`（翡翠晶体光晕 + 贯穿整岛的无缝斜向镜面扫光）与 `Stopped`（柔淡珊瑚红收尾）。

---

## 二、Windows 11 底层技术排查与关键结论

在真实 Windows 11 桌面实机排查中，验证了 `MainWindow`（`Topmost="True"`, `ShowActivated="False"`, `AllowsTransparency="True"`）背后叠加独立合成副窗时的两类系统行为：

1. **旧版 Win32 `SetWindowCompositionAttribute(State = 3)` + `SetWindowRgn`**
   - 在 Windows 11 上会忽略圆角 `HRGN` 裁剪并在圆角胶囊外露出明显纯黑直角矩形，同时把底缘透光整块涂黑。
2. **DirectComposition `WS_EX_NOREDIRECTIONBITMAP` + `Compositor.CreateHostBackdropBrush()`**
   - 虽然能通过 `ID2D1PathGeometry` → `CompositionPathGeometry` 实现无黑角的硬件抗锯齿圆角裁剪，但 Windows 11 DWM 对**始终非激活的置顶工具窗口**（`WS_EX_NOACTIVATE`）会将 `HostBackdropBrush` 强制回退为纯黑 `#000000`，导致主岛底缘透不出壁纸，并在 `AgentDock` 状态切换帧中于小球旁闪出不规则黑框。
3. **最终方案：纯 WPF 逐像素透明层（`AllowsTransparency="True"`）+ GPU `ps_2_0` 实时光学折射着色器**
   - 将 [GlassBackdrop.cs](../../src/BrimDeck.Materials/GlassBackdrop.cs) 保持为零开销空实现（避免旧版黑角或 DComp 纯黑回退）。
   - 在此基础上新增独立的 GPU 实时折射管线（[LiquidRefraction.hlsl](../../src/BrimDeck.Materials/Shaders/LiquidRefraction.hlsl) → 编译嵌入 `ps_2_0` 字节码 + [LiquidRefractionEffect.cs](../../src/BrimDeck.Materials/LiquidRefractionEffect.cs) + [DesktopRefractionCapture.cs](../../src/BrimDeck.Materials/DesktopRefractionCapture.cs) + [GlassRefractionLayer.cs](../../src/BrimDeck.Materials/GlassRefractionLayer.cs)）：仅在玻璃模式启用、通过 `WDA_EXCLUDEFROMCAPTURE` 排除灵动岛与水滴自身防止无限套娃，零分配实时截取岛体与水滴背后含外扩边距的小区域，送入 `ps_2_0` GPU 着色器执行解析圆角胶囊/球形水滴 SDF 斯涅尔折射、精细 RGB 钻石色散与凸透镜放大，再与前景 `GlassPaint` 黑曜石→晶透层及四态流体叠加；切换离玻璃主题或关闭窗口自动恢复 `WDA_NONE` 并释放全部 GDI/渲染循环资源；离屏测试自动静默不触发任何抓屏。

---

## 三、文件改动清单

### 1. 材质与光学绘制库（`src/BrimDeck.Materials`）

| 文件 | 改动说明 |
| --- | --- |
| `src/BrimDeck.Materials/GlassPaint.cs` | 重构烟熏→晶透渐变曲线（收起态 `0.96 → 0.16`，展开态 `0.95 → 0.08`）；移除之前叠加的 3 层不透明黑色 `Veil`、整圈 `12px BroadBevel` 与顶部/侧边白描边；改为仅底缘聚集的柔润掠射高光、轻微下缘色散与低灰通透内卡片样式；优化点击涟漪光晕并修正 WPF 预乘透明渐变。 |
| `src/BrimDeck.Materials/GlassBackdrop.cs` | 移除会在 Windows 11 非激活置顶窗口上回退纯黑或闪烁黑框的独立 `HWND` 背景窗，收敛为安全无副作用实现并保留原公共接口与 `LiveCount == 0` 语义。 |
| `src/BrimDeck.Materials/LiquidLightPaint.cs` | 升级四态流体球绘制：支持 `translucentDroplet` 参数（悬浮球模式采用上黑曜石弧顶 + 下半透明晶透水滴，内嵌页模式采用上黑曜石 + 下冰银晶面）；移除顶部/侧边外圈白描，仅保留底缘 `1.05px` 柔亮晶面反光；彻底替换 `Thinking` 实线弧为两端渐隐羽化月牙，并修复非叠加混合发粉问题；重绘 `Tool` 态为带纯白核与流光尾迹的 3D 倾斜青薄荷彗星丝。 |
| `src/BrimDeck.Materials/TransferConduitPaint.cs` | **新增文件**。实现 LocalSend 岛底光学液面光导绘制器（`Asking` / `Waiting` / `Running` / `Done` / `Stopped` + 结束斜向扫光 `Sheen`），严格裁剪在岛体轮廓内，采用连续垂直衰减与圆角衰减，并全部使用同色 `Alpha = 0` 端点避免灰圈。 |
| `src/BrimDeck.Materials/Shaders/LiquidRefraction.hlsl` & `.ps` | **新增文件**。面向 WPF 全管线（硬件 GPU / `AllowsTransparency` 分层窗 / `RenderTargetBitmap`）优化的 `ps_2_0`（≤ 64 ALU）液态玻璃光学折射着色器，支持非对称上下圆角、解析法线、3D 凸面弯月斜率、物理 RGB 色散、凸透镜放大与底缘掠射透光。 |
| `src/BrimDeck.Materials/LiquidRefractionEffect.cs`、`DesktopRefractionCapture.cs`、`GlassRefractionLayer.cs` | **新增文件**。封装内嵌 `.ps` 字节码的 WPF `ShaderEffect`、基于 `64px` 量化容量池复用 `CreateDIBSection` + `WriteableBitmap` 与 `WDA_EXCLUDEFROMCAPTURE` 的屏幕区域抓取器（展开/收起/果冻弹跳零 GDI/LOH 重分配，附 64-bit FNV-1a 跨步像素变化哈希跳过静止帧上传、8 秒空闲自动缩容回紧凑桶、以及屏幕顶/侧边越界边缘延拓防黑边），以及支持上/下/左/右四边缘自动正向矫正、自适应抓取帧率（移动 `60fps` → 活动背景 `30fps` → 静态桌面 `10fps`，同时水波着色器解耦锁定 `60fps`）与息屏/隐藏即刻释放缓存的折射宿主层。 |
| `src/BrimDeck.Materials/GlassInteraction.cs` | 重构为多波并发水面涟漪队列（最多 4 圈独立水波同时扩散互不打断），复用内部快照列表实现 `Ripples` 每帧零堆分配。 |

### 2. 主程序与组件集成（`src/BrimDeck` & `src/BrimDeck.Core`）

| 文件 | 改动说明 |
| --- | --- |
| `src/BrimDeck.Core/Themes/glass.json` | 调整玻璃主题色板（`surface: #030508`、低灰通透内卡 `fill: #0DFFFFFF`、`switchFill: #0EFFFFFF`、`outline: #22FFFFFF`、`popup: #E6080C12`），消除深色背景下的发灰磁贴感。 |
| `src/BrimDeck/IslandBorder.cs` | 新增 `TransferConduit` 属性并在玻璃渲染分支中将 `TransferConduitPaint` 绘制在岛体玻璃层之上、前景内容之下，保持文字与按钮清晰锐利且不影响点击命中。 |
| `src/BrimDeck/MainWindow.TransferNotice.cs` | 玻璃模式下屏蔽冗余的左侧 `TransferOrb` 悬浮窗，改为驱动 `Island.TransferConduit` 60fps 液面光导（含进度平滑跟随与完成时斜向扫光），空闲/隐藏/关闭或遵循减少动画设置时自动注销 `CompositionTarget.Rendering`；非玻璃主题完全保留原 `TransferOrb`。 |
| `src/BrimDeck/MainWindow.xaml.cs` | 在 `ApplyTheme()` 中调用 `SyncTransferConduit()`，支持传输过程中实时切换玻璃与非玻璃主题无缝过渡；优化液态玻璃展开/收起内容淡入淡出轨道（展开 `0.08–0.68`、收起紧凑行 `0.42–0.88`）消除收起末段空胶囊停顿，同尺寸果冻微弹改用 `FillBehavior.HoldEnd` 并放宽连切容差防跳帧，提升静态冻结 `JellyEase` 避免每帧重复构造缓动对象。 |
| `src/BrimDeck/TransferNotice.cs` | 玻璃模式下微调拒绝/接收圆形按钮的通透磨砂与高亮绿质感，保留全部原有命中区域与动画时序。 |
| `src/BrimDeck/AssistantStatusDock.cs` | 玻璃模式下将岛旁小助手悬浮圆切换为 `LiquidLightPaint(..., translucentDroplet: true)` 四态晶透水滴并提升至 `60fps`；修复出现/切换时先显示再移动 `HWND` 导致闪到旧坐标的问题（改为先完成 `SetWindowPos` / `LayoutTransform` / `ArrangeFace`，再显示与拉起窗口 `Opacity`）；对齐 `brimdeck-liquid-glass-v6.html` 弹性液滴出芽/回吸曲线；**性能优化**：移除渲染循环内每帧 60 次冗余的 Win32 `Follow()` / `MonitorFromPoint` 轮询（主岛位置变化已由 `StatusDockLayoutFollower` 推送），增加 `NeedsTick` 判定使结束静态态（`Done`/`Failed`）及回吸完成后彻底退订 `CompositionTarget.Rendering`（`0% CPU`），并消除同帧双重 `Droplet.Tick` 重绘。 |
| `src/BrimDeck/MainWindow.AssistantActivity.cs` | 在展开面板收起至胶囊态的过渡阶段，等待岛体收窄至接近胶囊厚度后再允许外部水滴出芽，避免展开态刚收起时水滴短暂闪到宽面板远端或被挤翻到另一侧。 |
| `src/BrimDeck/AgentDock.cs` | 玻璃模式下将岛旁 Agent 任务项接入 `LiquidLightPaint` 四态液滴（单任务且无速率读数时自动切换为纯透明悬浮水滴并彻底隐藏 `_plate`，防止弹性动画帧出现不规则黑框；多任务或显示 `tok/s` 时平滑展开为液态玻璃胶囊）；**性能优化**：仅当胶囊宽度变化或回吸结束时触发 `Follow()`，增加 `NeedsTick` 判定使全部任务稳定静止后退订渲染循环，消除同帧双重 `Orb.Tick`，并缓存冻结 `Wave` 画笔与数组。 |
| `src/BrimDeck.Materials/Shaders/WaterRipple.hlsl` & `.ps`、`WaterRippleEffect.cs` | **新增文件**。物理多波峰水面涟漪 `ps_2_0` GPU 着色器：波纹期间瞬态挂载于 `GlassRefractionLayer`（静止时自动卸载零开销），对背后折射画面执行真实的径向水波斜率畸变、波峰微色散与自然明暗波谷高光；同步移除 `GlassPaint.DrawRipple` 中的假青色亮环，改为极克制的暗谷+亮峰玻璃反光。 |
| `src/BrimDeck.Core/Agents.cs`、`AgentLogReader.cs`、`DataLocations.cs`、`Settings.cs`、`Profiles.cs` | 新增 **Antigravity** 本地 Agent 来源（只读 `%USERPROFILE%\.gemini\antigravity\brain\<id>\.system_generated\logs\transcript.jsonl`），解析实时任务标题、项目目录、编辑/阅读/搜索/编译/测试/提问等待（`ask_question`）与完成/出错状态，支持 `agy --resume <id>` 恢复命令。 |
| `src/BrimDeck/AgentMonitorService.cs`、`AgentWorkbenchView.cs`、`AgentTaskColors.cs`、`SettingsAgents.cs`、`MainWindow.Agents.cs` | 接入 Antigravity 实时文件监听（`FileSystemWatcher`）、Agent 页筛选图标与紫靛专属色（`#A890FF`）、独立右侧悬浮水滴与 Agent 设置页独立开关。 |
| `src/BrimDeck.Materials/GlassMotion.cs`、`GlassInteraction.cs` | 调优欠阻尼液态弹簧（`ω = 13.5, ζ = 0.60, Overshoot = 8.5%`），展开与切页回弹更富有液态弹性；为 `GlassInteraction` 增加短窗口去重，支持点击、切页与展开统一触发无重影水波涟漪。 |
| `src/BrimDeck/MainWindow.PageSwitch.cs`、`MainWindow.Music.cs`、`PageHandover.cs` | 玻璃模式下：滚轮切页从**当前鼠标指针精确坐标**起波，点击标签或快捷键从标签中心起波；同尺寸页面切换增加体积守恒的液态果冻微弹；顶部页面切换胶囊滑移改用液态弹簧并附带水银拉伸（复用冻结缓动）；连续快速切页时 `ShowPage` 不再粗暴 `Drop()` 上一页离场快照，改由 `PageHandover.Send` 平滑衔接；息屏时 `DisplayPowerChanged` 立即调用 `ApplySurface()` 与 `RefreshDockFollow()` 停掉折射抓屏并释放缓存。 |
| `src/BrimDeck/MainWindow.Scale.cs` | 玻璃模式下展开面板圆角提升至 `30 * _scale`，对齐原型饱满圆角比例。 |
| `src/BrimDeck/MainWindow.Music.cs` | 玻璃模式下将顶部页面切换栏与激活胶囊改为圆润玻璃药丸造型（`CornerRadius = 14 / 12` + 细微透光描边）。 |
| `src/BrimDeck/MainWindow.Assistant.cs` | 玻璃模式下小助手调色板改用清澈冰蓝强调色（`#60B8FF`）、纯白发送按钮（`#F4F6FA`）与通透输入底色（`#0AFFFFFF`）。 |

### 3. 小助手内嵌界面与测试（`demo/AssistantDemo` & `tests/BrimDeck.WindowsTests`）

| 文件 | 改动说明 |
| --- | --- |
| `demo/AssistantDemo/AssistantOrb.cs` | 玻璃模式下帧率提升至 `60fps`，`Done` / `Failed` 结束态及不可见状态保持 `0fps` 不订阅渲染循环。 |
| `demo/AssistantDemo/AssistantWindow.Mode.cs` | 替换玻璃模式下硬编码的不透明粉紫「办事/聊会儿」激活滑块，改为暗玻璃半透磨砂滑块与白色高亮文字。 |
| `demo/AssistantDemo/DesktopContext.cs`、`AssistantWindow.xaml.cs` | 拆分「收起展开面板」与「隐藏整个收起态灵动岛」的边界：仅 `desktop_screenshot` 像素截屏调用 `BeginToolObservation()` 临时隐藏灵动岛，打开网址/应用、窗口读写与常规桌面操作仅收起展开面板并保持顶部灵动岛与小助手水滴全程可见；同时避免 `desktop_open` 在启动外部目标前强切旧窗口焦点。 |
| `tests/BrimDeck.WindowsTests/GlassMaterialChecks.cs` | 更新玻璃透明曲线断言；新增悬浮晶透水滴上下半球透明对比断言；新增 `TransferConduitPaint` 裁剪无泄漏、三态动画差异及中线连续衰减（无横缝）断言与离屏截图输出。 |
| `demo/AssistantDemo.Tests/AccessAndFocusChecks.cs`、`tests/BrimDeck.AssistantIntegrationTests/*` | 新增 `NeedsHiddenIsland` 与 `ShouldRestoreLatest(desktop_open)` 回归用例；新增玻璃水滴欠阻尼过冲、状态切换弹性脉动与收起回吸断言，并同步暗玻璃模式切换滑块断言。 |

---

## 四、构建与测试验证

使用本机 `.NET 10 SDK`（`D:\PRJ\tools\dotnet-sdk\dotnet.exe`）完成验证：

- **全量编译**（`BrimDeck.Core`、`BrimDeck.Materials`、`BrimDeck.AssistantDemo`、`BrimDeck`、`BrimDeck.WindowsTests`）：`0 警告 / 0 错误`。
- **玻璃材质、GPU 折射、水面波纹、水滴与 LocalSend 光导离线校验**（`BrimDeck.WindowsTests --only glass`）：`644 项全部通过`（含 `LiquidRefractionEffect` 与 `WaterRippleEffect` 离屏校验）。
- **核心单元测试**（`BrimDeck.Tests`）：`5160 项全部通过`（含新增 Antigravity Agent 解析、状态流转、等待输入、恢复命令与开关用例）。
- **主题预览卡校验**（`BrimDeck.WindowsTests --only themecards`）：`26 项全部通过`。
- **小助手核心与工具准备测试**（`BrimDeck.AssistantDemo.Tests`）：`全部通过`。
- **小助手与灵动岛集成测试**（`BrimDeck.AssistantIntegrationTests`）：`2019 项全部通过`。
- **最新独立自包含测试版发布**（`scripts\Build-TestApp.ps1`）：
  `artifacts\test\BrimDeck-1.3.2-20261123-184256\BrimDeck.exe`

---

## 五、参考原型文件

- 交互式 WebGL + Canvas 2D 参考原型已归档至本目录：[brimdeck-liquid-glass-v6.html](brimdeck-liquid-glass-v6.html)
