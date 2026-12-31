> Language: [中文](README.md) | English

# QuickCaps Test Suite

Validation is split across three layers: pure Rust unit tests → runtime feature tests → UI window tests. Every runtime test **backs up and restores** `%APPDATA%\QuickCaps\keymap.jsonc`, exits the engine when finished, and leaves no test pollution behind. The UI is a native NSH (pure Rust) program (`QuickCapsUI.exe`) with no web view, so DOM-level checks such as button clicks and text fields are impossible here and are covered by the nsh_testing headless tests under `cargo test` (`crates/ck-ui/src/windows/**`); the scripts only look at windows (EnumWindows), `logs\ui.log`, and whether the foreground window was stolen.

## Run the Full Suite

```powershell
git clone https://github.com/bamboostrip/quickcaps.git
cd quickcaps
.\tests\run-all.ps1            # Build first, then run 01–09 and 11 in order
.\tests\run-all.ps1 -NoBuild   # Skip the build when debug artifacts already exist
```

Individual tests can also be run on their own:

```powershell
pwsh -NoProfile -File .\tests\03-recording.ps1
```

## Test Inventory

| Script | Layer | Verification | Acceptance Basis |
|---|---|---|---|
| `01-unit.ps1` | Rust unit tests (173 tests: ck-core 39 + ck-engine 26 + ck-ui 108) | `cargo test --workspace`: configuration/keymap/action semantics + clipboard multi-format snapshot encoding/decoding, DIB/HDROP/HBITMAP conversion, format restorability checks, third-party rewrite detection, history snapshot deduplication and fallback, and more | Default template `quickcaps_1.0.windows.jsonc`, showcase template, and config/action error-code constants |
| `02-core.ps1` | Runtime | CapsLock alias key, cx-c copying into clipboard history, cx-alt-1 window binding, pause/resume, and quit | The default 78 bindings and tray pause behavior |
| `03-recording.ps1` | Runtime | Record Ctrl+Shift+A, record CapsLock+H → `cx-h`, write the recorded result to the config and hot-reload it so the key takes effect (the Edit Keymap window's buttons are covered by cargo tests) | `/qxe/keyset/recording-*` routes and the `/qxf/keyset/recording` event |
| `04-clipboard-alt.ps1` | Runtime | CapsLock+Alt+C/V does not paste Alt, cx-alt-c/v targets slot 2, and the system clipboard retains its original value after pasting | `release/restore modifiers` chain + clipboard transaction restore |
| `05-config.ps1` | Runtime | Token authentication, bad config does not overwrite, valid config hot-reloads, append-item, streamlined routes return NotFound, and the `paused` field in `environment` | `/qxe/config/*` contract and token/origin validation |
| `06-ui.ps1` | UI | Opens all 12 windows one by one: correct zh-CN title, frame size not smaller than the content size in `src/windows/mod.rs`, `ui.log` contains "窗口已创建" and "已连接到引擎", and overlays plus `activate:false` panels leave the foreground alone | The registry in `crates/ck-ui/src/windows/mod.rs` (`WINDOWS` / `window_title`) |
| `07-tray-ipc.ps1` | Runtime + UI | Tray right-click opens the native menu (class `#32768`), menu item count, selecting "Open Preferences" really dispatches, `/qxe/debug/socket-sessions` and `/qxe/debug/ipc-log` have traffic, and the IPC Debug window opens while the engine logs the UI's WS `/qxe/environment` request | `crates/ck-engine/src/shell.rs`, `/qxe/debug/socket-sessions`, `/qxe/debug/ipc-log` |
| `08-key-symmetry.ps1` | Runtime | Holding the alias modifier and pressing an unbound key does not stick the key, `tap_hold` tap/hold settles correctly under the alias modifier, and ordinary keys pass through | `KeyboardEngine` tap/hold settlement and `on_miss: pass_to_os` semantics |
| `09-clipboard-robust.ps1` | Runtime | A real CF_DIB image enters history, the thumbnail follows settings (320×200) instead of hardcoded 160×120, deleting an entry also deletes its image file, the original system clipboard is restored after a history paste, and the tray does not hang when the clipboard owner is stuck | Format snapshots + image thumbnails; Win32 deferred rendering (`WM_RENDERFORMAT`) behavior |
| `11-clipboard-transaction.ps1` | Runtime | Under an independent APPDATA, verify copy/cut/paste/plain-text paste/history click: the foreground window receives the content; the original system clipboard's Unicode+ANSI+DIB+registered formats are restored byte-for-byte; a concurrent third-party copy is preserved and not polluted by echoes; history has no echo and later external copies are collected normally | `clipboard::transact`, `sysclip` multi-format snapshots, and background collection sequence-number deduplication |

## Prerequisites

- Windows 10 1809+ / Windows 11 x64 with Rust 1.97+ (the MSRV of NSH 0.12); no Node and no WebView2 needed.
- First run `cargo build --workspace` to generate `target\debug\QuickCaps.exe` and `QuickCapsUI.exe`; `run-all.ps1` builds by default.

## Notes

- Tests inject real keyboard events, so do not use the keyboard or mouse while they are running.
- Every script first runs `Stop-Process` to clear leftover QuickCaps processes; the engine is also exited when tests finish.
- The `finally` block in `03-recording.ps1` restores the config, so recorded test bindings are never left in the user's config even if the test fails midway.
- `Set-TestClipboard` in `common.ps1` retries and verifies clipboard content, avoiding false failures when `Set-Clipboard` occasionally has no effect in consecutive tests.
- Exiting the engine goes through `Stop-EngineViaIpc`, which swallows the error raised when the server actively closes the connection so the test script does not report a false failure.
