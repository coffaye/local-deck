# 桌仪 · LocalDeck 设计说明

版本：2.1.0（纯 Rust 原生重写）

## 北极星

一块放在桌面角落的深夜电量表：固定 **360 × 360** 的方形迷你仪表，信息压缩到一眼扫完，占用极低（单文件约 916 KB，静息私有内存约 15 MB），不依赖任何外部运行时或浏览器内核。

## 产品事实

- **用户**：Windows 11 个人开发者 / AI 工具重度用户。
- **任务**：一屏查看本机硬件负载（CPU / 内存 / 温度 / 核显 / 独显 / 网络）与五路 AI 额度（Codex / Antigravity / Claude / DeepSeek / MiniMax）。
- **运行限制**：直接双击 `LocalDeck.exe`；不需要管理员；不依赖 .NET 或 WebView2；所有额度读取严格只读。
- **尺寸**：固定 1:1 **360 × 360**，不支持缩放。

## 技术架构（2.0.0）

- **窗口与渲染**：Win32 `WS_EX_LAYERED` + `UpdateLayeredWindow` + Direct2D / DirectWrite / WIC 离屏合成，背景透明度滑条仅缩放底板 alpha，文字与控件始终保持 100% 不透明。
- **字体与资源**：`DSEG7Classic-BoldItalic.ttf` 通过 `IDWriteInMemoryFontFileLoader` 内存加载；77 霓虹 Logo 与 `.ico` 均静态嵌入单文件 exe。
- **硬件采集**：纯原生 Windows API（`GetSystemTimes`、`GlobalMemoryStatusEx`、PDH ACPI 热区、DXGI LUID + PDH `\GPU Engine(*engtype_3D)` 核显、动态加载 `nvml.dll` 独显、`GetIfTable2` 网卡），硬件初始化放在后台线程，不阻塞首帧。
- **网络与安全**：原生 WinHTTP；API Key 通过 Windows DPAPI（`LocalDeck.credential.v1`）加密存储，优先读取 exe 同目录已存在的 `LocalDeck-data\settings.json`，其次回退到 `%APPDATA%\LocalDeck\settings.json`。

## 视觉与布局

- **三套主题**：
  - 赛博朋克（默认）：深紫 `#12003B` → 近黑 `#0A0A0F`、品红 `#FF007F`、电青 `#00F0FF`、荧光黄 `#FFEF00`、DSEG7 数字。
  - 极简浅色：白灰渐变底、蓝青强调、Bahnschrift 数字。
  - 琥珀终端：暖黑 CRT 底、琥珀金与橙红强调、Cascadia Mono 数字。
- **双样式**：
  - 性能优先：CPU / 内存大数字 → 双线历史曲线 → 四列传感器 → 上 2 下 3 额度区。
  - 额度优先：上 2 下 3 额度区置顶放大 → 紧凑 CPU / 内存 → 历史曲线 → 底部四列传感器。
- **同框设置页**：顶部 `检测台 / 设置` 同框切换；三张卡片（数据源 / 刷新 / 窗口）、各数据源独立显示开关（1–5 项可选，关闭同步跳过后台采集）、主题细滚动条、下拉浮层、胶囊开关、后台异步测试按钮，底部固定「保存并应用」。
- **交互细节**：
  - 标题栏失焦隐藏时窗框上沿下移 30px、高度缩至 330px，正文位置不变。
  - 拖动窗口支持贴齐工作区、其他窗口边缘及 UI Automation 分隔线。
  - 点击 X 隐藏到系统托盘，左键打开、右键原生菜单「打开 / 退出」。

## 验证

- `--selftest`：14 项无窗口自检（DPAPI、五路额度解析、速率/重置格式化、真实硬件采样、31 种额度排版组合断言）。
- `--demo --capture <dir>`：离屏 Direct2D 输出 1× / 1.5× / 2× 全主题与设置页截图，视觉证据存于 `screenshots/demo/`。
