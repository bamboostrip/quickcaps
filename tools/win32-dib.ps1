# 用 Win32 SetClipboardData(CF_DIB) 放一张真图片到剪贴板，并保持进程存活
Add-Type -AssemblyName System.Drawing
Add-Type -Namespace WIN32 -Name Clip -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool OpenClipboard(IntPtr h);
[DllImport("user32.dll")] public static extern bool CloseClipboard();
[DllImport("user32.dll")] public static extern bool EmptyClipboard();
[DllImport("user32.dll")] public static extern IntPtr SetClipboardData(uint fmt, IntPtr h);
[DllImport("kernel32.dll")] public static extern IntPtr GlobalAlloc(uint flags, UIntPtr bytes);
[DllImport("kernel32.dll")] public static extern IntPtr GlobalLock(IntPtr h);
[DllImport("kernel32.dll")] public static extern bool GlobalUnlock(IntPtr h);
'@

$bmp = New-Object System.Drawing.Bitmap 640, 480
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.Clear([System.Drawing.Color]::FromArgb(255, 30, 160, 90))
$g.Dispose()
$ms = New-Object System.IO.MemoryStream
$bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Bmp)
$bytes = $ms.ToArray()
$dib = New-Object byte[] ($bytes.Length - 14)
[Array]::Copy($bytes, 14, $dib, 0, $dib.Length)

$h = [WIN32.Clip]::GlobalAlloc(0x0042, [UIntPtr]([uint64]$dib.Length))
$p = [WIN32.Clip]::GlobalLock($h)
[System.Runtime.InteropServices.Marshal]::Copy($dib, 0, $p, $dib.Length)
[WIN32.Clip]::GlobalUnlock($h) | Out-Null
if (-not [WIN32.Clip]::OpenClipboard([IntPtr]::Zero)) { 'OPEN-FAIL'; exit 1 }
[WIN32.Clip]::EmptyClipboard() | Out-Null
$ok = [WIN32.Clip]::SetClipboardData(8, $h)
[WIN32.Clip]::CloseClipboard() | Out-Null
if ($ok -eq [IntPtr]::Zero) { 'SET-DIB-FAIL'; exit 1 }
'SET-DIB-OK'
Start-Sleep -Seconds 6

