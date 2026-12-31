> Language: 中文 | [English](README.en.md)

# QuickCaps 测试套件

分三层验证：纯 Rust 单测 → 运行时功能测试 → UI 窗口测试。所有运行时测试都会**备份并还原** `%APPDATA%\QuickCaps\keymap.jsonc`，结束后退出引擎，不会留下测试污染。界面是 NSH 纯 Rust 程序（`QuickCapsUI.exe`），没有 web view：按钮点击、输入框这类 DOM 级检查做不了，由 `cargo test` 里的 nsh_testing headless 测试覆盖（`crates/ck-ui/src/windows/**`）；脚本只看窗口（EnumWindows）、`logs\ui.log` 和前台窗口是否被抢。

## 跑全套

```powershell
git clone https://github.com/bamboostrip/quickcaps.git
cd quickcaps
.\tests\run-all.ps1            # 先构建，再依次跑 01~09、11
.\tests\run-all.ps1 -NoBuild   # 已有 debug 产物时跳过构建
```

单个测试也可以单独跑：

```powershell
pwsh -NoProfile -File .\tests\03-recording.ps1
```

## 测试清单

| 脚本 | 层 | 验证内容 | 验收依据 |
|---|---|---|---|
| `01-unit.ps1` | Rust 单测（173 项：ck-core 39 + ck-engine 26 + ck-ui 108） | `cargo test --workspace`：配置/键位/动作语义 + 剪贴板多格式快照编解码、DIB/HDROP/HBITMAP 转换、格式可还原性判定、第三方改写识别、历史快照去重与回退等 | 默认模板 `quickcaps_1.0.windows.jsonc`、showcase 模板、config/action 错误码常量 |
| `02-core.ps1` | 运行时 | CapsLock 别名键、cx-c 复制进剪贴板历史、cx-alt-1 窗口绑定、暂停/恢复、退出 | 默认 78 条绑定 + 托盘暂停行为 |
| `03-recording.ps1` | 运行时 | 录制 Ctrl+Shift+A、录制 CapsLock+H → `cx-h`、录制结果写入配置并热重载后按键生效（编辑键位窗口的按钮接线由 cargo test 覆盖） | `/qxe/keyset/recording-*` 路由与 `/qxf/keyset/recording` 事件 |
| `04-clipboard-alt.ps1` | 运行时 | CapsLock+Alt+C/V 后不粘 Alt，cx-alt-c/v 命中槽位 2，粘贴后系统剪贴板保持原值 | release/restore modifiers 链 + 剪贴板事务还原 |
| `05-config.ps1` | 运行时 | token 鉴权、坏配置不覆盖、合法配置热重载、append-item、精简后路由返回 NotFound、environment 的 paused 字段 | `/qxe/config/*` 契约与 token/origin 校验 |
| `06-ui.ps1` | UI | 12 个窗口逐个开：zh-CN 标题正确、外框尺寸不小于 `src/windows/mod.rs` 的内容尺寸、`ui.log` 有「窗口已创建」与「已连接到引擎」、浮层与 `activate:false` 的面板不抢前台 | `crates/ck-ui/src/windows/mod.rs` 的注册表（`WINDOWS` / `window_title`） |
| `07-tray-ipc.ps1` | 运行时 + UI | 托盘右键弹出原生菜单（class `#32768`）、菜单项数量、选中「打开偏好设置」真的派发、`/qxe/debug/socket-sessions` 与 `/qxe/debug/ipc-log` 有流水、IPC 调试窗口能开且引擎侧记录了界面进程经 WS 发来的 `/qxe/environment` | `crates/ck-engine/src/shell.rs`、`/qxe/debug/socket-sessions`、`/qxe/debug/ipc-log` |
| `08-key-symmetry.ps1` | 运行时 | 别名键按住时按未绑定键不卡键、`tap_hold` 轻按/长按在别名修饰下能正确结算、普通键透传 | `KeyboardEngine` 的 tap/hold 结算与 `on_miss: pass_to_os` 语义 |
| `09-clipboard-robust.ps1` | 运行时 | 真 CF_DIB 图片进历史、缩略图按设置（320×200）而不是硬编码 160×120、删条目连带删图片文件、历史粘贴后原系统剪贴板还原、剪贴板所有者卡死时托盘不被拖死 | 格式快照 + 图片缩略图；Win32 延迟渲染（WM_RENDERFORMAT）行为 |
| `11-clipboard-transaction.ps1` | 运行时 | 独立 APPDATA 下验证复制/剪切/粘贴/纯文本粘贴/历史点击：前台窗口收到内容；原系统剪贴板的 Unicode+ANSI+DIB+注册格式逐字节还原；并发第三方复制被保留且不被回声污染；历史无回声且后续外部复制正常采集 | `clipboard::transact`、`sysclip` 多格式快照、后台采集序列号去重 |

## 前提

- Windows 10 1809+ / Windows 11 x64 + Rust 1.97+（NSH 0.12 的 MSRV）；不需要 Node，也不需要 WebView2。
- 先 `cargo build --workspace` 生成 `target\debug\QuickCaps.exe` 和 `QuickCapsUI.exe`；`run-all.ps1` 默认会构建。

## 注意

- 测试注入真实键盘事件，运行期间不要操作键盘鼠标。
- 每个脚本都先 `Stop-Process` 清掉残留的 QuickCaps 进程；测试结束也会退出引擎。
- `03-recording.ps1` 的 `finally` 会还原配置，即使中途失败也不会把录制出的测试绑定留在用户配置里。
- `common.ps1` 里的 `Set-TestClipboard` 会重试并校验剪贴板内容，避免 `Set-Clipboard` 在连续测试时偶发没生效造成的假失败。
- 退出引擎走 `Stop-EngineViaIpc`，吞掉连接被服务端主动关闭时的报错，避免测试脚本因此误报失败。
