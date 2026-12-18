# 配置与 IPC：token 鉴权 / 坏配置不覆盖 / 写入热重载 / 精简后路由关闭
. (Join-Path $PSScriptRoot 'common.ps1')

$original = Backup-Config
Start-TestEngine | Out-Null
try {
    # 1. 无 token 被拒绝
    $unauthorized = $false
    try { Invoke-RestMethod "$script:Base/qxe/environment" -Method Get | Out-Null }
    catch { $unauthorized = ($_.Exception.Response.StatusCode.value__ -eq 401) }
    Assert-True $unauthorized '无 token 返回 401'
    Write-TestResult 'IPC token 鉴权' $true

    # 2. 坏配置写盘但不覆盖当前可用配置
    $bad = Post-Ipc '/qxe/config/save' @{ raw = '{ "layers": [ this is broken' }
    Assert-Equal $bad.data.ok $false '坏配置 ok=false'
    # status 读的是磁盘原文（此时必然 invalid），要看引擎仍在用的内存配置
    $effective = Get-Ipc '/qxe/config'
    Assert-True (@($effective.data.config.layers).Count -ge 1) '坏配置后仍使用上一份可用配置'
    Write-TestResult '坏配置容错' $true "errors=$(@($bad.data.errors).Count)"

    # 3. 好配置写盘 + 热重载
    Restore-Config $original
    Start-Sleep -Milliseconds 600
    $good = Post-Ipc '/qxe/config/save' @{ raw = $original }
    Assert-Equal $good.data.ok $true '合法配置热重载成功'
    Write-TestResult '配置保存与热重载' $true

    # 4. append-item 写入
    Post-Ipc '/qxe/config/append-item' @{
        layer = 'QuickCaps 1.0 (Windows)'
        keys = 'ctrl-alt-t'
        action = 'noop'
    } | Out-Null
    Assert-Contains (Get-Content $script:ConfigPath -Raw) 'ctrl-alt-t' 'append-item 写入'
    Write-TestResult '键位追加写入' $true
    Restore-Config $original
    Start-Sleep -Milliseconds 600

    # 5. 精简掉的路由确实不存在
    $removed = Get-Ipc '/qxe/request-logs'
    Assert-Equal $removed.status 'NotFound' '已删除的 request-logs 路由返回 NotFound'
    $envInfo = Get-Ipc '/qxe/environment'
    Assert-True ($null -ne $envInfo.data.paused) 'environment 含 paused 字段（暂停按钮依赖）'
    Write-TestResult '精简路由与环境字段' $true

    # 6. 开机自启开关必须真的落到注册表（曾经只改内存里的布尔值，开机不生效）
    $runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
    $prevAutoStart = (Get-Ipc '/qxe/user-settings').data.general.is_start_at_login
    try {
        Post-Ipc '/qxe/user-settings/set' @{ general = @{ is_start_at_login = $true } } | Out-Null
        $on = (Get-ItemProperty $runKey -Name QuickCaps -ErrorAction SilentlyContinue).QuickCaps
        Assert-True (-not [string]::IsNullOrWhiteSpace($on)) '开启后 Run 键有值'
        Assert-True ($on -like '*QuickCaps.exe*') 'Run 键指向 QuickCaps.exe'
        Assert-True ((Get-Ipc '/qxe/user-settings').data.general.is_start_at_login) '读回设置与注册表一致'

        Post-Ipc '/qxe/user-settings/set' @{ general = @{ is_start_at_login = $false } } | Out-Null
        $off = (Get-ItemProperty $runKey -Name QuickCaps -ErrorAction SilentlyContinue).QuickCaps
        Assert-True ([string]::IsNullOrWhiteSpace($off)) '关闭后 Run 键被删除'
        Assert-True (-not (Get-Ipc '/qxe/user-settings').data.general.is_start_at_login) '关闭后读回为 false'
        Write-TestResult '开机自启写注册表' $true
    } finally {
        # 走引擎接口还原，注册表与设置一起回到测试前的状态
        Post-Ipc '/qxe/user-settings/set' @{ general = @{ is_start_at_login = $prevAutoStart } } | Out-Null
    }
} finally {
    Restore-Config $original
    Stop-TestEngine
}
