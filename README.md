# DeskCloak · 录屏隐身假桌面

[![Release](https://img.shields.io/github/v/release/GuiDI-666/DeskCloak?style=flat-square&color=2563EB)](https://github.com/GuiDI-666/DeskCloak/releases)
[![Build](https://img.shields.io/github/actions/workflow/status/GuiDI-666/DeskCloak/release.yml?style=flat-square&label=CI%20%2F%20Build)](https://github.com/GuiDI-666/DeskCloak/actions)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%20%7C%20macOS%20%7C%20Linux-0078D4?style=flat-square)](https://github.com/GuiDI-666/DeskCloak/releases)
[![License](https://img.shields.io/github/license/GuiDI-666/DeskCloak?style=flat-square)](LICENSE)

**DeskCloak** 是一款使用 **Rust** 开发的轻量级单文件桌面隐私工具（Windows 单文件 `.exe` 约 4.6 MB，免安装、零外部运行库依赖；同步提供 macOS 与 Linux 跨平台兼容模式）。

当你使用 **OBS、腾讯会议、微信/QQ 录屏、飞书共享、Win+G、剪映** 等软件录屏或共享屏幕时，**观众看到的永远是你自定义摆放好的干净假桌面，而你自己肉眼看到的依然是原本的真实桌面——点击、双击、拖拽、框选桌面图标完全不受影响，全程无需来回切换。**

> **[前往 Releases 下载最新单文件发行版 →](https://github.com/GuiDI-666/DeskCloak/releases/latest)**

---

## 界面与效果预览

### 清爽浅色控制台（默认主题 · 所见即所得假桌面摆放）

![DeskCloak 浅色控制台界面](docs/preview-light.png)

### 低噪深色控制台（右上角一键切换 · 联动 Windows 10/11 原生标题栏）

![DeskCloak 深色控制台界面](docs/preview-dark.png)

### 录屏端实际采集效果（1080p 干净假桌面 · 真原生 Windows 图标）

![DeskCloak 录屏端实际输出的 1080p 假桌面效果](docs/fake-desktop-output.png)

---

## 多系统与全版本兼容矩阵

| 操作系统 / 环境 | 零切换双视角隐身 | 控制台反录屏 | 托盘与重启自愈 | 全局快捷键 | 独立投影窗口 / OBS 实时 PNG |
| --- | :---: | :---: | :---: | :---: | :---: |
| **Windows 11 (21H2–23H2 / 24H2+)** | ✅ 完整支持（含 24H2 Raised Desktop） | ✅ WDA 防黑窗自愈 | ✅ `TaskbarCreated` 自愈 | ✅ | ✅ |
| **Windows 10 (2004–22H2 / Build ≥ 19041)** | ✅ 完整支持 | ✅ 完整支持 | ✅ `TaskbarCreated` 自愈 | ✅ | ✅ |
| **Windows 10 早期版 (1809–1909 / Build < 19041)** | ⬇ 安全降级（无黑框） | ⬇ 安全降级 | ✅ | ✅ | ✅ 推荐使用 |
| **macOS (Apple Silicon / Intel)** | ⬇ 受 ScreenCaptureKit 限制 | ✅ `NSWindowSharingNone` | — | — | ✅ 推荐使用（支持 `.app` 解析） |
| **Linux (X11 / Wayland)** | ⬇ 受会话隔离限制 | — | — | — | ✅ 推荐使用（支持 `xrandr` 与 `.desktop` 解析） |

> 点击顶栏盾牌图标或底栏 **「兼容与诊断」** 可随时查看当前系统的精确版本、桌面拓扑与实时能力矩阵，并一键开启「独立假桌面投影窗口」或「实时 PNG 联动」。

---

## 核心特性

* **零切换双视角隐身（纯官方系统 API，零进程注入、零内核驱动）**
  * **Windows 10 2004+ / Windows 11 24H2+**：本机肉眼默认看到 **100% 原汁原味的真实桌面与真实图标**，鼠标操作完全穿透；录屏软件看到的是你自定义的干净假桌面 + 所有正常打开的普通应用窗口；
  * 支持随时切换本机视觉为 **「透视真图标」**，以及控制台自身防录屏（`WDA_EXCLUDEFROMCAPTURE` + 托盘重开防黑窗保护）；
  * 内置全平台通用的 **「独立假桌面投影窗口」** 与 **实时 `live_fake_desktop.png` 导出**，在 macOS、Linux（Wayland/X11）与早期 Windows 10 上亦可无缝对接 OBS 窗口采集或图像源。
* **像原生桌面一样自由摆放 + 完整编辑流**
  * **原生 48×48 系统图标**：Windows 上通过 `SHGetStockIconInfo` + `SHGetImageList(SHIL_EXTRALARGE)` 直接读取本机真实的此电脑、回收站、文件夹、文档、浏览器等原生图标；
  * **原名导入快捷方式**：Windows 使用 `OFN_NODEREFERENCELINKS` 绝不解引用 `.lnk` 真实名称；macOS 自动解析 `.app/Contents/Info.plist`；Linux 自动解析 `.desktop` 的 `Name[zh_CN]` 与系统图标主题；
  * **原生网格吸附与撤销/重做**：自动读取本机 `SysListView32` 真实图标网格间距，支持纵向优先占位、拖拽落格预览、碰撞互换避让、一键「整理图标」以及 **50 步撤销/重做历史栈**（`Ctrl+Z` / `Ctrl+Y`）；
  * **丰富自定义摆件**：支持假桌面图标、图片 / 透明 PNG Logo 贴纸、文字 / 便签信息卡、实时时钟与日期组件、桌面整理分区底板。
* **三模式壁纸背景记忆 + 方案分享与高清导出**
  * 支持 **质感渐变（含暗纹网格）/ 本地图片（含压暗与虚化，按文件魔数解码兼容假后缀图片）/ 纯色** 三种模式独立记忆，切换永不丢失已调参数；
  * 支持多套场景方案切换、新建、复制、重命名、删除、**`.dcscene.json` 跨设备导入导出**，以及 **一键导出显示器原生分辨率高清假桌面 PNG**；
  * 持久化配置统一保存在系统临时目录（Windows 为 `%TEMP%\DeskCloak\deskcloak_config.json`），程序所在目录零残留，旧版配置首次启动自动无感迁移。
* **全自动系统事件自愈与全局快捷键**
  * 监听 `TaskbarCreated`（资源管理器重启自动复活托盘与桌面层）、`WM_DISPLAYCHANGE`（热插拔副屏/改分辨率实时响应）、`WM_POWERBROADCAST`（休眠唤醒自动重建 DWM Thumbnail）与 `WM_SETTINGCHANGE`；
  * 内置系统级全局快捷键：`Ctrl+Alt+Shift+D` 盲操开关隐身假桌面，`Ctrl+Alt+Shift+N` 盲操轮切下一套方案（可在「系统兼容与诊断」中随时开关）。

---

## 工作原理（Windows 双视角原生引擎）

```text
[最上层]  任务栏 & 所有普通应用窗口（浏览器、IDE、微信、游戏等）
   ↓
[层 2]    RealDesktopMirrorWindow（本机肉眼可见层）
          - WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE（鼠标 100% 穿透）
          - DwmRegisterThumbnail GPU 零拷贝实时镜像真实桌面壁纸与图标层
          - SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE) → 录屏软件自动隐身剥离
   ↓
[层 1]    FakeDesktopWindow（录屏可见层）
          - WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE（鼠标 100% 穿透）
          - 绘制你的自定义壁纸与自由摆放的所有假桌面元素 → OBS/会议软件实际看到的桌面
   ↓
[层 0]    Windows 原生真实桌面（WorkerW / Progman / Win11 24H2 Raised Desktop / SHELLDLL_DefView）
          - 完整保留，直接接收所有穿透下来的鼠标点击、双击、拖拽与框选交互
```

---

## 快速使用

1. 前往 [Releases](https://github.com/GuiDI-666/DeskCloak/releases) 下载对应平台发行版（Windows 为单文件 `DeskCloak.exe`）。
2. 双击运行，在中央画布中更换壁纸或拖入图片、`.lnk` / `.app` / `.desktop` 快捷方式摆放你的假桌面。
3. 点击右上角 **「验证录屏视角」** 确认效果，或点击盾牌按钮打开 **「系统兼容与诊断」** 开启独立投影窗口 / 全局快捷键 / 方案导出。

### 常用快捷键

| 快捷键 | 作用 |
| --- | --- |
| `Ctrl + Alt + Shift + D` | 全局盲操开关假桌面隐身（Windows） |
| `Ctrl + Alt + Shift + N` | 全局盲操轮切下一套假桌面方案（Windows） |
| `Ctrl + Z` / `Ctrl + Y`（或 `Ctrl + Shift + Z`） | 撤销 / 重做画布与属性编辑 |
| `方向键` / `Shift + 方向键` | 微调 / 大步移动选中摆件位置 |
| 按住 `Alt` 拖动 | 临时关闭自动吸附网格进行自由微调 |
| `Ctrl + D` | 复制当前选中摆件 |
| `Delete` | 删除当前选中摆件 |
| 按住 `Shift` 拖入图片 | 直接将拖入的图片设为当前方案壁纸 |

---

## 客观限制说明

* **仅针对软件采集**：`WDA_EXCLUDEFROMCAPTURE` 对 OBS（WGC / DXGI）、腾讯会议、飞书、微信/QQ、Win+G、剪映等主流软件录屏有效；物理硬件采集卡或手机拍屏仍会拍到本机肉眼画面。
* **桌面右键菜单**：在真实桌面上点击鼠标右键弹出的系统菜单属于独立顶层弹窗，跨进程无法隐藏，录屏时会短暂露出。
* **非 Windows 平台说明**：由于 macOS ScreenCaptureKit 与 Linux Wayland 的进程隔离策略，双视角原生桌面镜像仅在 Windows 10 2004+ / Windows 11 上可用；macOS / Linux 及早期 Win10 请使用内置的「独立假桌面投影窗口」或「实时 PNG 联动」对接 OBS。

---

## 从源码编译

```bash
# 运行全部单元测试与无头 UI 交互测试
cargo test

# 运行 Clippy 静态检查（零警告要求）
cargo clippy --all-targets -- -D warnings

# 编译体积优化的 Release 二进制
cargo build --release
```

Linux 编译前需安装 GUI 与系统对话框开发头（Ubuntu/Debian）：
```bash
sudo apt-get install -y pkg-config libgtk-3-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libgl1-mesa-dev libwayland-dev
```

---

## License

本项目采用 [MIT License](LICENSE) 开源。
