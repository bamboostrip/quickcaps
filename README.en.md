> Language: [中文](README.md) | English

# QuickCaps (Rust + [NSH](https://nsh.dev))

**QuickCaps** is a Windows keyboard enhancement tool: **CapsLock as a modifier** + layers + custom key mappings + window bindings + clipboard history + cheat sheet / HUD / keyboard map.

## Screenshots

All screenshots below are from the v1.1.0 NSH native UI (Chinese, light theme), rendered directly by the UI process with no WebView.

![Preferences (General)](docs/screenshots/preferences-general.png)

| Cheat Sheet | Keyboard Map |
|---|---|
| ![Cheat Sheet](docs/screenshots/cheat-sheet.png) | ![Keyboard Map](docs/screenshots/keyboard-map.png) |

| Edit Keymap | About |
|---|---|
| ![Edit Keymap](docs/screenshots/edit-keymap.png) | ![About](docs/screenshots/about.png) |

```
quickcaps/
├─ assets/                    # SVG icon sources
├─ Cargo.toml                 # workspace
├─ crates/
│  ├─ ck-core/                # Shared models: keymap schema / key DSL / 49 actions / IPC protocol
│  ├─ ck-engine/              # Engine → produces QuickCaps.exe
│  │   src/win.rs             #   Hand-written Win32 FFI (no windows crate dependency)
│  │   src/hook.rs            #   WH_KEYBOARD_LL + CapsLock state machine
│  │   src/dispatch.rs        #   Actions → SendInput / windows / clipboard
│  │   src/shell.rs           #   Tray + clipboard watcher + configuration hot reload
│  │   src/server.rs          #   axum WebSocket IPC (/qxe /qxb /qxf)
│  │   src/store.rs           #   SQLite: kv_storage + clipboard history
│  └─ ck-ui/                  # UI → produces QuickCapsUI.exe (native NSH, pure Rust: no WebView2, no QuickJS)
│      src/ipc.rs             #   WebSocket client (tokio thread) + the UI's request log
│      src/windows/           #   One module per window (12) + preferences/ (General / Keymap / Schemes / Advanced / App Rules / About)
│      theme.json             #   Design tokens (shadcn cssVars, light + dark, macOS-style palette)
│      nsh.json               #   NSH app manifest (id / icon / theme / root component / window capabilities)
│      res/                   #   Version info + application manifest (embedded by build.rs via rc.exe)
│      assets/fonts/          #   Embedded fallback fonts: quickcaps-funkey, Source Code Pro (system fonts are used now)
└─ tools/                     # makeicons.js generates icons (zero-dependency PNG/ICO encoder); win32-dib.ps1 converts clipboard DIBs
```

## 0. Download and Install

- [GitHub Releases](https://github.com/bamboostrip/quickcaps/releases/latest) provides the Windows installer `QuickCaps-1.1.0-setup.exe` and `SHA256SUMS.txt`.
- The installer is per-user under `%LOCALAPPDATA%\Programs\QuickCaps` and does not require administrator privileges. After launch, configuration lives in `%APPDATA%\QuickCaps\`.
- Requirements: Windows 10 1809+ / Windows 11 x64 (what NSH needs); the UI is native, so no WebView2 Runtime is required.

## 1. Build

```powershell
git clone https://github.com/bamboostrip/quickcaps.git
cd quickcaps

# Build both artifacts in one pass
cargo build --release

# Artifacts
#   target\release\QuickCaps.exe     ← engine (stays resident in the tray)
#   target\release\QuickCapsUI.exe   ← UI
```

> Requirements: Rust 1.97+ with the MSVC toolchain (the MSRV of NSH 0.12) and Windows 10 1809+ / Windows 11.
> Node/pnpm and WebView2 are not required: the UI is native NSH pure Rust and `cargo build` compiles it straight into `QuickCapsUI.exe` (fonts included).
> Unit tests: `cargo test --workspace` (currently 173 Rust `#[test]`s: ck-core 39 + ck-engine 26 + ck-ui 108, the UI layer driven headless by nsh_testing); see [tests/README.en.md](tests/README.en.md) for the full test inventory.
> Building the installer also requires NSIS 3.x: put `makensis.exe` on `PATH` or point the `MAKENSIS` environment variable at it. The GitHub Actions Release workflow runs the tests, builds the installer, and publishes the release artifacts automatically.

## 2. Run

```powershell
# Start the engine (a tray icon appears; CapsLock immediately becomes a modifier)
.\target\release\QuickCaps.exe

# Open preferences (you can also click the tray icon)
.\target\release\QuickCaps.exe --show

# Pause/resume and quit: tray context menu, or Preferences → General → Running State
# You can also quit from the command line when an instance is already running
.\target\release\QuickCaps.exe --quit
```

> Tray icon: **left-click** opens preferences, **right-click** opens the native menu
> (Open Preferences / Edit Keymap / Cheat Sheet / Clipboard History / Keyboard Map / Command Pad / Pause·Resume / Start at Login / Open Config Folder / View Logs / IPC Debug / About / Quit).
> The icon is restored automatically after explorer restarts; the menu follows the application theme (dark in dark mode).
>
> Debugging: **Advanced → Debug → Open IPC Debug** (or **IPC Debug** in the tray menu) shows request traffic,
> `/qxf` event pushes, and current WebSocket sessions; you can also enter a route manually and send a `/qxe` request.

Run directly during development:

```powershell
cargo run -p ck-engine          # Engine; logs to the console and %APPDATA%\QuickCaps\logs\quickcaps.log
cargo run -p ck-ui              # UI (with the engine already running; reads the port from socket.json automatically)
```

## 3. Configuration (`%APPDATA%\QuickCaps\keymap.jsonc`)

**Configuration file format** (`$schema` / `version` / `custom_modifiers` / `vars` / `layers[].bindings`).
On first run, the 78 default bindings from `quickcaps_1.0.windows.jsonc` are written automatically. Saving triggers a hot reload.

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
        "cx-h": "shift-ctrl-left",                          // Plain string = key sequence
        "cx-space": "enter",
        "cx-alt-1": { "action": "bind_window", "slot": "1" },
        "cx-1":     { "action": "activate_window", "slot": "1" },
        "cx-c":     { "action": "clipboard_copy", "slot": "1" },
        "cx-v":     { "action": "clipboard_paste", "slot": "1" },
        "cx-shift-'": { "action": "shell_action", "command": "start https://quickcaps.com" },

        // which-key: a trailing `>` marks a prefix; the block contains continuation keys (continuation keys are "bare keys" and do not inherit cx)
        "cx-m>": {
          "j": { "action": "activate_window", "slot": "1", "label": "Go to window 1" },
          "c>": { "1": { "action": "clipboard_paste", "slot": "1", "label": "Paste slot 1" } }
        },
        // Flat notation, equivalent to the nested block above
        "cx-y p": { "action": "show_preferences", "label": "Preferences" },

        // Switch actions by foreground app ($ref references vars)
        "cx-a": { "action": "send_keys", "keys": "ctrl-left",
                  "when": { "apps": { "$ref": "/vars/apps_terminal" }, "action": "ctrl-left" } }
      }
    }
  ]
}
```

### Key Syntax

| Notation | Meaning |
|---|---|
| `cx-h` | Alias prefix from `custom_modifiers` (hold CapsLock) + key |
| `ctrl-shift-left` | Join multiple modifiers with `-` (`cmd` is equivalent to `win` on Windows) |
| `down*5` | Repeat 5 times (maximum 100) |
| `(ctrl-[ f)*5` | Repeat a group |
| `"end enter"` | Space-separated = multi-segment sequence |
| `cx-m>` | Prefix block (which-key); continuation keys are bare keys |

### Five Binding Forms

```jsonc
"cx-1": "activate_window"                          // Direct action
"tab": { "type": "mod_tap", "tap": "tab" }          // Tap = tab; hold = original key
"backspace": { "type": "long_press", "short": "backspace", "long": "ctrl-backspace", "threshold_ms": 500 }
"f4": { "type": "tap_hold", "tap": "show_cheat_sheet", "hold": "show_keyboard_map" }
"cx-g": { "type": "complex", "hold": "…", "double_tap": "…" }   // Hold / double-tap
```

### Action Types (`ActionTagged`)

`send_keys{keys}` · `clipboard_copy|cut|paste|paste_plain{slot}` · `bind_window|activate_window{slot}` ·
`layer_push|toggle|swap{target}` · `layer_pop` · `shell_action{command}` · `hotstring{text}` ·
`wrap_selected_text_with_chars{chars}` · `action_sequence{actions}` · `noop` · and no-argument actions such as `show_preferences`.

## 4. Default Key Mappings (CapsLock held)

| Key | Action | Key | Action |
|---|---|---|---|
| `h j k l` | Left / Down / Up / Right | `u o` | Previous word / Next word |
| `i p` | Start of line / End of line | `, .` | Start of page / End of page |
| `y` | Select current word | `n m` | Delete word (backward / forward) |
| `c x v` | Copy / Cut / Paste | `a` | Select all |
| `r` | Paste from clipboard history | `f` | Wrap selection with `()` |
| `1 2 3` | Bind window | `[` → `1/2/3` | Enter the nav layer, then activate the window |
| `;` | Toggle CapsLock capitalization | `e` | Edit keymap |
| `f1 / f2 / f3` | Cheat sheet / Preferences / Command Pad | `space` | Ctrl while held, space when tapped |

## 5. UI (native NSH, pure Rust)

The UI is written in **NSH (Native Shell)** as pure Rust: no HTML / CSS / JS and no WebView2. All 12 windows are NSH components
(`crates/ck-ui/src/windows/`) that the engine opens, closes, shows, and hides over WebSocket events (`/qxf/window/action`, `/qxf/locale`, …).

- **Design tokens**: `crates/ck-ui/theme.json` (shadcn `cssVars` format); light and dark palettes use a calm macOS / motty-like scheme:

  ```
  theme   primary #007aff (dark #0a84ff) · radius 10px
          font-sans "Segoe UI, Microsoft YaHei UI, sans-serif" · font-mono "Cascadia Mono, Consolas, Microsoft YaHei UI, monospace"
  light   background #f5f5f7 · card #ffffff · foreground #1d1d1f · border #e5e5ea · sidebar #ececef · text-mute #86868b
  dark    background #1c1c1e · card #2c2c2e · foreground #f5f5f7 · border #3a3a3c · sidebar #161618 · text-mute #8e8e93
  ```

  Visual language: a light gray window background with white rounded cards (14px, hairline border and soft shadow) and
  8px controls; the sidebar has icons and a selected pill, switches are green capsules, segmented controls are white segments
  on a gray track, and icons are inline SVG (`currentColor` follows the text color) rather than font characters. Runtime
  appearance switching uses NSH's `set_color_scheme`; the root component also applies the saved theme at startup so windows
  opened without the Preferences window still start in the right appearance.
- **Window kinds** (NSH `WindowKind`): HUD / Toast / which-key are transparent, taskbar-less, non-activating, click-through `Overlay`s;
  cheat sheet / clipboard history / keyboard map are `Panel`s focused after showing (search is immediately typeable, Escape hides them); cheat sheet / clipboard history /
  keyboard map / edit keymap / About have no system title bar (transparent frameless windows with only the card's inner
  header and close button; drag the header to move); the command pad is a frameless `Popup`
  (Escape closes it, losing focus does not, transparent with rounded-corner window clipping); About is a `Dialog`; preferences / edit keymap / app rules / IPC debug are `Normal`.
- **Fonts**: body text now uses the system UI font `Segoe UI` (with `Microsoft YaHei UI` for CJK) and monospace uses
  `Cascadia Mono`; the two legacy embedded fonts (`quickcaps-funkey`, Source Code Pro) are still compiled and registered as
  fallbacks. Fixed-height controls explicitly declare `flex_row` + `items_center` and text carries an explicit line height,
  because NSH's default `view()` layout is a column (this is what previously made labels stick to the top of controls).
- Developer notes (the NSH 0.12 API, pitfalls, and runtime-verified findings) live in [docs/NSH_API_NOTES.md](docs/NSH_API_NOTES.md).

Window inventory (√ = migrated to NSH):

| Window | Status |
|---|---|
| Preferences (General / Keymap / Advanced / App Rules / About) | √ |
| Cheat sheet `cheat-sheet` | √ |
| Clipboard history `clipboard` | √ |
| Command Pad `command-pad` | √ |
| which-key candidate window | √ |
| Edit keymap `edit-keymap` | √ |
| Keyboard map `keyboard-map`, HUD, Toast, and About window | √ |

## 6. Installer

```powershell
installer\build.ps1          # Release build → package schemes/instructions → makensis
dist\QuickCaps-1.1.0-setup.exe # Artifact (about 5.2 MB)
```

- Per-user installation to `%LOCALAPPDATA%\Programs\QuickCaps`; no UAC prompt
- Components: Start Menu shortcut / Desktop shortcut / Start at Login (unchecked by default for silent `/S` installations)
- No WebView2 bootstrapper is shipped any more (the UI is native); `QuickCapsUI.exe` is about 11.1 MB (release: opt-level=s + LTO + strip)
- Uninstall: removes files + shortcuts + registry entries; asks separately about user data (a silent uninstall keeps it)
- NSIS 3.x is required. `installer\build.ps1` checks `MAKENSIS`, then `makensis.exe` on `PATH`, then the legacy layout at `tools\nsis\Bin\makensis.exe` one level above the repository
- Pushing a `v*` tag triggers the GitHub Actions Release workflow to run tests, build the installer, and publish the installer plus `SHA256SUMS.txt`

## 7. Multiple Schemes

```
%APPDATA%\QuickCaps\keymap.jsonc          default scheme (the one edited in Preferences)
%APPDATA%\QuickCaps\schemes\<name>.jsonc  custom scheme
```

Preferences → Schemes: check a scheme to activate it; multiple schemes can be active at once.
Multiple schemes merge layers by `id`, while `custom_modifiers` and `vars` are overridden key by key.

| Route | Purpose |
|---|---|
| `/qxe/schemes` | List (name / path / layer count / binding count / validity / which are active) |
| `/qxe/schemes/active` | Set the active list and hot-reload |
| `/qxe/schemes/create` | Create (copy the default / blank template) |
| `/qxe/schemes/delete` | Delete |
| `/qxe/schemes/open-dir` | Open the scheme directory |

## 8. License

This project is licensed under the [MIT License](LICENSE). The UI framework [NSH (Native Shell)](https://github.com/longbridge/nsh) is Apache-2.0.
