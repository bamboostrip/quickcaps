# 回归：CapsLock+Alt+C/V 后 Alt 不残留，且命中槽位 2
. (Join-Path $PSScriptRoot 'common.ps1')

Start-TestEngine | Out-Null
try {
    Set-TestClipboard 'ALT-TEST-SLOT2'
    CapsChord 0x43 @(0xA4)                       # cx-alt-c
    Set-TestClipboard 'OTHER-TEXT'
    CapsChord 0x56 @(0xA4)                       # cx-alt-v
    Start-Sleep -Milliseconds 400

    Add-Type -Namespace QuickCapsTest -Name State -MemberDefinition @'
[DllImport("user32.dll")] public static extern short GetAsyncKeyState(int vKey);
'@
    $altDown = (([int][QuickCapsTest.State]::GetAsyncKeyState(0x12)) -band 0x8000) -ne 0
    $clip = Get-Clipboard
    $slot2 = LogHits '槽位 2'

    Assert-True (-not $altDown) 'Alt 没有卡住'
    Assert-Equal $clip 'OTHER-TEXT' 'cx-alt-v 后系统剪贴板仍是操作前的 OTHER-TEXT'
    Assert-True ($slot2 -ge 1) "槽位 2 命中日志（实际 $slot2）"
    Write-TestResult 'Alt+C/V 不粘键且不污染系统剪贴板' $true "slot2=$slot2 clipboard=$clip"
} finally {
    Stop-TestEngine
}
