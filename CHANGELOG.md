# Changelog

## v0.7.0 (2026-12-25)

* 深度升级 **Windows 10 / 11 全版本兼容与系统自愈能力**：
  * 引入 `ntdll!RtlGetVersion` 真实 Build 探测，覆盖 Windows 10 1809 / 1903–1909 / 2004–22H2 与 Windows 11 21H2–23H2 / 24H2+；
  * 进程 DPI 感知升级为三级动态加载降级（`PerMonitorV2` → `shcore` → `SetProcessDPIAware`），标题栏深浅色按 Build 分级适配，Windows 10 `< 19041` 自动安全降级无黑窗；
  * 适配 **Windows 11 24H2 (Build 26100+)** Raised Desktop（`Progman` 子级 `WorkerW`）桌面拓扑；
  * 新增 `TaskbarCreated`（资源管理器重启自动复活托盘与桌面层）、`WM_DISPLAYCHANGE`（热插拔/改分辨率响应）、`WM_POWERBROADCAST`（休眠唤醒重建 DWM Thumbnail）与 `WM_SETTINGCHANGE` 自愈监听。
* 新增 **系统级全局快捷键**：默认 `Ctrl+Alt+Shift+D` 盲操开关隐身假桌面、`Ctrl+Alt+Shift+N` 盲操轮切下一套方案（支持一键开关）。
* 新增 **50 步撤销 / 重做历史栈**（支持连续拖拽与滑块防抖合并），画布顶栏新增快捷撤销/重做按钮，支持 `Ctrl+Z` / `Ctrl+Y` / `Ctrl+Shift+Z`。
* 新增 **方案预设分享与高清导出**：支持 `.dcscene.json` 导入导出（自动去重方案与摆件 ID）及原生分辨率高清假桌面 PNG 一键导出。
* 新增 **「独立假桌面投影窗口」**（OBS 窗口采集兼容模式，适配老版 Win10 `< 19041`）与 **「系统兼容与诊断」面板**（展示精确 Build、拓扑、能力矩阵、热键/实时 PNG 开关、配置目录快捷入口与诊断报告复制）。
* 聚焦维护 Windows 单文件体验：移除冗余的 Linux / macOS 适配分支，CI 精简为纯 `windows-latest` 快速单文件构建与发布。

## v0.6.0 (2026-12-25)

* 引入 `ntdll!RtlGetVersion` 精准系统版本与 Build 探测（不受 manifest 伪装影响），实现 Windows 10 1809 / 1903–1909 / 2004–22H2 / Windows 11 21H2–23H2 / 24H2+ 分级兼容：
  * 进程 DPI 感知改为三级动态加载降级（`SetProcessDpiAwarenessContext` → `shcore!SetProcessDpiAwareness` → `SetProcessDPIAware`），兼容老版本 Windows 零入口点报错；
  * 标题栏深浅色按系统 Build 分级调用（Win10 1903–1909 使用 DWM 属性 19、Win10 2004+ 使用属性 20、Win11 22000+ 同步边框/标题色）；
  * Windows 10 < 19041 自动安全降级为实时 PNG 联动与独立投影窗口模式，绝不强行挂出黑屏框；
  * 兼容 Windows 11 24H2（Build 26100+）Raised Desktop 架构（识别 `Progman` 下子 `WorkerW` 壁纸层拓扑）。
* 接入系统级自愈事件监听：`RegisterWindowMessageW("TaskbarCreated")`（资源管理器重启后自动复活托盘图标并重锁桌面）、`WM_DISPLAYCHANGE`（热插拔副屏/改分辨率毫秒级响应）、`WM_POWERBROADCAST`（休眠唤醒自动重建 DWM Thumbnail 防黑屏）、`WM_SETTINGCHANGE`（壁纸与桌面图标网格变动同步刷新）。
* 新增系统级全局快捷键支持（默认 `Ctrl+Alt+Shift+D` 盲操开关隐身假桌面、`Ctrl+Alt+Shift+N` 盲操轮切下一套方案），并支持可选实时同步导出 `live_fake_desktop.png` 联动 OBS 图像源。

## v0.5.0 (2026-12-25)

* 跨平台架构重构：将 `windows-sys` 迁移至 `[target.'cfg(windows)'.dependencies]`，拆出统一 `src/platform/` 抽象层（`mod.rs` / `windows.rs` / `macos.rs` / `linux.rs`）与跨平台能力矩阵 `PlatformCapabilities`。
* 新增 macOS 后端（`CoreGraphics` 多屏探测、`AppKit` `NSWindowSharingNone` 反录屏控制台、`.app` Bundle 名称与图标解析、实时 PNG 联动）与 Linux 后端（X11 / Wayland 会话探测、`xrandr` 多屏解析、Freedesktop `.desktop` 本地化名称与图标主题查找、实时 PNG 联动）。
* 将图标与字体系统升级为全平台自动发现（Windows 微软雅黑 / macOS PingFang & Hiragino / Linux NotoSansCJK & WenQuanYi），并保留 Windows 原生 48×48 `SHGetStockIconInfo` / `OFN_NODEREFERENCELINKS` 完整体验。

## v0.4.5 (2026-12-25)

* 根治高发跨线程死锁无响应（`AppHangB1 / Cross-thread;Deadlock`）：彻底移除后台引擎线程对 UI 主窗口的同步 `ShowWindow` / `SetWindowDisplayAffinity` / `SetForegroundWindow` 跨线程调用，改为纯异步 `ShowWindowAsync` + 消息通道交由 UI 线程自身处理；托盘「彻底退出」优先清理叠加层并立即结束引擎消息循环，消除与 `on_exit -> shutdown` 的互等死锁。
* 为 `OverlayEngineHandle::shutdown()` 增加取消托盘模态菜单（`WM_CANCELMODE`）、启动竞态退出标志与 2 秒限时安全等待，避免退出时永久挂起主线程。
* 将 500ms 守护轮询中的跨进程 `SendMessageW(SysListView32)` 改为仅在桌面宿主变更时按需调用 80ms 超时的 `SendMessageTimeoutW(SMTO_ABORTIFHUNG)`，防止 `explorer.exe` 或第三方外壳扩展卡顿拖死本软件。
* 用安全 `RefCell<Option<EngineState>>` + 模态菜单重入锁重构托盘消息处理，消除 `TrackPopupMenu` 嵌套消息循环下的重入风险；同时为 `enforce_z_order()` 的窗口链表遍历加上 2048 步上限防止并发 Z-Order 变动死循环。
* 将全部 5 处文件选择对话框迁移至独立 STA 后台线程异步执行，避免阻塞 `eframe` 主渲染循环或受外壳扩展拖慢导致假死；为 `AppConfig::save_to_path` 增加进程内互斥锁防止双线程并发落盘冲突。

## v0.4.4 (2026-12-22)

* 修复 OBS（WGC 显示器采集）下控制台窗口隐藏到系统托盘后再重新打开时变成纯黑矩形窗口的问题：在窗口恢复可见时原子重置 `WDA_NONE → WDA_EXCLUDEFROMCAPTURE` 绕过 Windows 11 DWM 合成器退化缺陷，并同步刷新引擎侧状态。
* 为 `DeskCloak.exe` 嵌入多分辨率高清 Windows 软件图标（`16/24/32/48/64/128/256 px` `assets/deskcloak.ico`）与完整 PE 版本元数据（`build.rs`），并与窗口标题栏/任务栏图标保持 100% 视觉一致。

## v0.4.3 (2026-12-22)

* 将持久化配置文件与窗口状态统一迁移至系统临时目录 `%TEMP%\DeskCloak\`（`deskcloak_config.json` 与 `app.ron`），直接把 `DeskCloak.exe` 放在桌面或任意文件夹运行都不会产生附带文件。
* 新增首次启动无感迁移逻辑：自动识别旧版本位于 EXE 同目录或 `%APPDATA%\DeskCloak\` 的 `deskcloak_config.json` 并迁移至 `%TEMP%\DeskCloak\deskcloak_config.json`。
* `--ui-shot` 自动化预览模式完全隔离默认配置与窗口持久化状态，避免读写用户真实配置。

## v0.4.2 (2026-12-22)

* 修复高 DPI 缩放（如 125%）或窄窗口下画布顶栏拖放提示与分辨率文字重叠的问题，并将拖放提示移至监视器预览框下方居中呈现；同时优化底栏提示消息避免与状态栏重叠。
* 修复深色/浅色主题色板中预乘 Alpha 通道越界导致的深色模式画布背景圆点过亮及选中高亮发蓝问题。
* 为 `README.md` 补充浅色/深色控制台界面与 1080p 录屏输出实景预览图及项目徽章。

## v0.4.1 (2026-12-22)

* 通过 `cargo clippy --all-targets` 零警告代码规范审计。
* 完善开源发布配套文件：`LICENSE` (MIT)、新版 `README.md`、`CHANGELOG.md` 及 GitHub Actions 自动 CI/Release 工作流。

## v0.4.0 (2026-12-22)

* 预置桌面图标接入 `SHGetStockIconInfo` + `SHGetImageList(SHIL_EXTRALARGE)`，直接呈现 Windows 11 真·原生 48×48 高清图标。
* 接入原生 Win32 `GetOpenFileNameW(OFN_NODEREFERENCELINKS)`，导入桌面 `.lnk` 快捷方式不再解引用为目标 `.exe`，100% 保留桌面实际名称。
* 自动读取本机桌面 `SysListView32` 真实图标网格间距，支持假桌面图标纵向优先占位、拖拽自动吸附、落格预览框、碰撞互换避让与一键「整理图标」。
* 修复新建/多方案列表截断问题：扩大方案列表可视高度、新建自动滚动可见并弹出顶部独立自适应命名框。
* 修复预览画布下 5 字中文图标标签字号下限夹紧导致的单字换行问题。

## v0.3.1 (2026-12-22)

* 修复多方案状态下悬停导致无法点击切换方案的交互缺陷。
* 为每个方案新增 `BackgroundMemory` 独立记忆纯色/渐变/图片三套背景参数，切换模式永不丢失设置；离散操作立即原子落盘。
* 图片解码改为文件魔数头自动识别，兼容“假后缀”壁纸文件。
* 修复窗口隐藏到托盘后点「彻底退出」无响应、半透明选色器预乘变黑、多屏全关反向全开、图层点击区竞争等 7 项隐藏缺陷，并补充无头 `egui` 点击回归测试。

## v0.3.0 (2026-12-22)

* 新增清爽浅色（默认）/ 低噪深色双主题一键切换，并联动 Windows 11 原生标题栏配色。
* 加粗并提亮全套矢量图标与文字对比度。

## v0.2.0 (2026-12-22)

* 重塑工作台 UI 与自研矢量控件库，彻底修复 Windows 浅色系统主题回灌导致的样式错乱。
* 接入 Windows 11 沉浸式标题栏颜色同步与画布中心磁吸对齐辅助线。

## v0.1.0 (2026-12-22)

* 首次发布 Rust 单文件 `.exe` 双视角隐身假桌面工具：支持 `WDA_EXCLUDEFROMCAPTURE` + `DwmRegisterThumbnail` 零切换隐身、所见即所得摆放编辑器、多显示器支持、系统托盘常驻与一键验证录屏视角。
