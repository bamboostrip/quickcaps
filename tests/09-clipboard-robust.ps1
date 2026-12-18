# 剪贴板健壮性回归：
#   1) 真 CF_DIB 图片能被采集，缩略图按设置（默认 320x200）而不是旧的 160x120
#   2) 历史裁剪会删掉图片文件（不留垃圾）
#   3) 所有者卡住（不响应延迟渲染）时，托盘/消息线程不被拖死
. (Join-Path $PSScriptRoot 'common.ps1')

Add-Type -AssemblyName System.Drawing
Add-Type -Namespace ClipReg -Name N -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string w);
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
'@
$NUL = [NullString]::Value
$imgDir = Join-Path $script:DataDir 'clipboard\img'

Start-TestEngine | Out-Null
try {
    Post-Ipc '/qxe/clipboard/clear' | Out-Null
    Start-Sleep -Milliseconds 300

    # ── 1. 真 CF_DIB 图片 ──
    $setter = Join-Path $Root 'tools\win32-dib.ps1'
    $child = Start-Process powershell.exe -ArgumentList '-STA', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $setter -PassThru
    Start-Sleep -Milliseconds 2200
    $list = Get-Ipc '/qxe/clipboard/list?limit=5'
    $img = @($list.data.items | Where-Object { $_.kind -eq 'image' }) | Select-Object -First 1
    Assert-True ($null -ne $img) 'CF_DIB 图片进历史'
    Assert-Equal $img.meta '640×480' "图片尺寸（实际 $($img.meta)）"

    $thumbBytes = [Convert]::FromBase64String($img.thumb_b64)
    $tp = Join-Path $env:TEMP 'cx-reg-thumb.png'
    [System.IO.File]::WriteAllBytes($tp, $thumbBytes)
    $tb = [System.Drawing.Image]::FromFile($tp)
    Assert-True ($tb.Width -le 320 -and $tb.Height -le 200) "缩略图不超过 320x200（实际 $($tb.Width)x$($tb.Height)）"
    Assert-True ($tb.Width -ge 240 -or $tb.Height -ge 160) "缩略图用上设置值（实际 $($tb.Width)x$($tb.Height)）"
    $tw = $tb.Width
    $tb.Dispose()
    Remove-Item $tp -ErrorAction SilentlyContinue
    if (-not $child.HasExited) { $child | Stop-Process -Force }
    Write-TestResult 'CF_DIB 图片采集' $true "meta=$($img.meta) thumbW=$tw"

    # ── 1b. 文件剪贴板：CF_HDROP 采集 + 还原 ──
    $fa = Join-Path $env:TEMP 'cx-reg-a.txt'
    $fb = Join-Path $env:TEMP 'cx-reg-b.txt'
    'a' | Out-File -Encoding utf8 $fa
    'b' | Out-File -Encoding utf8 $fb
    $setDrop = Join-Path $env:TEMP 'cx-reg-setdrop.ps1'
    @"
Add-Type -AssemblyName System.Windows.Forms
`$c = New-Object System.Collections.Specialized.StringCollection
`$c.Add('$fa'); `$c.Add('$fb')
[System.Windows.Forms.Clipboard]::SetFileDropList(`$c)
Start-Sleep -Milliseconds 1200
"@ | Out-File -Encoding utf8 $setDrop
    $dropSetter = Start-Process powershell.exe -ArgumentList '-STA', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $setDrop -PassThru
    Start-Sleep -Milliseconds 1200
    $list2 = Get-Ipc '/qxe/clipboard/list?limit=5'
    $fentry = @($list2.data.items | Where-Object { $_.kind -eq 'files' }) | Select-Object -First 1
    Assert-True ($null -ne $fentry) 'CF_HDROP 文件列表进历史'
    Assert-Equal $fentry.meta '2 个文件' "文件个数元信息（实际 $($fentry.meta)）"

    Set-Clipboard -Value 'CX-CLEAR-DROP'
    Start-Sleep -Milliseconds 300
    Post-Ipc '/qxe/clipboard/paste' @{ id = [int]$fentry.id } | Out-Null
    Start-Sleep -Milliseconds 400
    # 新语义：历史粘贴是“临时写 HDROP → 发送粘贴 → 还原原系统剪贴板”，
    # 所以调用结束后系统剪贴板必须仍是调用前的文本，不能残留文件列表。
    Assert-Equal (Get-Clipboard -Raw) 'CX-CLEAR-DROP' '历史粘贴后系统剪贴板还原为操作前文本'
    Post-Ipc '/qxe/clipboard/delete' @{ id = [int]$fentry.id } | Out-Null
    if (-not $dropSetter.HasExited) { $dropSetter | Stop-Process -Force }
    Remove-Item $fa, $fb, $setDrop -ErrorAction SilentlyContinue
    Write-TestResult '文件剪贴板（CF_HDROP）' $true '历史点击后原系统剪贴板已还原'

    # ── 2. 裁剪要删文件 ──
    $pngPath = [string]$img.content
    Assert-True (Test-Path $pngPath) '原图落盘'
    Post-Ipc '/qxe/clipboard/delete' @{ id = [int]$img.id } | Out-Null
    Start-Sleep -Milliseconds 300
    Assert-True (-not (Test-Path $pngPath)) '删历史条目时图片文件一起删'
    Write-TestResult '图片文件随历史删除' $true

    # ── 3. 卡死所有者不拖死托盘（延迟渲染不响应） ──
    $hangScript = Join-Path $env:TEMP 'cx-hang-clip.ps1'
    @'
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
$bmp = New-Object System.Drawing.Bitmap 300, 200
$g = [System.Drawing.Graphics]::FromImage($bmp); $g.Clear([System.Drawing.Color]::Green); $g.Dispose()
$ms = New-Object System.IO.MemoryStream
$bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Bmp)
$bytes = $ms.ToArray(); $dib = New-Object byte[] ($bytes.Length - 14); [Array]::Copy($bytes, 14, $dib, 0, $dib.Length)
$do = New-Object System.Windows.Forms.DataObject
$do.SetData('DeviceIndependentBitmap', (New-Object System.IO.MemoryStream(,$dib)))
# copy:$false → 数据留在所有者手里，需要 WM_RENDERFORMAT 现场渲染；随后线程睡死
[System.Windows.Forms.Clipboard]::SetDataObject($do, $false)
Start-Sleep -Seconds 8
'@ | Out-File -Encoding utf8 $hangScript
    $hang = Start-Process powershell.exe -ArgumentList '-STA', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $hangScript -PassThru
    Start-Sleep -Milliseconds 1500

    $shellHwnd = [ClipReg.N]::FindWindowW('QuickCapsShellWnd', $NUL)
    # 托盘 v4 回调：lParam 是 notify event；当前 wndproc 按规范只认 WM_CONTEXTMENU (0x007B)。
    $null = [ClipReg.N]::PostMessageW($shellHwnd, 0x8001, [IntPtr]((300 -shl 16) -bor 520), [IntPtr]0x007B)
    $menu = [IntPtr]::Zero
    for ($i = 0; $i -lt 20; $i++) {
        Start-Sleep -Milliseconds 100
        $menu = [ClipReg.N]::FindWindowW('#32768', $NUL)
        if ($menu -ne [IntPtr]::Zero) { break }
    }
    Assert-True ($menu -ne [IntPtr]::Zero) '剪贴板所有者卡死时托盘菜单仍能弹出'
    if ($menu -ne [IntPtr]::Zero) {
        $null = [ClipReg.N]::PostMessageW($menu, 0x0100, [IntPtr]0x1B, [IntPtr]0)
        $null = [ClipReg.N]::PostMessageW($menu, 0x0101, [IntPtr]0x1B, [IntPtr]0)
    }
    if (-not $hang.HasExited) { $hang | Stop-Process -Force }
    Remove-Item $hangScript -ErrorAction SilentlyContinue
    Write-TestResult '卡死所有者不影响托盘' $true
} finally {
    Get-Process QuickCaps, QuickCapsUI -ErrorAction SilentlyContinue | Stop-Process -Force
}
