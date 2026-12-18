# UI：偏好设置渲染 / 精简后侧栏 / 暂停退出按钮 / 主题切换
. (Join-Path $PSScriptRoot 'common.ps1')

Start-TestEngine | Out-Null
try {
    Start-TestUI 'preferences' -WithCdp
    $nav = Cdp "document.querySelector('.menu').innerText" 'preferences'
    foreach ($item in @('通用', '键位', '方案', '高级', '应用规则', '关于')) {
        Assert-Contains $nav $item "侧栏包含 $item"
    }
    foreach ($removed in @('更新日志', '诊断', '请求日志', 'IPC 调试器', '使用文档')) {
        Assert-True ($nav -notmatch [regex]::Escape($removed)) "侧栏不应有 $removed"
    }
    $size = Cdp "document.getElementById('app').innerHTML.length" 'preferences'
    Assert-True ($size -gt 1000) "主界面已渲染（长度 $size）"
    Write-TestResult 'UI 渲染与侧栏精简' $true "html=$size"

    $hasPause = Cdp "!!document.querySelector('#toggle_pause')" 'preferences'
    $hasQuit = Cdp "!!document.querySelector('#quit_engine')" 'preferences'
    Assert-Equal $hasPause $true '暂停按钮存在'
    Assert-Equal $hasQuit $true '退出按钮存在'
    Write-TestResult '暂停/退出入口' $true

    Cdp "document.querySelector('#toggle_pause').click(); 'clicked'" 'preferences' | Out-Null
    Start-Sleep -Milliseconds 500
    Assert-Equal (Get-Ipc '/qxe/environment').data.paused $true 'UI 点击后暂停'
    Cdp "document.querySelector('#toggle_pause').click(); 'clicked'" 'preferences' | Out-Null
    Start-Sleep -Milliseconds 500
    Assert-Equal (Get-Ipc '/qxe/environment').data.paused $false 'UI 点击后恢复'
    Write-TestResult 'UI 暂停/恢复按钮生效' $true

    # 第二个主题按钮是"浅色"，避免引号在 CDP 表达式里被 PowerShell 吃掉
    Cdp "document.querySelectorAll('[data-theme-pick]')[1].click(); 'clicked'" 'preferences' | Out-Null
    Start-Sleep -Milliseconds 300
    $theme = Cdp "document.documentElement.dataset.theme" 'preferences'
    $stored = Cdp "localStorage.getItem('cx-theme')" 'preferences'
    Assert-Equal $theme 'light' '主题切换为浅色'
    Assert-Equal $stored 'light' '主题写入 localStorage'
    Cdp "localStorage.setItem('cx-theme','system'); document.querySelectorAll('[data-theme-pick]')[0].click(); 'restored'" 'preferences' | Out-Null
    Write-TestResult '主题切换持久化' $true

    # 高级页：IPC 调试入口（侧栏保持精简，不进侧栏）
    Cdp "document.querySelector('.menu-list a[data-tab=\`"advanced\`"]').click(); 'ok'" 'preferences' | Out-Null
    Start-Sleep -Milliseconds 400
    $hasIpc = Cdp "!!document.querySelector('#ipc-open')" 'preferences'
    Assert-Equal $hasIpc $true '高级页有「打开 IPC 调试」按钮'
    Cdp "document.querySelector('#ipc-open').click(); 'clicked'" 'preferences' | Out-Null
    Start-Sleep -Milliseconds 1500
    $wins = Cdp "window.__TAURI__.core.invoke('list_windows')" 'preferences'
    $ipcWin = @($wins | Where-Object { $_.label -eq 'ipc-debug' -and $_.visible })
    Assert-True ($ipcWin.Count -ge 1) "点了按钮真的开出 ipc-debug 窗口（窗口数 $(@($wins).Count)）"
    Write-TestResult 'IPC 调试入口' $true '高级 → 调试 → 打开 IPC 调试（窗口已弹出）'
} finally {
    Stop-TestEngine
}
