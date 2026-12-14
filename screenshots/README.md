# 界面证据

- `demo/`：通过 `LocalDeck.exe --demo --capture` 离屏 Direct2D 渲染生成的界面预览。硬件、Codex、Antigravity、Claude、DeepSeek、MiniMax 数值均为演示数据。

当前 **2.0.0** 为纯 Rust 原生 **360 × 360** 方形挂件：顶部标签与窗口按钮无外框；
左上角与任务栏共用霓虹 77 Logo；双样式（性能优先 / 额度优先）与三套主题（赛博朋克 / 极简浅色 / 琥珀终端）可自由组合；
额度区上排为 Codex / Antigravity（Antigravity 卡内为 Gemini 与 CLAUDE 两组、各含 5H/7D），下排为 Claude / DeepSeek / MiniMax 三块；
设置页在同一个 360 × 360 窗框内无缝切换，含三套主题联动卡片、细滚动条、胶囊开关与固定底部「保存并应用」按钮。

截图：

- `demo/01-monitor.png` 检测台（赛博朋克 · 性能优先），540×540（1.5×）
- `demo/02-settings.png` 窗内设置页顶部，540×540（1.5×）
- `demo/03-monitor-2x.png` 检测台（赛博朋克 · 性能优先）2×，720×720
- `demo/04-monitor-1x.png` 检测台（赛博朋克 · 性能优先）1×，360×360
- `demo/05-settings-1x.png` 窗内设置页顶部 1×，360×360
- `demo/06-monitor-quota-2x.png` 检测台（赛博朋克 · 额度优先）2×，720×720
- `demo/07-monitor-quota-1x.png` 检测台（赛博朋克 · 额度优先）1×，360×360
- `demo/08-light-2x.png` 检测台（极简浅色 · 性能优先）2×，720×720
- `demo/09-amber-2x.png` 检测台（琥珀终端 · 性能优先）2×，720×720
- `demo/10-settings-top-2x.png` 窗内设置页顶部（赛博朋克）2×，720×720
- `demo/11-settings-bottom-2x.png` 窗内设置页滚到底（刷新 & 窗口卡片）2×，720×720
- `demo/12-settings-light-2x.png` 窗内设置页（极简浅色）2×，720×720
- `demo/13-settings-amber-2x.png` 窗内设置页（琥珀终端）2×，720×720
