# 纯 Rust 单测：配置/键位 DSL/动作语义，不需要启动引擎
. (Join-Path $PSScriptRoot 'common.ps1')

Push-Location $script:Root
try {
    Write-Host '=== cargo test --workspace ==='
    cargo test --workspace
    if ($LASTEXITCODE -ne 0) { throw 'cargo test 失败' }
Write-TestResult 'Rust 单测' $true '62 tests'
} finally {
    Pop-Location
}
