# 桌仪 · LocalDeck 2.1.0

一个纯 Rust 原生 Windows 11 桌面迷你仪表：CPU、内存、温度、核显 / 独显、网络，以及 Codex、Antigravity、Claude、DeepSeek、MiniMax 五路额度与余额，全部放进一块 **360 × 360** 的方形 LCD。

单文件仅约 **916 KB**，零运行时依赖（无需 .NET、无需 WebView2），静息私有内存约 **15 MB**，直接双击 `LocalDeck.exe` 即可运行。

> **GitHub 源码**：https://github.com/coffaye/local-deck  
> **下载最新版**：https://github.com/coffaye/local-deck/releases/latest

![赛博朋克 · 性能优先](screenshots/demo/01-monitor.png)

> 截图使用演示数据；实际运行时硬件与额度均从本机读取。

![赛博朋克 · 额度优先](screenshots/demo/06-monitor-quota-2x.png)

![极简浅色](screenshots/demo/08-light-2x.png)

![琥珀终端](screenshots/demo/09-amber-2x.png)

![窗内设置页](screenshots/demo/02-settings.png)

## 当前版本

- **纯 Rust 原生架构**：Win32 + Direct2D / DirectWrite / WIC + WinHTTP + 原生 PDH / DXGI / NVML / `GetIfTable2`。无 .NET Runtime、无 WebView2、无 LibreHardwareMonitor，免安装单文件约 **916 KB**，私有内存约 **15 MB**，静息 CPU 接近 **0%**。
- **双样式**：设置 → 窗口右侧的「样式」选择「性能优先 / 额度优先」，保存后立即切换并持久化。
  - **性能优先**：CPU / 内存大数字在上，历史曲线居中，额度区在底部。
  - **额度优先**：额度区置顶并放大五路数值；CPU / 内存缩小，曲线下移，传感器行留底部。
- **三套主题**：设置 → 窗口右侧的「主题」可选「赛博朋克」（默认）/「极简浅色」/「琥珀终端」；检测台与设置页整体色调、字体与明暗联动切换，版式、窗口尺寸与数据源不变。
- **额度区（1–5 路自由开关 · 全组合自适应排版）**：
  - 支持在设置 → 数据源各条目右侧自由开关检测台显示（可任选 1–5 路，至少保留 1 项）；关闭的数据源同时跳过后台进程与网络轮询，进一步降低内存与 CPU 占用。
  - 默认 5 路全开为上排 2 卡（`CODEX`｜`ANTIGRAVITY`）+ 下排 3 卡（`CLAUDE`｜`DEEPSEEK`｜`MINIMAX`）；选择 1–4 路时按卡片内容密度自动重排为单卡主视图、双栏加权、单行三栏或 2×2 网格，确保宽卡不挤压、`CLAUDE` 与 `DEEPSEEK` 同排等高对齐。
- **同框设置页**：顶部 `检测台 / 设置` 在同一个 `360 × 360` 窗框内无缝切换；包含「数据源 / 刷新 / 窗口」三组卡片、主题色细滚动条、下拉浮层、胶囊开关、后台异步连接测试，以及固定在底部的「保存并应用」按钮。
- **360 × 360 固定方形窗口**：布局紧凑，不支持拖拽缩放，拖动顶部空白处移动。
- **窗口吸附**：拖动时可贴齐屏幕工作区、其他窗口边缘，以及部分程序通过 Windows UI Automation 暴露的分隔线；可在设置 → 窗口中关闭。
- **背景透明度滑条**：位于顶部图钉左侧，只调整背景 alpha，文字、数字和控件保持 100% 不透明。
- **标题栏隐藏**：失焦时整块窗框上沿下移、窗口高度缩短，正文位置不变；重新聚焦恢复。
- **系统托盘**：点 X 隐藏到通知区；左键打开，右键原生菜单提供「打开 / 退出」。Windows 11 新图标可能在 `^` 中，展开后拖出一次即可固定。

## 下载与运行

Release 资产：

- `LocalDeck.exe`：独立单文件（Windows x64，约 **916 KB**），零外部依赖，直接双击运行。
- `SHA256SUMS.txt`：可执行文件的 SHA256 校验值。

不需要管理员权限，也不会解压到 `%TEMP%`。程序未做商业代码签名，首次下载运行可能出现 Windows SmartScreen 提示，点击「更多信息 → 仍要运行」即可。

**关闭 / 退出**：点 X 隐藏到托盘，不退出。左键托盘图标恢复；右键托盘图标选「退出」真正结束进程。若系统策略拒绝托盘注册，程序会退化为最小化到任务栏。

**设置与密钥**：如果 `LocalDeck.exe` 同目录已有 `LocalDeck-data\settings.json`，程序优先使用它；否则使用 `%APPDATA%\LocalDeck\settings.json`。API Key 使用 Windows DPAPI 加密，不会明文落盘，也不会进入仓库或 Release 资产。

## 界面与数据

### 检测台

- **CPU**：`GetSystemTimes` 采样，DSEG7 数字、分段进度格与历史曲线。
- **内存**：`GlobalMemoryStatusEx`，显示百分比和已用 / 总容量。
- **CPU 温度**：ACPI 热区 PDH 计数器，适合看趋势，不等同于 HWiNFO 的 CPU package 温度。
- **核显**：DXGI LUID 匹配 + Windows 原生 PDH `\GPU Engine(*engtype_3D)\Utilization Percentage` 只读采样；核显通常无独立温度传感器，温度显示 `—`。
- **独显**：动态加载系统 `nvml.dll`（NVIDIA NVML），读取利用率和温度（单位 `℃`）。
- **网络**：`GetIfTable2` 统计所选网卡收发字节差，自动过滤虚拟过滤驱动，显示上下行速率。
- **刷新**：硬件刷新可在 1 / 2 / 5 / 10 秒间切换。

### Codex 额度

展示 5H / 7D 剩余额度与各自的重置时间。读取链路只读，不消费额度、不执行重置：

1. 本机 `codex app-server` 的只读 JSON-RPC；
2. 本机 Codex 登录态（WinHTTP 只读请求）；
3. 最近的本地 rollout 快照。

不会刷新或写入 Codex token，也不会把 token 写入日志或发送给第三方。

### Antigravity 额度（Gemini / Claude+GPT）

通过本机官方 Antigravity CLI（`agy`）只读执行 `/usage`，解析 `command.data.groups` 中的两组额度（`Gemini Models` 与 `Claude and GPT models`），各含 5 小时 / 7 天窗口与重置时间；100% 且 `reset_time` 为 epoch-zero 时显示 `—`。

自动扫描 PATH 与常见安装目录中的 `agy`；也可在设置 → 数据源 → `Antigravity (agy) 路径` 浏览指定并测试。未安装 `agy` 时显示「未配置」。

### Claude 余额

自动读取 `%USERPROFILE%\.claude\settings.json` 的 `env.ANTHROPIC_AUTH_TOKEN` 和 `env.ANTHROPIC_BASE_URL`，默认只读请求：

```text
<ANTHROPIC_BASE_URL>/v1/usage
```

显示供应商返回的余额（USD / CNY）和今日实际消耗。可在设置 → 数据源中覆盖查询地址或手动填入 Key（DPAPI 加密保存，留空继续使用 Claude CLI 配置）。

### DeepSeek 余额

通过官方 `GET https://api.deepseek.com/user/balance` 读取余额（CNY / USD）和可用状态。可在设置中填写 API Key 并测试；也支持环境变量 `DEEPSEEK_API_KEY`。

### MiniMax M Plan

在设置 → 数据源 → `MiniMax Key（M Plan）` 填入 **M Plan 订阅 Key**（非按量计费普通 Key），默认只读查询：

```text
https://www.minimax.cn/v1/token_plan/remains
```

如需国际站可改为 `https://www.minimax.io/v1/token_plan/remains`。底部 MINIMAX 卡显示 5 小时 / 周两个剩余百分比与重置时间。

## 构建与验证

要求 Windows x64、Rust (`x86_64-pc-windows-gnu` 或 MSVC 工具链)：

```powershell
pwsh .\build.ps1
```

输出 `dist\LocalDeck.exe`（自动保留 `dist\LocalDeck-data\` 下的用户配置并设置 Medium 完整性）。

验证：

```powershell
# 无窗口自检（在临时目录运行，输出 LocalDeck-selftest.txt）
.\dist\LocalDeck.exe --selftest

# 使用演示数据离屏渲染截图
.\dist\LocalDeck.exe --demo --capture .\screenshots\demo
```

## 已知边界

- 窗口固定为 360 × 360，不提供缩放；可拖动顶部空白处移动。
- 核显只读取 3D 负载，没有可靠的独立温度；独显温度来自本机 NVIDIA 驱动的 `nvml.dll`。
- CPU 温度来自 ACPI，部分主板可能无该计数器，此时显示 `—`。
- Codex 额度依赖本机登录态；接口不可用时会回退到本地快照。
- Windows 11 的托盘图标默认可能进入 `^`；应用会尝试设为常显，未生效时拖出一次即可。
- 未做商业代码签名，首次下载运行可能出现 SmartScreen 提示。
- Antigravity 额度依赖本机已安装并登录的官方 `agy` CLI；未安装时显示「未配置」。
- MiniMax 额度需要 M Plan 订阅 Key；普通按量计费 API Key 不能查询 M Plan 窗口。
- Claude 余额来自供应商 `/v1/usage` 接口，字段和语义由供应商决定，换供应商时可在设置中修改查询地址。
- DeepSeek 余额需要自己的 API Key；仓库不内置任何账户凭据。

## 目录

```text
Cargo.toml                Rust 项目配置（Win32 / Direct2D / WinHTTP）
build.rs                  嵌入 Windows 图标资源
build.ps1                 发布构建脚本（保留 LocalDeck-data）
src/main.rs               入口、单实例互斥、--selftest / --capture
src/settings.rs           配置路径与持久化
src/dpapi.rs              Windows DPAPI 密钥加解密
src/http.rs               原生 WinHTTP 客户端
src/hardware/             CPU / 内存 / 温度 / DXGI+PDH 核显 / NVML 独显 / 网卡采样
src/quota/                Codex / Antigravity / Claude / DeepSeek / MiniMax 五路只读查询
src/ui/                   Direct2D 渲染、三套主题、窗内设置页、托盘、窗口吸附
src/selftest.rs           无窗口自检（14 项，含 31 种额度组合验证）
assets/                   嵌入 DSEG7 字体、77 霓虹图标与资源脚本
docs/DESIGN.md            设计说明
screenshots/              界面证据
```

## 第三方

- **DSEG7 Classic**，作者 keshikan，SIL Open Font License 1.1；文件位于 `assets/`，许可证见 `assets/DSEG-LICENSE.txt`。
- Codex、Antigravity、Claude、DeepSeek 与 MiniMax 接口的使用受各自服务条款约束；本项目只做本机个人仪表展示。
