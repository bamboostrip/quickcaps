# 核心键盘功能：别名键 / 剪贴板历史 / 窗口绑定 / 暂停恢复 / 退出
. (Join-Path $PSScriptRoot 'common.ps1')

Start-TestEngine | Out-Null
try {
    $envInfo = Get-Ipc '/qxe/environment'
    $status = Get-Ipc '/qxe/config/status'
    Assert-True ($null -ne $envInfo.data) 'environment 有响应'
    Assert-Equal $status.data.valid $true '配置状态有效'

    CapsChord 0x48                                  # cx-h
    Set-TestClipboard 'CORE-TEST-COPY'
    CapsChord 0x43                                  # cx-c
    CapsChord 0x31 @(0xA4)                          # cx-alt-1
    Start-Sleep -Milliseconds 500

    $dispatch = LogHits '动作派发'
    $copied = LogHits '已复制到槽位'
    $bound = LogHits '已把 .* 绑定到槽位 1'
    $list = Get-Ipc '/qxe/clipboard/list'
    $hist = @($list.data.items | Where-Object { $_.content -match 'CORE-TEST-COPY' }).Count
    $bindings = (Get-Ipc '/qxe/cx/window-bindings').data

    Assert-True ($dispatch -ge 2) "别名键动作派发（实际 $dispatch）"
    Assert-True ($copied -ge 1) "复制动作（实际 $copied）"
    Assert-True ($hist -ge 1) "剪贴板历史采集（实际 $hist）"
    Assert-True ($bound -ge 1) "窗口绑定记录（实际 $bound）"
    Assert-True ($null -ne $bindings.'1') '槽位 1 有绑定'
    Write-TestResult '别名键 / 剪贴板 / 窗口绑定' $true "dispatch=$dispatch history=$hist"

    $p1 = Post-Ipc '/qxe/utils/toggle-pause'
    $p2 = Post-Ipc '/qxe/utils/toggle-pause'
    Assert-Equal $p1.data.paused $true '暂停生效'
    Assert-Equal $p2.data.paused $false '恢复生效'
    Write-TestResult '暂停 / 恢复' $true

    Stop-EngineViaIpc
    Start-Sleep -Milliseconds 500
    Assert-True ($null -eq (Get-Process QuickCaps -ErrorAction SilentlyContinue)) '退出后进程不存在'
    Write-TestResult '退出并释放修饰键' $true
} finally {
    Stop-TestEngine
}
