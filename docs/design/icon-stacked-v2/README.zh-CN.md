# Glint 图标：叠光 G

在用户选定的“叠光”方案中加入名字元素：以 Glint 的首字母 **G** 构成前层玻璃的内侧高光，不另放一块大字母，也不在小图标内堆叠整段文字。保留青色前层、紫色后层、倾角、位置与透明交叠。

## 文件

- `glint.svg`：带 G 高光的 1024×1024 原创矢量原稿。
- `glint-small.svg`：16–32 px 专用简化图标。
- `glint-1024.png` 和各尺寸 PNG：透明底资源。
- `glint.ico`：独立导出的 16 / 20 / 24 / 32 / 40 / 48 / 64 / 128 / 256 px Windows 图标。
- `glint-tray.svg`：G 融入前层圆角框，后层仍为圆角框。
- `glint-tray-light` / `glint-tray-dark` 前缀：深浅通知区域用的 SVG、ICO 和 PNG。
- `small-size-check.png`：深浅背景的小尺寸检查。
- `Glint-layered-G-icon.zip`：此版完整图标包，不含其他候选方案。

## 状态

仅新增独立设计资源，未替换程序图标、应用代码或用户配置；保留上一版无字母的叠光方案。

本地原创矢量绘制和渲染，未调用图片生成 API。可用 Node.js + `sharp` 运行 `render-assets.cjs` 重新导出。
