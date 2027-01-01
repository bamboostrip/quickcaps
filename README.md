> Language: 中文 | [English](README.en.md)

# 快键 QuickCaps（Rust + [NSH](https://nsh.dev)）

**快键 QuickCaps** 是 Windows 键盘增强工具：**CapsLock 作为修饰键** + 层 + 自定义键位 + 窗口绑定 + 剪贴板历史 + 速查表 / HUD / 键盘图。

## 截图

以下截图来自 v1.1.0 的 NSH 原生界面（中文、浅色主题），全部由界面进程直接渲染，没有 WebView。

![偏好设置（通用）](docs/screenshots/preferences-general.png)

| 快捷键速查表 | 键盘图 |
|---|---|
| ![快捷键速查表](docs/screenshots/cheat-sheet.png) | ![键盘图](docs/screenshots/keyboard-map.png) |

| 编辑键位 | 关于 |
|---|---|
| ![编辑键位](docs/screenshots/edit-keymap.png) | ![关于](docs/screenshots/about.png) |

```
quickcaps/
├─ assets/                    # SVG 图标源文件
├─ Cargo.toml                 # workspace
├─ crates/
│  ├─ ck-core/                # 共享模型：keymap schema / 键位 DSL / 49 个动作 / IPC 协议
│  ├─ ck-engine/              # 引擎 → 产出 QuickCaps.exe
│  │   src/win.rs             #   手写 Win32 FFI（无 windows crate 依赖）
│  │   src/hook.rs            #   WH_KEYBOARD_LL + CapsLock 状态机
│  │   src/dispatch.rs        #   动作 → SendInput / 窗口 / 剪贴板
│  │   src/shell.rs           #   托盘 + 剪贴板监听 + 配置热重载
│  │   src/server.rs          #   axum WebSocket IPC（/qxe /qxb /qxf）
│  │   src/store.rs           #   SQLite：kv_storage + 剪贴板历史
│  └─ ck-ui/                  # 界面 → 产出 QuickCapsUI.exe（NSH 纯 Rust：无 WebView2、无 QuickJS）
│      src/ipc.rs             #   WebSocket 客户端（tokio 线程）+ 界面进程请求流水
│      src/windows/           #   12 个窗口一个模块一个 + preferences/（设置 / 键位 / 方案 / 高级 / 应用规则 / 关于）
│      theme.json             #   设计 token（shadcn cssVars，浅 / 深两套，macOS 风格配色）
│      nsh.json               #   NSH 应用清单（id / 图标 / 主题 / 根组件 / 窗口能力）
│      res/                   #   版本信息 + 应用清单（build.rs 用 rc.exe 嵌进 exe）
│      assets/fonts/          #   内嵌备用字体：quickcaps-funkey、Source Code Pro（正文 / 等宽已改用系统字体）
└─ tools/                     # makeicons.js 生成图标（零依赖 PNG/ICO 编码）；win32-dib.ps1 剪贴板 DIB 转换
```

## 0. 下载与安装

- [GitHub Releases](https://github.com/bamboostrip/quickcaps/releases/latest) 提供 Windows 安装包 `QuickCaps-1.1.0-setup.exe` 和 `SHA256SUMS.txt`。
- 安装包按用户安装到 `%LOCALAPPDATA%\Programs\QuickCaps`，无需管理员权限；运行后的配置位于 `%APPDATA%\QuickCaps\`。
- 系统要求：Windows 10 1809+ / Windows 11 x64（NSH 的要求）；界面是原生程序，不需要 WebView2 Runtime。

## 1. 构建

```powershell
git clone https://github.com/bamboostrip/quickcaps.git
cd quickcaps

# 一次性构建两个产物
cargo build --release

# 产物
#   target\release\QuickCaps.exe     ← 引擎（托盘常驻）
#   target\release\QuickCapsUI.exe   ← 界面
```

> 依赖：Rust 1.97+（MSVC 工具链；NSH 0.12 的 MSRV）、Windows 10 1809+ / Windows 11。
> 不需要 Node/pnpm，也不需要 WebView2：界面是 NSH 纯 Rust，`cargo build` 直接编译进 `QuickCapsUI.exe`（字体也内嵌）。
> 单元测试：`cargo test --workspace`（当前 173 个 Rust `#[test]`：ck-core 39 + ck-engine 26 + ck-ui 108，其中界面层用 nsh_testing headless 驱动）；完整测试清单见 [tests/README.md](tests/README.md)。
> 安装包构建还需要 NSIS 3.x：`makensis.exe` 在 `PATH` 中，或通过 `MAKENSIS` 环境变量指定。GitHub Actions 的 Release 工作流会自动测试、构建并发布安装包。

## 2. 运行

```powershell
# 启动引擎（托盘出现图标；CapsLock 立刻变成修饰键）
.\target\release\QuickCaps.exe

# 打开设置界面（也可以单击托盘图标）
.\target\release\QuickCaps.exe --show

# 暂停/恢复、退出：托盘图标右键菜单，或偏好设置 → 通用 → 运行状态
# 已有实例时也可以用命令行退出
.\target\release\QuickCaps.exe --quit
```

> 托盘图标：**左键单击**打开偏好设置，**右键**弹出原生菜单
> （打开偏好设置 / 编辑键位 / 速查表 / 剪贴板历史 / 键盘图 / 命令面板 / 暂停·恢复 / 开机自启 / 打开配置目录 / 查看日志 / IPC 调试 / 关于 / 退出）。
> explorer 重启后会自动补回图标；菜单跟随应用主题（深色下也是深色）。
>
> 调试：**高级 → 调试 → 打开 IPC 调试**（或托盘菜单里的「IPC 调试」）可以看请求流水、
> `/qxf` 事件推送、当前 WebSocket 会话，并手填路由发一条 `/qxe` 请求。

开发态直接跑：

```powershell
cargo run -p ck-engine          # 引擎，日志打在控制台 + %APPDATA%\QuickCaps\logs\quickcaps.log
cargo run -p ck-ui              # 界面（引擎已在跑的前提下；会自动从 socket.json 读端口）
```

## 3. 配置（`%APPDATA%\QuickCaps\keymap.jsonc`）

**配置文件格式**（`$schema` / `version` / `custom_modifiers` / `vars` / `layers[].bindings`），
首次运行自动写入 `quickcaps_1.0.windows.jsonc` 的 78 条默认绑定。保存即热重载。

```jsonc
{
  "$schema": "https://cdn.jsdelivr.net/gh/quickcaps/community@main/schemas/keymap.schema.json",
  "version": "1.0",
  "custom_modifiers": { "caps": { "alias": "cx", "tap": { "action": "toggle_caps_lock" } } },
  "vars": { "apps_terminal": ["windowsterminal.exe", "powershell.exe"] },
  "layers": [
    {
      "id": "quickcaps_1_0_win",
      "name": "QuickCaps 1.0 (Windows)",
      "activation": { "type": "base" },       // base | manual | auto_app
      "on_miss": "pass_to_os",                 // continue | block | pass_to_os
      "enabled": true,
      "bindings": {
        "cx-h": "shift-ctrl-left",                          // 裸字符串 = 键序列
        "cx-space": "enter",
        "cx-alt-1": { "action": "bind_window", "slot": "1" },
        "cx-1":     { "action": "activate_window", "slot": "1" },
        "cx-c":     { "action": "clipboard_copy", "slot": "1" },
        "cx-v":     { "action": "clipboard_paste", "slot": "1" },
        "cx-shift-'": { "action": "shell_action", "command": "start https://quickcaps.com" },

        // which-key：`>` 结尾 = 前缀，块里是续接键（续接键是"裸键"，不继承 cx）
        "cx-m>": {
          "j": { "action": "activate_window", "slot": "1", "label": "跳到窗口 1" },
          "c>": { "1": { "action": "clipboard_paste", "slot": "1", "label": "粘贴槽位 1" } }
        },
        // 平铺写法，和上面嵌套块等价
        "cx-y p": { "action": "show_preferences", "label": "偏好设置" },

        // 按前台程序切换动作（$ref 引用 vars）
        "cx-a": { "action": "send_keys", "keys": "ctrl-left",
                  "when": { "apps": { "$ref": "/vars/apps_terminal" }, "action": "ctrl-left" } }
      }
    }
  ]
}
```

### 键位语法

| 写法 | 含义 |
|---|---|
| `cx-h` | `custom_modifiers` 里 alias 前缀（按住 caps）+ 键 |
| `ctrl-shift-left` | 多修饰符用 `-` 连接（`cmd` 在 Windows 等价 win） |
| `down*5` | 重复 5 次（上限 100） |
| `(ctrl-[ f)*5` | 分组重复 |
| `"end enter"` | 空格分隔 = 多段序列 |
| `cx-m>` | 前缀块（which-key），续接键为裸键 |

### 五种绑定

```jsonc
"cx-1": "activate_window"                          // 直接动作
"tab": { "type": "mod_tap", "tap": "tab" }          // 轻按=tab，按住=原键
"backspace": { "type": "long_press", "short": "backspace", "long": "ctrl-backspace", "threshold_ms": 500 }
"f4": { "type": "tap_hold", "tap": "show_cheat_sheet", "hold": "show_keyboard_map" }
"cx-g": { "type": "complex", "hold": "…", "double_tap": "…" }   // 按住 / 双击
```

### 动作类型（`ActionTagged`）

`send_keys{keys}` · `clipboard_copy|cut|paste|paste_plain{slot}` · `bind_window|activate_window{slot}` ·
`layer_push|toggle|swap{target}` · `layer_pop` · `shell_action{command}` · `hotstring{text}` ·
`wrap_selected_text_with_chars{chars}` · `action_sequence{actions}` · `noop` · 以及 `show_preferences` 等无参动作。
## 4. 默认键位（CapsLock 按住）

| 键 | 动作 | 键 | 动作 |
|---|---|---|---|
| `h j k l` | 左 下 上 右 | `u o` | 上一个词 / 下一个词 |
| `i p` | 行首 / 行尾 | `, .` | 页首 / 页尾 |
| `y` | 选中当前词 | `n m` | 删词（前/后） |
| `c x v` | 复制 / 剪切 / 粘贴 | `a` | 全选 |
| `r` | 剪贴板历史粘贴 | `f` | 用 `()` 包裹选区 |
| `1 2 3` | 绑定窗口 | `[` → `1/2/3` | 进入 nav 层后激活窗口 |
| `;` | 切换 CapsLock 大写 | `e` | 编辑键位 |
| `f1 / f2 / f3` | 速查表 / 偏好设置 / 命令面板 | `space` | 按住当 Ctrl，轻按是空格 |

## 5. 界面（NSH，纯 Rust）

界面用 **NSH（Native Shell）** 以纯 Rust 写成：没有 HTML / CSS / JS，也没有 WebView2。12 个窗口都是 NSH 组件
（`crates/ck-ui/src/windows/`），由引擎经 WebSocket 事件（`/qxf/window/action`、`/qxf/locale`…）开 / 关 / 显隐。

- **设计 token**：`crates/ck-ui/theme.json`（shadcn `cssVars` 格式），浅 / 深两套采用接近 macOS / motty 的清爽配色：

  ```
  theme   primary #007aff（深色 #0a84ff）· radius 10px
          font-sans "Segoe UI, Microsoft YaHei UI, sans-serif" · font-mono "Cascadia Mono, Consolas, Microsoft YaHei UI, monospace"
  light   background #f5f5f7 · card #ffffff · foreground #1d1d1f · border #e5e5ea · sidebar #ececef · text-mute #86868b
  dark    background #1c1c1e · card #2c2c2e · foreground #f5f5f7 · border #3a3a3c · sidebar #161618 · text-mute #8e8e93
  ```

  视觉语言：浅灰窗口底 + 白色圆角卡片（14px、细边框与轻阴影），控件圆角 8px；侧栏带图标与选中胶囊，
  开关为绿色胶囊，分段选择器为灰底白块；图标统一用内联 SVG（`currentColor` 跟随文字色），不再是字体字符。
  运行时切换外观走 NSH 的 appearance API（`set_color_scheme`）：偏好设置里的「主题」选浅色 / 深色 / 跟随系统，
  `AdaptiveColor` 与标题栏一起重绘；界面启动时由根组件读取保存的主题并应用，不依赖偏好设置窗口是否打开。
- **窗口种类**（NSH `WindowKind`）：HUD / Toast / which-key 是透明、不进任务栏、不可激活、鼠标穿透的 `Overlay`；
  速查表 / 剪贴板历史 / 键盘图是 `Panel`（显示后聚焦，搜索框可直接输入，Escape 收起）；速查表 / 剪贴板历史 / 键盘图 / 编辑键位 / 关于都去掉了系统标题栏
  （透明无边框窗口，只保留卡片内层标题与关闭按钮，拖标题栏可移动）；命令面板是无边框 `Popup`（Escape 关，失焦不关，窗口透明圆角裁剪）；
  关于是 `Dialog`；偏好设置 / 编辑键位 / 应用规则 / IPC 调试是 `Normal`。
- **字体**：正文改用系统 UI 字体 `Segoe UI`（中文由 `Microsoft YaHei UI` 补缺），等宽用 `Cascadia Mono`；
  旧版的两款内嵌字体（`quickcaps-funkey`、Source Code Pro）仍编译并注册在 exe 里作为备用。所有固定高度的控件
  都显式 `flex_row` + `items_center`，文字带显式行高，避免 NSH 默认纵向布局下的贴顶问题。
- 开发者笔记（NSH 0.12 的 API、踩过的坑、运行时验证过的结论）见 [docs/NSH_API_NOTES.md](docs/NSH_API_NOTES.md)。

窗口清单（√ = 已迁移到 NSH）：

| 窗口 | 状态 |
|---|---|
| 偏好设置（通用/键位/高级/应用规则/关于） | √ |
| 速查表 `cheat-sheet` | √ |
| 剪贴板历史 `clipboard` | √ |
| 命令面板 `command-pad` | √ |
| which-key 候选窗 | √ |
| 编辑键位 `edit-keymap` | √ |
| 键盘图 `keyboard-map`、HUD、Toast、关于窗 | √ |

## 6. 安装包

```powershell
installer\build.ps1          # release 构建 → 打包 schemes/说明 → makensis
dist\QuickCaps-1.1.0-setup.exe # 产物（约 5.2 MB）
```

- 按用户安装到 `%LOCALAPPDATA%\Programs\QuickCaps`，不弹 UAC
- 组件：开始菜单快捷方式 / 桌面快捷方式 / 开机自启（`/S` 静默安装时默认不勾）
- 不再随包 WebView2 引导器（界面是原生程序）；`QuickCapsUI.exe` 约 11.1 MB（release：opt-level=s + LTO + strip）
- 卸载：删文件+快捷方式+注册表，用户数据单独询问（静默卸载保留）
- 需要 NSIS 3.x；`installer\build.ps1` 依次查找 `MAKENSIS`、`PATH` 中的 `makensis.exe`，以及旧布局的上一级 `tools\nsis\Bin\makensis.exe`
- 推送 `v*` 标签后，GitHub Actions 的 Release 工作流会运行测试、构建安装包，并发布安装包与 `SHA256SUMS.txt`

## 7. 多方案

```
%APPDATA%\QuickCaps\keymap.jsonc          default 方案（偏好设置里编辑的那份）
%APPDATA%\QuickCaps\schemes\<name>.jsonc  自定义方案
```

偏好设置 → 方案：勾选即生效，可多选；多方案按 `id` 合并层，`custom_modifiers`/`vars` 逐键覆盖。

| 路由 | 作用 |
|---|---|
| `/qxe/schemes` | 列表（名称/路径/层数/条数/是否有效/哪些生效） |
| `/qxe/schemes/active` | 设置生效列表并热重载 |
| `/qxe/schemes/create` | 新建（复制默认 / 空白模板） |
| `/qxe/schemes/delete` | 删除 |
| `/qxe/schemes/open-dir` | 打开方案目录 |

## 8. 许可证

本项目采用 [MIT License](LICENSE)。界面框架 [NSH（Native Shell）](https://github.com/longbridge/nsh) 采用 Apache-2.0。
