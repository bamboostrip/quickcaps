# 热键录制：IPC 路径 + 录制结果写入配置后按键生效
. (Join-Path $PSScriptRoot 'common.ps1')

$original = Backup-Config
Start-TestEngine | Out-Null
try {
    # --- 1. IPC 录制 ---
    Post-Ipc '/qxe/keyset/recording-start' | Out-Null
    Start-Sleep -Milliseconds 200
    Chord @(0x11, 0x10) 0x41                      # Ctrl+Shift+A
    $r = Post-Ipc '/qxe/keyset/recording-stop'
    Assert-Equal $r.data.keys 'ctrl-shift-a' '普通组合键录制'
    Write-TestResult '录制 Ctrl+Shift+A' $true "=> $($r.data.keys)"

    Post-Ipc '/qxe/keyset/recording-start' | Out-Null
    Start-Sleep -Milliseconds 200
    CapsChord 0x48                                # CapsLock+H
    $r = Post-Ipc '/qxe/keyset/recording-stop'
    Assert-Equal $r.data.keys 'cx-h' 'CapsLock 别名录制'
    Write-TestResult '录制 CapsLock+H' $true "=> $($r.data.keys)"

    # --- 2. 录制结果写入配置、热重载、按键生效 ---
    Post-Ipc '/qxe/config/append-item' @{
        layer = 'QuickCaps 1.0 (Windows)'
        keys = 'ctrl-shift-a'
        action = 'down*2'
    } | Out-Null
    Start-Sleep -Milliseconds 800
    Assert-Contains (Get-Content $script:ConfigPath -Raw) 'ctrl-shift-a' '配置写入'
    Chord @(0x11, 0x10) 0x41
    Start-Sleep -Milliseconds 400
    Assert-True ((LogHits '动作派发: send_key_sequence') -ge 1) '录制出的组合键触发绑定'
    Write-TestResult '录制 → 写入 → 热重载 → 按键生效' $true

    Restore-Config $original
    Start-Sleep -Milliseconds 800

    # --- 3. 「真实 UI 路径」已去掉 ---
    # Tauri 时代这里用 CDP 点编辑键位窗口的 开始 / 停止 / 写入 按钮来录制；界面换成 NSH 纯 Rust 后没有
    # web view，点不了 DOM。录制本身走引擎的全局键盘钩子（上面的 IPC 路径已用注入的按键验证），
    # 编辑键位窗口的录制按钮接线由 cargo test 覆盖（crates/ck-ui/src/windows/edit_keymap.rs），
    # 窗口能开由 06-ui.ps1 验证。
} finally {
    Restore-Config $original
    Stop-TestEngine
}
