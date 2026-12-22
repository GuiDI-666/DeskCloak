# DeskCloak · 录屏隐身假桌面

[![Release](https://img.shields.io/github/v/release/GuiDI-666/DeskCloak?style=flat-square&color=2563EB)](https://github.com/GuiDI-666/DeskCloak/releases)
[![Build](https://img.shields.io/github/actions/workflow/status/GuiDI-666/DeskCloak/release.yml?style=flat-square&label=CI%20%2F%20Build)](https://github.com/GuiDI-666/DeskCloak/actions)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%202004%2B%20%2F%2011-0078D4?style=flat-square)](https://github.com/GuiDI-666/DeskCloak/releases)
[![License](https://img.shields.io/github/license/GuiDI-666/DeskCloak?style=flat-square)](LICENSE)

**DeskCloak** 是一款使用 **Rust** 开发的轻量级 Windows 单文件 `.exe` 小工具（仅 ~4.6 MB，免安装、零外部运行库依赖）。

当你使用 **OBS、腾讯会议、微信/QQ 录屏、飞书共享、Win+G、剪映** 等软件录屏或共享屏幕时，**观众看到的永远是你自定义摆放好的干净假桌面，而你自己肉眼看到的依然是原本的真实桌面——点击、双击、拖拽、框选桌面图标完全不受影响，全程无需来回切换。**

> **[前往 Releases 下载最新单文件 DeskCloak.exe →](https://github.com/GuiDI-666/DeskCloak/releases/latest)**

---

## 界面与效果预览

### 清爽浅色控制台（默认主题 · 所见即所得假桌面摆放）

![DeskCloak 浅色控制台界面](docs/preview-light.png)

### 低噪深色控制台（右上角一键切换 · 联动 Windows 11 原生标题栏）

![DeskCloak 深色控制台界面](docs/preview-dark.png)

### 录屏端实际采集效果（1080p 干净假桌面 · 真原生 Windows 图标）

![DeskCloak 录屏端实际输出的 1080p 假桌面效果](docs/fake-desktop-output.png)

---

## 核心特性

* **零切换双视角隐身（纯微软官方 API，零进程注入、零内核驱动）**
  * 本机肉眼默认看到 **100% 原汁原味的真实桌面与真实图标**，鼠标操作完全穿透；
  * 录屏软件看到的桌面则是你自定义的干净假桌面 + 正常打开的所有普通应用窗口；
  * 可随时切换本机视觉为 **「透视真图标」**（本机同时看到假桌面底图与悬浮真实图标，录屏端依然完全看不到真实图标）；
  * 控制台自身默认开启反录屏（`WDA_EXCLUDEFROMCAPTURE`），录屏中途打开控制台改壁纸或拖动摆件也不会穿帮。
* **像原生 Windows 桌面一样自由摆放**
  * **Windows 原生 48×48 系统图标**：通过 `SHGetStockIconInfo` 与 `SHGetImageList(SHIL_EXTRALARGE)` 直接读取本机真实的此电脑、回收站、文件夹、文档、浏览器等原生图标；
  * **原名导入桌面 `.lnk` 快捷方式**：采用 `GetOpenFileNameW(OFN_NODEREFERENCELINKS)`，从桌面选择或直接拖入 `.lnk` 绝不解引用成目标 `.exe`，100% 保留桌面实际显示名称与 48×48 高清图标；
  * **原生桌面网格自动吸附与纵向排列**：自动读取本机 `SysListView32` 真实图标网格间距（如 `76 × 100 px`），新建/导入图标按列从上到下自动占位，拖动时自动吸附格位并智能互换/避让防重叠，支持一键「整理图标」；
  * **丰富自定义摆件**：支持假桌面图标、图片 / 透明 PNG Logo 贴纸、文字 / 便签信息卡（支持透明水印或磨砂卡片）、实时时钟与日期组件、桌面整理分区底板。
* **三模式壁纸背景独立记忆 + 多方案管理**
  * 支持 **质感渐变（含暗纹网格）/ 本地图片（含压暗与虚化，按文件魔数解码兼容假后缀图片）/ 纯色** 三种背景模式，相互切换永不丢失各自已调参数；
  * 支持多套场景方案一键切换、新建、复制、重命名与删除，所有修改立即原子落盘至系统临时目录 `%TEMP%\DeskCloak\deskcloak_config.json`（EXE 所在目录零残留，旧版同目录配置首次启动自动无感迁移）。
* **现代化双主题界面 & 一键验证录屏视角**
  * 默认清爽浅色主题，支持右上角一键切换深色主题，并联动 Windows 11 原生标题栏配色；
  * 内置 **「验证录屏视角」** 一键实拍弹窗，不用开 OBS 也能立刻核对录屏端实际采集画面；
  * 关闭窗口自动缩入系统托盘低开销后台护航，支持多显示器独立开关、防 `Win+D` 穿帮与 `explorer.exe` 重启自愈，彻底退出后 100% 还原桌面。

---

## 工作原理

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
[层 0]    Windows 原生真实桌面（WorkerW / Progman / SHELLDLL_DefView）
          - 完整保留，直接接收所有穿透下来的鼠标点击、双击、拖拽与框选交互
```

---

## 快速使用

1. 前往 [Releases](https://github.com/GuiDI-666/DeskCloak/releases) 下载单文件 `DeskCloak.exe`（或按下方说明从源码自行编译）。
2. 双击运行 `DeskCloak.exe`（需要 **Windows 10 2004 (Build 19041) 或更高版本 / Windows 11**）。
3. 在中央画布中更换壁纸或拖入图片、`.lnk` 快捷方式、`.exe` 摆放你想要的假桌面。
4. 点击右上角 **「验证录屏视角」** 确认效果后，可点击最小化到托盘，正常打开 OBS 或会议软件共享屏幕即可。

### 常用快捷键（画布选中摆件时）

| 快捷键 | 作用 |
| --- | --- |
| `方向键` / `Shift + 方向键` | 微调 / 大步移动选中摆件位置 |
| 按住 `Alt` 拖动 | 临时关闭自动吸附网格进行自由微调 |
| `Ctrl + D` | 复制当前选中摆件 |
| `Delete` | 删除当前选中摆件 |
| 按住 `Shift` 拖入图片 | 直接将拖入的图片设为当前方案壁纸 |

---

## 客观限制说明

* **仅针对软件采集**：`WDA_EXCLUDEFROMCAPTURE` 对 OBS（WGC / DXGI）、腾讯会议、飞书、微信/QQ、Win+G、剪映等主流软件录屏有效；物理硬件采集卡或手机拍屏仍会拍到本机肉眼画面。
* **桌面右键菜单**：在真实桌面上点击鼠标右键弹出的系统菜单属于独立顶层弹窗，跨进程无法隐藏，录屏时会短暂露出。
* **系统版本要求**：需要 Windows 10 2004+ 或 Windows 11（更早版本不支持 `WDA_EXCLUDEFROMCAPTURE` 透明排除）。

---

## 从源码编译

环境要求：Windows 10/11 + Rust (`x86_64-pc-windows-msvc` stable) + Visual Studio Build Tools (MSVC)。

```powershell
# 运行单元测试与无头 UI 交互测试
cargo test

# 运行 Clippy 静态检查
cargo clippy --all-targets

# 编译体积优化的单文件绿色 EXE
cargo build --release
```

编译产物位于 `target/release/DeskCloak.exe`，单文件可直接放在桌面或任意目录运行且零附带文件残留；持久化配置文件与窗口状态统一保存在系统临时目录 `%TEMP%\DeskCloak\`（`deskcloak_config.json`）。

---

## License

本项目采用 [MIT License](LICENSE) 开源。
