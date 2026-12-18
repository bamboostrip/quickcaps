> Language: 中文 | [English](README.en.md)

# 快键 QuickCaps（Rust + Tauri 2）

**快键 QuickCaps** 是 Windows 键盘增强工具：**CapsLock 作为修饰键** + 层 + 自定义键位 + 窗口绑定 + 剪贴板历史 + 速查表 / HUD / 键盘图。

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
│  └─ ck-ui/                  # 界面 → 产出 QuickCapsUI.exe（Tauri 2 + WebView2）
│      web/                   #   静态前端（偏好设置 / 速查表 / HUD / Toast / 剪贴板）
│      capabilities/          #   Tauri 权限
└─ tools/makeicons.js         # 生成图标（零依赖 PNG/ICO 编码）
```

## 0. 下载与安装

- [GitHub Releases](https://github.com/bamboostrip/quickcaps/releases/latest) 提供 Windows 安装包 `QuickCaps-1.0.0-setup.exe` 和 `SHA256SUMS.txt`。
- 安装包按用户安装到 `%LOCALAPPDATA%\Programs\QuickCaps`，无需管理员权限；运行后的配置位于 `%APPDATA%\QuickCaps\`。
- 系统要求：Windows 10/11、WebView2 Runtime；缺少 WebView2 时，安装器会调用随包的微软官方引导器。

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

> 依赖：Rust 1.77+（MSVC 工具链）、Windows 10/11、WebView2 Runtime。
> 不需要 Node/pnpm：前端是静态资源，`cargo build` 直接内嵌进 `QuickCapsUI.exe`。
> 单元测试：`cargo test --workspace`（当前 62 个 Rust `#[test]` 函数）；完整测试清单见 [tests/README.md](tests/README.md)。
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

## 5. 界面（设计系统）

界面用 **Bulma + Buefy**、`quickcaps-funkey` 字体、Material Design Icons：
设计系统整套放在（`crates/ck-ui/web/theme/`）：

```
theme/quickcaps.css                              727 KB  Bulma+Buefy+主题 token+字体声明
theme/materialdesignicons-webfont.*.woff2       394 KB  MDI 图标
theme/quickcaps-funkey.regular.*.ttf             4.5 KB  正文字体
theme/SourceCodePro-VariableFont_wght.*.ttf     204 KB  等宽字体
theme/quickcaps-icons.*.svg                        16 KB  图标 sprite
```

主题 token（`:root`，深色为默认，`html[data-theme=light]` 为浅色）：

```css
--primary:#0e72b4  --success:#16833c  --danger:#db002c  --warning:#947600
--background:#111  --background-2:#191919  --border:#424242  --border-light:#343434
--text:#e8e8e8     --text-mute:#949494    --text-strong:#fff  --code-background:#343434
```

偏好设置骨架（`preferences.css`）：

```css
.layout__side { position:fixed; top:0; left:0; width:220px; padding:1.5rem .75rem;
                border-right:1px solid var(--border-light) }
.layout__main { position:absolute; top:0; left:220px; right:0; height:100vh;
                padding:1.5rem; overflow:auto }
```

窗口清单（√ = 已实现）：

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
dist\QuickCaps-1.0.0-setup.exe # 产物（约 4.3 MB）
```

- 按用户安装到 `%LOCALAPPDATA%\Programs\QuickCaps`，不弹 UAC
- 组件：开始菜单快捷方式 / 桌面快捷方式 / 开机自启（`/S` 静默安装时默认不勾）
- WebView2：检测不到就静默跑微软官方引导器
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

本项目采用 [MIT License](LICENSE)。随包附带的 Microsoft WebView2 引导器及第三方前端资源遵循各自许可。
