# 第十轮回归：cx-backspace 删整行的键序列时序
# 背景：默认 key sequence 是 `end shift-home backspace`。
#       早期每个 chord 之间只有 1~2ms，且每个 chord 各自
#       release/restore 一遍物理修饰键 —— Electron/Chromium 类程序会
#       把紧挨着的按键合并处理，Shift 状态也会在序列中间抖动，
#       表现为「cx+backspace 经常删不掉整行」。
# 本脚本在真实 Notepad 里反复按 CapsLock+Backspace，断言整行被清空。
. (Join-Path $PSScriptRoot 'common.ps1')

Add-Type -AssemblyName System.Windows.Forms
Add-Type -Namespace QuickCapsTest -Name Win -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(System.IntPtr hWnd);
[DllImport("user32.dll")] public static extern System.IntPtr GetForegroundWindow();
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(System.IntPtr hWnd, System.Text.StringBuilder text, int count);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(System.IntPtr hWnd, out uint pid);
[DllImport("user32.dll")] public static extern bool AttachThreadInput(uint idAttach, uint idAttachTo, bool fAttach);
[DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
'@

function Focus-Notepad($proc) {
    $wshell = New-Object -ComObject WScript.Shell
    $wshell.AppActivate($proc.Id) | Out-Null
    Start-Sleep -Milliseconds 300
    # AppActivate 偶尔会被系统的前台锁挡掉，补一次 AttachThreadInput
    $fg = [QuickCapsTest.Win]::GetForegroundWindow()
    [uint32]$fgPid = 0
    [QuickCapsTest.Win]::GetWindowThreadProcessId($fg, [ref]$fgPid) | Out-Null
    if ($fgPid -ne $proc.Id) {
        $myTid = [QuickCapsTest.Win]::GetCurrentThreadId()
        $fgTid = [QuickCapsTest.Win]::GetWindowThreadProcessId($fg, [ref]$fgPid)
        [QuickCapsTest.Win]::AttachThreadInput($myTid, $fgTid, $true) | Out-Null
        [QuickCapsTest.Win]::SetForegroundWindow($proc.MainWindowHandle) | Out-Null
        [QuickCapsTest.Win]::AttachThreadInput($myTid, $fgTid, $false) | Out-Null
        Start-Sleep -Milliseconds 300
    }
    $sb = New-Object System.Text.StringBuilder 256
    [QuickCapsTest.Win]::GetWindowText([QuickCapsTest.Win]::GetForegroundWindow(), $sb, 256) | Out-Null
    Write-Host "  前台窗口: $($sb.ToString())"
}

function Clear-ClipboardText {
    [System.Windows.Forms.Clipboard]::Clear()
    Start-Sleep -Milliseconds 60
}

function Paste([string]$text) {
    Set-TestClipboard $text
    Chord @(0x11) 0x56          # Ctrl+V
    Start-Sleep -Milliseconds 120
}

function Copy-All {
    Chord @(0x11) 0x41          # Ctrl+A
    Start-Sleep -Milliseconds 80
    Chord @(0x11) 0x43          # Ctrl+C
    Start-Sleep -Milliseconds 120
    return (Get-Clipboard -Raw)
}

$backup = $null
Start-TestEngine | Out-Null
try {
    $backup = Backup-Config

    Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Process notepad | Out-Null
    Start-Sleep -Milliseconds 1800
    $np = Get-Process notepad -ErrorAction SilentlyContinue |
        Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
    if (-not $np) { throw 'Notepad 没起来' }
    Focus-Notepad $np
    # 沙箱 / 远程会话里 Windows 前台锁会让 SetForegroundWindow 静默失败，
    # 此时注入的按键全落到别处，测试没有意义，直接跳过而不是误报失败。
    [uint32]$fgPid = 0
    [QuickCapsTest.Win]::GetWindowThreadProcessId([QuickCapsTest.Win]::GetForegroundWindow(), [ref]$fgPid) | Out-Null
    if ($fgPid -ne $np.Id) {
        Write-TestResult 'cx-backspace 整行删除（需真实桌面）' $true 'SKIP: 无法把 Notepad 提到前台'
        return
    }

    $pass = 0
    $rounds = 6
    for ($i = 1; $i -le $rounds; $i++) {
        Focus-Notepad $np
        Clear-ClipboardText
        Paste 'AAA-BBB-CCC'

        # 把光标挪到行中间：Home 然后右移 5 个字符
        Down 0x24; Up 0x24
        for ($j = 0; $j -lt 5; $j++) { Down 0x27; Up 0x27 }
        Start-Sleep -Milliseconds 100

        # 真正被测的操作：按住 CapsLock + Backspace
        CapsChord 0x08

        $left = (Copy-All).Trim([char]13, [char]10)
        if ([string]::IsNullOrEmpty($left)) {
            $pass++
        } else {
            Write-Host "  第 $i 轮残留内容: [$left]"
        }
    }

    $ok = ($pass -eq $rounds)
    Write-TestResult 'cx-backspace 整行删除（6 轮）' $ok "$pass/$rounds"
    if (-not $ok) { throw 'cx-backspace 仍然会漏删' }

    # 顺带确认动作确实走了 cx-backspace 绑定，而不是普通 backspace 透传
    $hits = LogHits '动作派发 SendInput'
    Assert-True ($hits -ge $rounds) "日志里至少 $rounds 条 SendInput 派发（实际 $hits）"
}
finally {
    if ($backup) { Restore-Config $backup }
    Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
    Stop-TestEngine
}
