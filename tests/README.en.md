> Language: [中文](README.md) | English

# QuickCaps Test Suite

Validation is split across three layers: pure Rust unit tests → runtime feature tests → UI/frontend tests. Every runtime test **backs up and restores** `%APPDATA%\QuickCaps\keymap.jsonc`, exits the engine when finished, and leaves no test pollution behind.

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
| `01-unit.ps1` | Rust unit tests (62 tests) | `cargo test --workspace`: configuration/keymap/action semantics + clipboard multi-format snapshot encoding/decoding, DIB/HDROP/HBITMAP conversion, format restorability checks, third-party rewrite detection, history snapshot deduplication and fallback, and more | Default template `quickcaps_1.0.windows.jsonc`, showcase template, and config/action error-code constants |
| `02-core.ps1` | Runtime | CapsLock alias key, cx-c copying into clipboard history, cx-alt-1 window binding, pause/resume, and quit | The default 78 bindings and tray pause behavior |
| `03-recording.ps1` | Runtime + UI | Record Ctrl+Shift+A, record CapsLock+H → `cx-h`, write the recorded result to the config and hot-reload it so the key takes effect; CDP clicks the real UI's start/stop/write buttons | `/qxe/keyset/recording-*` routes and the `/qxf/keyset/recording` event |
| `04-clipboard-alt.ps1` | Runtime | CapsLock+Alt+C/V does not paste Alt, cx-alt-c/v targets slot 2, and the system clipboard retains its original value after pasting | `release/restore modifiers` chain + clipboard transaction restore |
| `05-config.ps1` | Runtime | Token authentication, bad config does not overwrite, valid config hot-reloads, append-item, streamlined routes return NotFound, and the `paused` field in `environment` | `/qxe/config/*` contract and token/origin validation |
| `06-ui.ps1` | UI | Preferences rendering, streamlined sidebar, pause/quit buttons actually work, theme switch written to `localStorage`, and the IPC Debug entry on the Advanced page | Settings page CSS tokens and streamlined requirements |
| `07-tray-ipc.ps1` | Runtime + UI | Tray right-click opens the native menu (class `#32768`), menu item count, selecting "Open Preferences" really dispatches, `/qxe/debug/socket-sessions` and `/qxe/debug/ipc-log` have traffic, and the IPC Debug window manually sends a request and echoes it back | `crates/ck-engine/src/shell.rs`, `/qxe/debug/socket-sessions`, and the IPC Debug `ipc_rows` / `ipc_events` / `ipc_sessions` views |
| `08-key-symmetry.ps1` | Runtime | Holding the alias modifier and pressing an unbound key does not stick the key, `tap_hold` tap/hold settles correctly under the alias modifier, and ordinary keys pass through | `KeyboardEngine` tap/hold settlement and `on_miss: pass_to_os` semantics |
| `09-clipboard-robust.ps1` | Runtime | A real CF_DIB image enters history, the thumbnail follows settings (320×200) instead of hardcoded 160×120, deleting an entry also deletes its image file, the original system clipboard is restored after a history paste, and the tray does not hang when the clipboard owner is stuck | Format snapshots + image thumbnails; Win32 deferred rendering (`WM_RENDERFORMAT`) behavior |
| `11-clipboard-transaction.ps1` | Runtime | Under an independent APPDATA, verify copy/cut/paste/plain-text paste/history click: the foreground window receives the content; the original system clipboard's Unicode+ANSI+DIB+registered formats are restored byte-for-byte; a concurrent third-party copy is preserved and not polluted by echoes; history has no echo and later external copies are collected normally | `clipboard::transact`, `sysclip` multi-format snapshots, and background collection sequence-number deduplication |

## Prerequisites

- Windows + Rust 1.77+, Node (only for UI tests that use CDP), and WebView2.
- First run `cargo build --workspace` to generate `target\debug\QuickCaps.exe` and `QuickCapsUI.exe`; `run-all.ps1` builds by default.
- UI tests use port 9333 for WebView2 CDP; if it is occupied, change `$script:CdpPort` in `common.ps1`.

## Notes

- Tests inject real keyboard events, so do not use the keyboard or mouse while they are running.
- Every script first runs `Stop-Process` to clear leftover QuickCaps processes; the engine is also exited when tests finish.
- The `finally` block in `03-recording.ps1` restores the config, so recorded test bindings are never left in the user's config even if the test fails midway.
- `Set-TestClipboard` in `common.ps1` retries and verifies clipboard content, avoiding false failures when `Set-Clipboard` occasionally has no effect in consecutive tests.
- Exiting the engine goes through `Stop-EngineViaIpc`, which swallows the error raised when the server actively closes the connection so the test script does not report a false failure.
