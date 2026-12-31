# 测试公共设施：引擎启停 / IPC / 键盘注入 / NSH 界面窗口与日志断言 / 配置备份还原
# 由 tests 下的各测试脚本 dot-source，不单独运行。
# 界面是 NSH 纯 Rust 程序，没有 web view：不能再像 Tauri 时代那样用 CDP 查 DOM；
# 界面层只能看三样东西——窗口（EnumWindows：标题 / 可见 / 位置大小）、%APPDATA%\QuickCaps\logs\ui.log、
# 前台窗口有没有被抢。按钮点击、输入框之类的 DOM 级检查由 cargo test 里的 nsh_testing headless 测试覆盖。

$ErrorActionPreference = 'Stop'
$script:Root = Split-Path -Parent $PSScriptRoot
$script:EngineExe = Join-Path $script:Root 'target\debug\QuickCaps.exe'
$script:UiExe = Join-Path $script:Root 'target\debug\QuickCapsUI.exe'
$script:DataDir = Join-Path $env:APPDATA 'QuickCaps'
$script:ConfigPath = Join-Path $script:DataDir 'keymap.jsonc'
$script:LogPath = Join-Path $script:DataDir 'logs\quickcaps.log'
$script:UiLogPath = Join-Path $script:DataDir 'logs\ui.log'

Add-Type -Namespace QuickCapsTest -Name Key -MemberDefinition @'
[DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, System.UIntPtr dwExtraInfo);
'@

# NSH 界面的顶层窗口（宿主窗口标题是 QuickCaps 且不可见，Windows() 里已滤掉）与前台窗口句柄。
if (-not ('QuickCapsTest.Win' -as [type])) {
Add-Type -Namespace QuickCapsTest -Name Win -MemberDefinition @'
public delegate bool EnumProc(IntPtr h, IntPtr l);
[DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);
[StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
public class Info { public long Handle; public string Title; public string Class; public bool Visible; public int X, Y, Width, Height; }
public static System.Collections.Generic.List<Info> Windows(uint pid) {
    var list = new System.Collections.Generic.List<Info>();
    EnumWindows((h, l) => {
        uint p; GetWindowThreadProcessId(h, out p);
        if (p != pid) return true;
        var t = new System.Text.StringBuilder(256); GetWindowText(h, t, 256);
        var c = new System.Text.StringBuilder(256); GetClassName(h, c, 256);
        RECT r; GetWindowRect(h, out r);
        bool visible = IsWindowVisible(h);
        if (!visible || t.ToString() == "QuickCaps") return true;
        list.Add(new Info { Handle = h.ToInt64(), Title = t.ToString(), Class = c.ToString(), Visible = visible, X = r.L, Y = r.T, Width = r.R - r.L, Height = r.B - r.T });
        return true;
    }, IntPtr.Zero);
    return list;
}
'@
}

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

function Start-TestUI([string]$window) {
    if (-not $script:SocketInfo) { throw '先调用 Start-TestEngine' }
    # 引擎可能因动作已经拉起过一个界面；先清掉，保证这次开的就是我们要的窗口
    Get-Process QuickCapsUI -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 300
    $env:SOCKET_PORT = "$($script:SocketInfo.socket_server_port)"
    $env:SOCKET_TOKEN = $script:SocketInfo.socket_server_token
    $env:APP_DATA_DIR_NAME = $script:DataDir
    $env:CK_WINDOW = $window
    # 记下 ui.log 现在的行数：Assert-UiLog 只看这次启动之后写的
    $script:UiLogLines = @(Get-Content $script:UiLogPath -ErrorAction SilentlyContinue).Count
    $p = Start-Process -FilePath $script:UiExe -PassThru
    Start-Sleep -Seconds 4
    return $p
}

function Stop-TestUI($process) {
    # 只结束本测试自己拉起的界面进程（按 PID）
    if ($process -and -not $process.HasExited) { Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue }
}

function Get-UiWindows($process) {
    # 界面进程当前可见的顶层窗口（标题 / 类名 / 位置大小；NSH 的窗口类名都是 NshWindow）
    $id = if ($process -is [int]) { $process } else { $process.Id }
    [QuickCapsTest.Win]::Windows([uint32]$id)
}

function Get-ForegroundWindow { [QuickCapsTest.Win]::GetForegroundWindow() }

function Assert-UiWindow {
    param([string]$Title, [double]$MinWidth = 0, [double]$MinHeight = 0, $Process, [int]$TimeoutSeconds = 10)
    # 等界面开出标题为 $Title 的窗口（Start-TestUI 已经等了 4 秒，这里再给引擎慢的情况留余量）。
    # Width / Height 是 GetWindowRect 的外框尺寸：有边框的窗口比内容尺寸大一圈，所以只断言「不小于」
    # src/windows/mod.rs 里的内容尺寸；无边框的浮层（hud / toast / which-key）外框 = 内容。
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    do {
        $wins = @(Get-UiWindows $Process | Where-Object { $_.Title -eq $Title })
        if ($wins.Count -ge 1) { break }
        Start-Sleep -Milliseconds 200
    } while ((Get-Date) -lt $deadline)
    Assert-True ($wins.Count -ge 1) "界面出现标题为「$Title」的窗口"
    $w = $wins[0]
    Assert-True ($w.Width -ge $MinWidth) "窗口「$Title」宽度 $($w.Width) ≥ $MinWidth"
    Assert-True ($w.Height -ge $MinHeight) "窗口「$Title」高度 $($w.Height) ≥ $MinHeight"
    return $w
}

function Assert-UiLog {
    param([string]$Pattern, [string]$Message = '')
    # ui.log 里、本次 Start-TestUI 之后写的行，要有匹配 $Pattern 的（正则）
    $all = @(Get-Content $script:UiLogPath -ErrorAction SilentlyContinue)
    $new = @($all | Select-Object -Skip ([int]$script:UiLogLines))
    $hit = @($new | Select-String -Pattern $Pattern)
    $why = if ($Message) { "（$Message）" } else { '' }
    Assert-True ($hit.Count -ge 1) "界面日志包含 /$Pattern/$why，本次启动后的日志：`n$($new -join "`n")"
    return $hit
}

function Test-ForegroundUnchanged {
    param([scriptblock]$Body, [string]$Message = '界面没有抢前台窗口')
    # 跑 $Body（通常是 Start-TestUI 'hud'）前后前台窗口句柄相同。浮层（hud / toast / which-key）是
    # WS_EX_NOACTIVATE 的 Overlay，速查表 / 剪贴板历史 / 键盘图是 activate:false 的 Panel，都不该抢焦点。
    $before = Get-ForegroundWindow
    $result = & $Body
    $after = Get-ForegroundWindow
    Assert-True ($before -eq $after) "$Message（前台 $before → $after）"
    return $result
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
