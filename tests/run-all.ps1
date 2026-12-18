# 一键跑全套测试：Rust 单测 + 运行时功能测试 + UI 测试
param([switch]$NoBuild)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    if (-not $NoBuild) {
        Write-Host '=== 构建 debug 产物 ==='
        cargo build --workspace
        if ($LASTEXITCODE -ne 0) { throw '构建失败' }
    }

    $tests = @(
        '01-unit.ps1',
        '02-core.ps1',
        '03-recording.ps1',
        '04-clipboard-alt.ps1',
        '05-config.ps1',
        '06-ui.ps1',
        '07-tray-ipc.ps1',
        '08-key-symmetry.ps1',
        '09-clipboard-robust.ps1',
        '11-clipboard-transaction.ps1'
    )

    $failed = @()
    foreach ($t in $tests) {
        Write-Host "`n========== $t =========="
        & pwsh -NoProfile -File (Join-Path $PSScriptRoot $t)
        if ($LASTEXITCODE -ne 0) { $failed += $t }
        Get-Process QuickCaps, QuickCapsUI -ErrorAction SilentlyContinue | Stop-Process -Force
    }

    Write-Host "`n========== 汇总 =========="
    if ($failed.Count) {
        Write-Host "失败: $($failed -join ', ')"
        exit 1
    }
    Write-Host "全部 $($tests.Count) 项测试通过"
} finally {
    Pop-Location
}
