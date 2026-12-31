# 纯 Rust 单测：配置/键位 DSL/动作语义，不需要启动引擎
. (Join-Path $PSScriptRoot 'common.ps1')

Push-Location $script:Root
try {
    Write-Host '=== cargo test --workspace ==='
    cargo test --workspace
    if ($LASTEXITCODE -ne 0) { throw 'cargo test 失败' }
Write-TestResult 'Rust 单测' $true '157 tests（ck-core 39 + ck-engine 23 + ck-ui 95）'
} finally {
    Pop-Location
}
