# 测试公共设施：引擎启停 / IPC / 键盘注入 / 断言 / 配置备份还原
# 由 tests 下的各测试脚本 dot-source，不单独运行。

$ErrorActionPreference = 'Stop'
$script:Root = Split-Path -Parent $PSScriptRoot
$script:EngineExe = Join-Path $script:Root 'target\debug\QuickCaps.exe'
$script:UiExe = Join-Path $script:Root 'target\debug\QuickCapsUI.exe'
$script:DataDir = Join-Path $env:APPDATA 'QuickCaps'
$script:ConfigPath = Join-Path $script:DataDir 'keymap.jsonc'
$script:LogPath = Join-Path $script:DataDir 'logs\quickcaps.log'
$script:CdpPort = 9333

Add-Type -Namespace QuickCapsTest -Name Key -MemberDefinition @'
[DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, System.UIntPtr dwExtraInfo);
'@

function Down([int]$vk) { [QuickCapsTest.Key]::keybd_event([byte]$vk, 0, 0, [UIntPtr]::Zero) }
function Up([int]$vk) { [QuickCapsTest.Key]::keybd_event([byte]$vk, 0, 2, [UIntPtr]::Zero) }

function Chord([int[]]$mods, [int]$vk) {
    foreach ($m in $mods) { Down $m; Start-Sleep -Milliseconds 60 }
    Down $vk; Start-Sleep -Milliseconds 60; Up $vk
    foreach ($m in ($mods | Sort-Object -Descending)) { Up $m }
    Start-Sleep -Milliseconds 200
}

function CapsChord([int]$vk, [int[]]$extraMods = @()) {
    Down 0x14; Start-Sleep -Milliseconds 80
    foreach ($m in $extraMods) { Down $m; Start-Sleep -Milliseconds 60 }
    Down $vk; Start-Sleep -Milliseconds 60; Up $vk
    foreach ($m in ($extraMods | Sort-Object -Descending)) { Up $m }
    Start-Sleep -Milliseconds 60; Up 0x14
    Start-Sleep -Milliseconds 300
}

function Start-TestEngine {
    Get-Process QuickCaps, QuickCapsUI -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 400
    Remove-Item $script:LogPath -ErrorAction SilentlyContinue
    if (-not (Test-Path $script:EngineExe)) { throw "找不到引擎： $($script:EngineExe)，先 cargo build --workspace" }
    $env:LOG_LEVEL = 'debug'
    Start-Process -FilePath $script:EngineExe -WindowStyle Hidden | Out-Null
    Start-Sleep -Seconds 2
    $sock = Get-Content (Join-Path $script:DataDir 'socket.json') -Raw | ConvertFrom-Json
    $script:Base = "http://127.0.0.1:$($sock.socket_server_port)"
    $script:Headers = @{ 'X-Socket-Token' = $sock.socket_server_token }
    $script:SocketInfo = $sock
    return $sock
}

function Stop-TestEngine {
    if ($script:Base) {
        try { Invoke-RestMethod "$script:Base/qxe/app/quit" -Headers $script:Headers -Method Post -Body '{}' | Out-Null } catch {}
    }
    Start-Sleep -Milliseconds 500
    Get-Process QuickCaps, QuickCapsUI -ErrorAction SilentlyContinue | Stop-Process -Force
}

function Get-Ipc([string]$path) {
    Invoke-RestMethod "$script:Base$path" -Headers $script:Headers
}

function Post-Ipc([string]$path, $body = @{}) {
    Invoke-RestMethod "$script:Base$path" -Headers $script:Headers -Method Post `
        -Body ($body | ConvertTo-Json -Compress) -ContentType 'application/json'
}

function Start-TestUI([string]$window, [switch]$WithCdp) {
    if (-not $script:SocketInfo) { throw '先调用 Start-TestEngine' }
    # 引擎可能因动作已经拉起过一个无 CDP 的 UI；先清掉，保证调试端口可用
    Get-Process QuickCapsUI -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 300
    $env:SOCKET_PORT = "$($script:SocketInfo.socket_server_port)"
    $env:SOCKET_TOKEN = $script:SocketInfo.socket_server_token
    $env:APP_DATA_DIR_NAME = $script:DataDir
    $env:CK_WINDOW = $window
    if ($WithCdp) { $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$script:CdpPort" }
    Start-Process -FilePath $script:UiExe | Out-Null
    Start-Sleep -Seconds 4
}

function Cdp([string]$expression, [string]$titleSubstring) {
    node (Join-Path $script:Root 'tools\cdp-eval.js') $expression $titleSubstring |
        ConvertFrom-Json |
        ForEach-Object { $_.result.result.value }
}

function Set-TestClipboard([string]$text) {
    for ($i = 0; $i -lt 6; $i++) {
        Set-Clipboard -Value $text
        Start-Sleep -Milliseconds 150
        $actual = (Get-Clipboard -Raw).TrimEnd("`r", "`n")
        if ($actual -eq $text) { return }
    }
    throw "剪贴板设置失败：期望 [$text]，实际 [$(Get-Clipboard -Raw)]"
}

function Stop-EngineViaIpc {
    try { Post-Ipc '/qxe/app/quit' | Out-Null } catch {}
}

function Backup-Config { Get-Content $script:ConfigPath -Raw }
function Restore-Config([string]$raw) {
    if ($raw) { try { Post-Ipc '/qxe/config/save' @{ raw = $raw } | Out-Null } catch {} }
}
function Read-Log { Get-Content $script:LogPath -ErrorAction SilentlyContinue }
function LogHits([string]$pattern) { @(Read-Log | Select-String $pattern).Count }

function Assert-True([bool]$condition, [string]$message) {
    if (-not $condition) { throw "断言失败: $message" }
}
function Assert-Equal($actual, $expected, [string]$message) {
    if ($actual -ne $expected) { throw "断言失败: $message（期望 [$expected]，实际 [$actual]）" }
}
function Assert-Contains([string]$text, [string]$needle, [string]$message) {
    if ($text -notmatch [regex]::Escape($needle)) { throw "断言失败: $message（找不到 $needle）" }
}

function Write-TestResult([string]$name, [bool]$ok, [string]$detail = '') {
    $tag = if ($ok) { 'PASS' } else { 'FAIL' }
    Write-Host "[$tag] $name $detail"
}
