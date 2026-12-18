# 热键录制：IPC 路径 + 真实 UI 路径 + 写入配置后按键生效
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

    # --- 3. 真实 UI 路径（CDP 点击按钮）---
    Start-TestUI 'edit-keymap' -WithCdp
    Cdp "document.querySelector('#start').click(); 'started'" 'edit-keymap' | Out-Null
    Start-Sleep -Milliseconds 300
    Chord @(0x11, 0x10) 0x42                      # Ctrl+Shift+B
    Start-Sleep -Milliseconds 300
    $shown = Cdp "document.querySelector('#keys').textContent" 'edit-keymap'
    Assert-Equal $shown 'ctrl-shift-b' 'UI 实时显示录制结果'
    Write-TestResult 'UI 录制实时显示' $true "=> $shown"

    Cdp "document.querySelector('#stop').click(); document.querySelector('#seq').value='down*2'; document.querySelector('#apply').click(); 'applied'" 'edit-keymap' | Out-Null
    Start-Sleep -Seconds 1
    Assert-Contains (Get-Content $script:ConfigPath -Raw) 'ctrl-shift-b' 'UI 写入配置'
    Chord @(0x11, 0x10) 0x42
    Start-Sleep -Milliseconds 500
    Assert-True ((LogHits '动作派发: send_key_sequence') -ge 1) 'UI 写入的绑定生效'
    Write-TestResult 'UI 写入配置并生效' $true
} finally {
    Restore-Config $original
    Stop-TestEngine
}
