# Glint 图标方案 v1：折光 G

原创矢量设计。以略横向舒展的 G 呼应浮动胶囊，以单枚四角闪光呼应 Glint / 浮光。烟熏蓝黑底座、冰蓝到钴蓝的折光、淡紫底缘、清晰的厚度和内外高光，适合现有玻璃主题。

## 查看

- `preview.png`：深浅背景、桌面图标和真实小尺寸的展示。
- `small-size-check.png`：16 / 24 / 32 / 48 / 64 px 原尺寸及像素放大检查。

## 应用图标

- `glint.svg`：1024×1024 可编辑矢量原稿，四角透明。
- `glint-1024.png`：大尺寸透明 PNG。
- `glint-16.png` 至 `glint-512.png`：独立渲染的尺寸资源。
- `glint.ico`：16 / 20 / 24 / 32 / 40 / 48 / 64 / 128 / 256 px 的 32 位透明 Windows 图标。

## 托盘

不把复杂玻璃图标直接缩小到通知区域：另用加粗、无底座、无渐变的 G + 闪光标记。

- `glint-tray.svg`：使用 `currentColor` 的单色原稿。
- `glint-tray-light.svg` / `.ico` / `-16.png` 等：浅色标记，用于深色背景。
- `glint-tray-dark.svg` / `.ico` / `-16.png` 等：深色标记，用于浅色背景。

## 状态

仅新增独立设计资源，尚未接入 EXE 或托盘；未改应用代码、已有图标和用户配置，未打包或启动程序。

## 重新导出

本地 Node.js + `sharp` 运行 `render-assets.cjs`；Python + Pillow + NumPy 运行 `make-preview.py`。不调用图片生成 API 或网络服务。
