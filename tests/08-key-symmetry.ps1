# 按键对称性回归：别名键按住时
#   1) 未绑定的键不能卡在按下状态（曾经的 bug：key-up 被无条件吞掉）
#   2) 时序绑定（tap_hold）抬起要能结算，不能只等超时
. (Join-Path $PSScriptRoot 'common.ps1')

Add-Type -Namespace KeySym -Name N -MemberDefinition @'
[DllImport("user32.dll")] public static extern short GetAsyncKeyState(int vk);
'@

function Is-Down([int]$vk) { (([KeySym.N]::GetAsyncKeyState($vk)) -band 0x8000) -ne 0 }

$original = Get-Content $script:ConfigPath -Raw
$patched = $original -replace '(?m)^(\s*)"bindings": \{', @'
$1"bindings": {
$1  "cx-f9": { "type": "tap_hold", "tap": "move_down", "hold": "move_up", "threshold_ms": 450 },
'@
if ($patched -eq $original) { throw '没能在配置里插入测试绑定' }

Start-TestEngine | Out-Null
try {
    Post-Ipc '/qxe/config/save' @{ raw = $patched } | Out-Null
    Start-Sleep -Milliseconds 600
    $st = Get-Ipc '/qxe/config/status'
    Assert-True ($st.data.valid -eq $true) '改后的配置仍然有效'

    # ── 1. 未绑定键不卡住（caps 按住）──
    $vkF5 = 0x74
    Down 0x14; Start-Sleep -Milliseconds 90
    Down $vkF5; Start-Sleep -Milliseconds 90
    Up $vkF5; Start-Sleep -Milliseconds 90
    Up 0x14; Start-Sleep -Milliseconds 300
    Assert-True (-not (Is-Down $vkF5)) '别名键按住时按未绑定键，抬起后不卡键'
    Write-TestResult '未绑定键不被卡住' $true 'F5'

    # ── 2. tap_hold 轻按（caps 按住，快速按放 F9）→ tap 分支 ──
    $before = LogHits '动作已执行: move_down'
    Down 0x14; Start-Sleep -Milliseconds 80
    Down 0x78; Start-Sleep -Milliseconds 120
    Up 0x78; Start-Sleep -Milliseconds 120
    Up 0x14; Start-Sleep -Milliseconds 600
    Assert-True ((LogHits '动作已执行: move_down') -gt $before) '轻按触发 tap 分支'
    Assert-True (-not (Is-Down 0x78)) 'F9 抬起后不卡键'
    Write-TestResult 'tap_hold 轻按结算' $true 'move_down'

    # ── 3. tap_hold 长按（超过阈值）→ hold 分支 ──
    $beforeHold = LogHits '动作已执行: move_up'
    Down 0x14; Start-Sleep -Milliseconds 80
    Down 0x78; Start-Sleep -Milliseconds 700
    Up 0x78; Start-Sleep -Milliseconds 120
    Up 0x14; Start-Sleep -Milliseconds 400
    Assert-True ((LogHits '动作已执行: move_up') -gt $beforeHold) '长按触发 hold 分支'
    Write-TestResult 'tap_hold 长按结算' $true 'move_up'

    # ── 4. 普通按键（不按 caps）敲 F5 也要能透传 ──
    Down $vkF5; Start-Sleep -Milliseconds 80
    $mid = Is-Down $vkF5
    Up $vkF5; Start-Sleep -Milliseconds 200
    Assert-True $mid 'F5 按下时系统看到按下'
    Assert-True (-not (Is-Down $vkF5)) 'F5 抬起后系统看到抬起'
    Write-TestResult '普通键透传' $true 'F5 down/up'
} finally {
    try { Post-Ipc '/qxe/config/save' @{ raw = $original } | Out-Null } catch {}
    Start-Sleep -Milliseconds 300
    Get-Process QuickCaps, QuickCapsUI -ErrorAction SilentlyContinue | Stop-Process -Force
}

