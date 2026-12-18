# 剪贴板事务端到端回归（独立 APPDATA，不读写现有键位/设置）：
#   富格式系统剪贴板（Unicode + ANSI + CF_DIB + 注册格式）在
#   clipboard_copy / clipboard_cut / clipboard_paste / clipboard_paste_plain
#   / 历史点击粘贴 后都必须原样保留；粘贴键必须真的进入前台 Edit。
# 仅测试会备份并恢复当前系统剪贴板全部可内存化格式，测试结束停止隔离引擎。
param([string]$EngineExe = '')

$ErrorActionPreference = 'Stop'
$script:Root = Split-Path -Parent $PSScriptRoot
$script:EngineExe = if ($EngineExe) { (Resolve-Path -LiteralPath $EngineExe).Path } else { Join-Path $script:Root 'target\debug\QuickCaps.exe' }
$script:TempRoot = Join-Path $env:TEMP ("quickcaps-clip-e2e-" + [guid]::NewGuid().ToString('N'))

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

public static class ClipTxNative
{
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    public static extern IntPtr SendMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    public static extern IntPtr SendMessageW(IntPtr h, uint msg, IntPtr w, string l);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    public static extern IntPtr SendMessageW(IntPtr h, uint msg, IntPtr w, StringBuilder l);
    [DllImport("user32.dll")] public static extern bool OpenClipboard(IntPtr h);
    [DllImport("user32.dll")] public static extern bool CloseClipboard();
    [DllImport("user32.dll")] public static extern bool EmptyClipboard();
    [DllImport("user32.dll")] public static extern IntPtr GetClipboardData(uint fmt);
    [DllImport("user32.dll")] public static extern IntPtr SetClipboardData(uint fmt, IntPtr mem);
    [DllImport("user32.dll")] public static extern uint EnumClipboardFormats(uint fmt);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern uint RegisterClipboardFormatW(string name);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClipboardFormatNameW(uint fmt, StringBuilder name, int max);
    [DllImport("user32.dll")] public static extern bool IsClipboardFormatAvailable(uint fmt);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr SetFocus(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr GetFocus();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint a, uint b, bool attach);
    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("kernel32.dll")] public static extern IntPtr GlobalAlloc(uint flags, UIntPtr bytes);
    [DllImport("kernel32.dll")] public static extern IntPtr GlobalLock(IntPtr h);
    [DllImport("kernel32.dll")] public static extern bool GlobalUnlock(IntPtr h);
    [DllImport("kernel32.dll")] public static extern UIntPtr GlobalSize(IntPtr h);
    [DllImport("kernel32.dll")] public static extern IntPtr GlobalFree(IntPtr h);
    [DllImport("gdi32.dll")] public static extern IntPtr CreateBitmap(int w, int h, uint planes, uint bpp, byte[] bits);

    const uint CF_TEXT = 1;
    const uint CF_DIB = 8;
    const uint CF_UNICODETEXT = 13;
    const uint GMEM_MOVEABLE = 0x0002;
    const uint GMEM_ZEROINIT = 0x0040;
    public const string RichName = "QuickCaps.Review.Rich";

    public static void SetText(IntPtr edit, string text)
    {
        SendMessageW(edit, 0x000C, IntPtr.Zero, text); // WM_SETTEXT
    }

    public static string GetText(IntPtr edit)
    {
        int n = (int)SendMessageW(edit, 0x000E, IntPtr.Zero, IntPtr.Zero); // WM_GETTEXTLENGTH
        var sb = new StringBuilder(n + 2);
        SendMessageW(edit, 0x000D, new IntPtr(n + 1), sb); // WM_GETTEXT
        return sb.ToString();
    }

    public static void SelectRange(IntPtr edit, int start, int end)
    {
        SendMessageW(edit, 0x00B1, new IntPtr(start), new IntPtr(end)); // EM_SETSEL
    }

    public static bool ForceForeground(IntPtr h, IntPtr focusControl)
    {
        uint pid;
        uint me = GetCurrentThreadId();
        uint fgThread = GetWindowThreadProcessId(GetForegroundWindow(), out pid);
        bool attached = fgThread != 0 && AttachThreadInput(me, fgThread, true);
        try
        {
            ShowWindow(h, 9);
            BringWindowToTop(h);
            SetForegroundWindow(h);
        }
        finally { if (attached) AttachThreadInput(me, fgThread, false); }
        System.Threading.Thread.Sleep(40);
        uint targetThread = GetWindowThreadProcessId(GetForegroundWindow(), out pid);
        attached = targetThread != 0 && AttachThreadInput(me, targetThread, true);
        bool focusOk = false;
        try
        {
            if (attached && focusControl != IntPtr.Zero)
            {
                SetFocus(focusControl);
                focusOk = GetFocus() == focusControl;
            }
        }
        finally { if (attached) AttachThreadInput(me, targetThread, false); }
        System.Threading.Thread.Sleep(60);
        return GetForegroundWindow() == h && focusOk;
    }

    public static IntPtr FocusedControlOf(IntPtr topWindow)
    {
        uint pid;
        uint tid = GetWindowThreadProcessId(topWindow, out pid);
        uint me = GetCurrentThreadId();
        bool attached = tid != 0 && AttachThreadInput(me, tid, true);
        try { return GetFocus(); }
        finally { if (attached) AttachThreadInput(me, tid, false); }
    }

    public static byte[] MakeDib(int w, int h, byte seed)
    {
        int pixels = w * h * 4;
        var b = new byte[40 + pixels];
        BitConverter.GetBytes(40).CopyTo(b, 0);
        BitConverter.GetBytes(w).CopyTo(b, 4);
        BitConverter.GetBytes(h).CopyTo(b, 8);
        BitConverter.GetBytes((short)1).CopyTo(b, 12);
        BitConverter.GetBytes((short)32).CopyTo(b, 14);
        BitConverter.GetBytes(pixels).CopyTo(b, 20);
        for (int i = 40; i < b.Length; i++) b[i] = (byte)(seed + i);
        return b;
    }

    private static bool OpenRetry()
    {
        for (int i = 0; i < 20; i++)
        {
            if (OpenClipboard(IntPtr.Zero)) return true;
            System.Threading.Thread.Sleep(15);
        }
        return false;
    }

    private static void Put(uint fmt, byte[] bytes)
    {
        IntPtr h = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, new UIntPtr((uint)bytes.Length));
        if (h == IntPtr.Zero) throw new Exception("GlobalAlloc failed");
        IntPtr p = GlobalLock(h);
        if (p == IntPtr.Zero) { GlobalFree(h); throw new Exception("GlobalLock failed"); }
        Marshal.Copy(bytes, 0, p, bytes.Length);
        GlobalUnlock(h);
        if (SetClipboardData(fmt, h) == IntPtr.Zero) { GlobalFree(h); throw new Exception("SetClipboardData failed fmt=" + fmt); }
    }

    public static void SetRich(string text, byte[] dib, byte[] custom, string ansi)
    {
        if (!OpenRetry()) throw new Exception("OpenClipboard failed");
        try
        {
            if (!EmptyClipboard()) throw new Exception("EmptyClipboard failed");
            Put(CF_UNICODETEXT, Encoding.Unicode.GetBytes(text + "\0"));
            Put(CF_TEXT, Encoding.Default.GetBytes(ansi + "\0"));
            Put(CF_DIB, dib);
            uint customId = RegisterClipboardFormatW(RichName);
            Put(customId, custom);
        }
        finally { CloseClipboard(); }
    }

    // 模拟老 Win32 图形程序：只提供 CF_BITMAP 的 HBITMAP，不放 CF_DIB/文本。
    public static void SetBitmapOnly(byte[] bgra, int w, int h)
    {
        IntPtr hbm = CreateBitmap(w, h, 1, 32, bgra);
        if (hbm == IntPtr.Zero) throw new Exception("CreateBitmap failed");
        if (!OpenRetry()) throw new Exception("OpenClipboard failed");
        try
        {
            if (!EmptyClipboard()) throw new Exception("EmptyClipboard failed");
            if (SetClipboardData(2, hbm) == IntPtr.Zero) throw new Exception("SetClipboardData CF_BITMAP failed");
        }
        finally { CloseClipboard(); }
    }

    public static byte[] GetBlob(uint fmt)
    {
        if (!OpenRetry()) throw new Exception("OpenClipboard failed");
        try
        {
            IntPtr h = GetClipboardData(fmt);
            if (h == IntPtr.Zero) return null;
            int n = (int)GlobalSize(h).ToUInt64();
            IntPtr p = GlobalLock(h);
            if (p == IntPtr.Zero) return null;
            var b = new byte[n];
            Marshal.Copy(p, b, 0, n);
            GlobalUnlock(h);
            return b;
        }
        finally { CloseClipboard(); }
    }

    public static byte[] GetBlobByName(string name)
    {
        uint id = RegisterClipboardFormatW(name);
        return GetBlob(id);
    }

    public static uint[] FormatIds()
    {
        var list = new List<uint>();
        if (!OpenRetry()) return list.ToArray();
        uint f = 0;
        while ((f = EnumClipboardFormats(f)) != 0) list.Add(f);
        CloseClipboard();
        return list.ToArray();
    }

    // 测试脚本启动前保存系统剪贴板全部可内存化格式，结束时原样恢复（不改用户数据目录）。
    private static void Skip(uint fmt, out string name)
    {
        name = "";
        if (fmt >= 0xC000)
        {
            var sb = new StringBuilder(256);
            int n = GetClipboardFormatNameW(fmt, sb, 256);
            if (n > 0) name = sb.ToString();
        }
    }

    public static void SaveClipboard(string path)
    {
        if (!OpenRetry()) throw new Exception("OpenClipboard failed");
        var rows = new List<KeyValuePair<string, KeyValuePair<uint, byte[]>>>();
        try
        {
            uint f = 0;
            while ((f = EnumClipboardFormats(f)) != 0)
            {
                if (f == 2 || f == 3 || f == 9 || f == 14 || f == 131 || f == 142) continue;
                IntPtr h = GetClipboardData(f);
                if (h == IntPtr.Zero) continue;
                int n = (int)GlobalSize(h).ToUInt64();
                if (n <= 0) continue;
                IntPtr p = GlobalLock(h);
                if (p == IntPtr.Zero) continue;
                var b = new byte[n];
                Marshal.Copy(p, b, 0, n);
                GlobalUnlock(h);
                string name; Skip(f, out name);
                rows.Add(new KeyValuePair<string, KeyValuePair<uint, byte[]>>(name, new KeyValuePair<uint, byte[]>(f, b)));
            }
        }
        finally { CloseClipboard(); }
        using (var bw = new BinaryWriter(File.Create(path)))
        {
            bw.Write(rows.Count);
            foreach (var r in rows)
            {
                bw.Write(r.Key);
                bw.Write(r.Value.Key);
                bw.Write(r.Value.Value.Length);
                bw.Write(r.Value.Value);
            }
        }
    }

    public static void RestoreClipboard(string path)
    {
        if (!File.Exists(path)) return;
        var rows = new List<KeyValuePair<string, KeyValuePair<uint, byte[]>>>();
        int n = 0;
        using (var br = new BinaryReader(File.OpenRead(path)))
        {
            n = br.ReadInt32();
            for (int i = 0; i < n; i++)
            {
                string name = br.ReadString();
                uint f = br.ReadUInt32();
                int len = br.ReadInt32();
                byte[] b = br.ReadBytes(len);
                rows.Add(new KeyValuePair<string, KeyValuePair<uint, byte[]>>(name, new KeyValuePair<uint, byte[]>(f, b)));
            }
        }
        Exception last = null;
        for (int attempt = 0; attempt < 6; attempt++)
        {
            if (!OpenRetry()) { System.Threading.Thread.Sleep(60); continue; }
            try
            {
                if (n == 0 || rows.Count == 0) { EmptyClipboard(); return; }
                if (!EmptyClipboard()) throw new Exception("EmptyClipboard failed");
                foreach (var r in rows)
                {
                    uint fmt = r.Value.Key;
                    if (!string.IsNullOrEmpty(r.Key)) fmt = RegisterClipboardFormatW(r.Key);
                    Put(fmt, r.Value.Value);
                }
                return;
            }
            catch (Exception e) { last = e; }
            finally { CloseClipboard(); }
            System.Threading.Thread.Sleep(80);
        }
        if (last != null) throw last;
    }
}
'@

function Down([int]$vk) { [ClipTxNative]::keybd_event([byte]$vk, 0, 0, [UIntPtr]::Zero) }
function Up([int]$vk) { [ClipTxNative]::keybd_event([byte]$vk, 0, 2, [UIntPtr]::Zero) }
function CapsChord([int]$vk, [int[]]$extraMods = @()) {
    Down 0x14; Start-Sleep -Milliseconds 80
    foreach ($m in $extraMods) { Down $m; Start-Sleep -Milliseconds 60 }
    Down $vk; Start-Sleep -Milliseconds 60; Up $vk
    foreach ($m in ($extraMods | Sort-Object -Descending)) { Up $m }
    Start-Sleep -Milliseconds 60; Up 0x14
    Start-Sleep -Milliseconds 350
}
function Assert-True([bool]$cond, [string]$msg) { if (-not $cond) { throw "断言失败: $msg" } }
function Assert-Equal($actual, $expected, [string]$msg) {
    if ("$actual" -ne "$expected") { throw "断言失败: $msg（期望 [$expected]，实际 [$actual]）" }
}
function Wait-Until([scriptblock]$cond, [string]$what, [int]$timeoutMs = 4000) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $timeoutMs) {
        if (& $cond) { return }
        Start-Sleep -Milliseconds 60
    }
    throw "等待超时: $what"
}
function Get-ClipList {
    Invoke-RestMethod "$Base/qxe/clipboard/list?limit=200" -Headers $Headers
}
function Post-Clip([string]$path, $body = @{}) {
    Invoke-RestMethod "$Base$path" -Headers $Headers -Method Post -Body ($body | ConvertTo-Json -Compress) -ContentType 'application/json'
}
function Focus-Target {
    for ($i = 0; $i -lt 8; $i++) {
        if ([ClipTxNative]::ForceForeground($script:FormHwnd, $script:EditHwnd) -and
            [ClipTxNative]::GetForegroundWindow() -eq $script:FormHwnd) { return }
        Start-Sleep -Milliseconds 80
    }
    throw '无法把剪贴板测试目标窗口置于前台'
}
function Assert-RichPreserved([string]$label, [string]$text, [string]$ansi, [byte[]]$dib, [byte[]]$custom) {
    $ids = [ClipTxNative]::FormatIds()
    $rawU = [ClipTxNative]::GetBlob(13)
    $nowText = if ($null -ne $rawU) { [Text.Encoding]::Unicode.GetString($rawU).TrimEnd([char]0) } else { '<none>' }
    Assert-True ($ids -contains 13) "$label：仍有 CF_UNICODETEXT（formats=$($ids -join ',') text=[$nowText]）"
    Assert-True ($ids -contains 1) "$label：仍有 CF_TEXT(ANSI)（formats=$($ids -join ',') text=[$nowText]）"
    Assert-True ($ids -contains 8) "$label：仍有 CF_DIB（formats=$($ids -join ',') text=[$nowText]）"
    $u = $nowText
    $a = [Text.Encoding]::Default.GetString([ClipTxNative]::GetBlob(1)).TrimEnd([char]0)
    $d = [ClipTxNative]::GetBlob(8)
    $c = [ClipTxNative]::GetBlobByName([ClipTxNative]::RichName)
    Assert-Equal $u $text "$label：Unicode 文本"
    Assert-Equal $a $ansi "$label：ANSI 文本"
    Assert-Equal ([Convert]::ToBase64String($d)) ([Convert]::ToBase64String($dib)) "$label：DIB 原始字节"
    Assert-True ($null -ne $c) "$label：注册格式仍存在"
    Assert-Equal ([Convert]::ToBase64String($c)) ([Convert]::ToBase64String($custom)) "$label：注册格式原始字节"
}

$oldAppData = $env:APPDATA
$oldLog = $env:LOG_LEVEL
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$hadRun = $false
$runValue = $null
try {
    $runValue = Get-ItemPropertyValue -Path $runKey -Name QuickCaps -ErrorAction Stop
    $hadRun = $true
} catch {}

New-Item -ItemType Directory -Force -Path $script:TempRoot | Out-Null
$clipBackup = Join-Path $script:TempRoot 'user-clipboard.bin'
$targetExe = Join-Path $script:TempRoot 'ClipTarget.exe'
$targetSrc = Join-Path $script:TempRoot 'ClipTarget.cs'
$targetHandles = Join-Path $script:TempRoot 'target-handles.txt'
$engine = $null
$target = $null
$logPath = Join-Path $script:TempRoot 'QuickCaps\logs\quickcaps.log'

try {
    [ClipTxNative]::SaveClipboard($clipBackup)
    $origClipText = Get-Clipboard -Raw
    # 停掉已安装实例，避免全局键盘钩子/单实例互斥冲突
    Get-CimInstance Win32_Process | Where-Object { $_.Name -match '^QuickCaps(UI)?\.exe$' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
    Start-Sleep -Milliseconds 500

    @'
using System;
using System.Drawing;
using System.IO;
using System.Windows.Forms;
public class ClipTargetForm : Form {
    private TextBox box;
    public ClipTargetForm(string handles) {
        Text = "QuickCapsClipboardTestTarget"; Width = 720; Height = 360; TopMost = true;
        StartPosition = FormStartPosition.CenterScreen;
        box = new TextBox(); box.Multiline = true; box.AcceptsReturn = true; box.WordWrap = false;
        box.Dock = DockStyle.Fill; box.Font = new Font("Consolas", 16f); box.HideSelection = false;
        Controls.Add(box);
        Shown += delegate {
            File.WriteAllText(handles, Handle.ToInt64() + "\n" + box.Handle.ToInt64());
            Activate(); box.Focus();
        };
    }
    [STAThread] public static void Main(string[] args) { Application.Run(new ClipTargetForm(args[0])); }
}
'@ | Set-Content -LiteralPath $targetSrc -Encoding UTF8
    $csc = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
    & $csc /nologo /target:winexe "/out:$targetExe" /reference:System.Windows.Forms.dll /reference:System.Drawing.dll $targetSrc | Out-Null
    if ($LASTEXITCODE -ne 0) { throw '编译剪贴板测试目标程序失败' }

    $target = Start-Process -FilePath $targetExe -ArgumentList "`"$targetHandles`"" -PassThru
    Wait-Until { Test-Path $targetHandles } '测试目标窗口启动'
    Start-Sleep -Milliseconds 350
    $hs = Get-Content $targetHandles
    $formHwnd = [IntPtr][int64]$hs[0]
    $editHwnd = [IntPtr][int64]$hs[1]
    $script:FormHwnd = $formHwnd
    $script:EditHwnd = $editHwnd
    Focus-Target

    New-Item -ItemType Directory -Force -Path (Join-Path $script:TempRoot 'QuickCaps') | Out-Null
    $env:APPDATA = $script:TempRoot
    $env:LOG_LEVEL = 'debug'
    $engine = Start-Process -FilePath $script:EngineExe -WindowStyle Hidden -PassThru
    $sockPath = Join-Path $script:TempRoot 'QuickCaps\socket.json'
    Wait-Until { Test-Path $sockPath } 'debug 引擎启动' 5000
    Start-Sleep -Milliseconds 500
    $sock = Get-Content $sockPath -Raw | ConvertFrom-Json
    $script:Base = "http://127.0.0.1:$($sock.socket_server_port)"
    $script:Headers = @{ 'X-Socket-Token' = $sock.socket_server_token }

    Post-Clip '/qxe/clipboard/clear' | Out-Null
    Start-Sleep -Milliseconds 150
    Assert-True ([ClipTxNative]::IsWindow($formHwnd)) '目标窗口仍存活'

    # ── 1. 复制到槽位：选区进槽位；系统剪贴板完整还原 ──
    $dib1 = [ClipTxNative]::MakeDib(3, 2, 11)
    $custom1 = [Text.Encoding]::UTF8.GetBytes("OUTSIDE-COPY-富格式-一")
    [ClipTxNative]::SetRich('OUTSIDE_COPY_一', $dib1, $custom1, 'ANSI-COPY-ONE')
    Wait-Until { ((Get-ClipList).data.items | Where-Object { $_.content -eq 'OUTSIDE_COPY_一' }).Count -ge 1 } '外部富格式剪贴板进入历史'
    $before = @((Get-ClipList).data.items).Count
    Focus-Target
    [ClipTxNative]::SetText($editHwnd, 'COPY_SOURCE_123')
    Start-Sleep -Milliseconds 80
    [ClipTxNative]::SelectRange($editHwnd, 0, 4)
    CapsChord 0x43   # cx-c
    Wait-Until { @((Get-ClipList).data.items).Count -eq ($before + 1) } '复制结果写入历史'
    Assert-Equal (([ClipTxNative]::GetText($editHwnd)).Trim()) 'COPY_SOURCE_123' '复制动作不改变目标文本'
    Assert-RichPreserved '槽位复制后' 'OUTSIDE_COPY_一' 'ANSI-COPY-ONE' $dib1 $custom1
    $listCopy = Get-ClipList
    Assert-Equal @($listCopy.data.items).Count ($before + 1) '用户主动复制结果进入历史一次'
    Assert-True (@($listCopy.data.items)[0].content -match 'COPY') '历史最新项是刚复制的内容'
    Write-Host '[PASS] 复制槽位：富格式系统剪贴板完整还原，复制结果仍入历史'

    # ── 2. 粘贴槽位：Shift+Insert 前台生效；系统剪贴板完整还原；历史不增 ──
    $dib2 = [ClipTxNative]::MakeDib(4, 3, 37)
    $custom2 = [Text.Encoding]::UTF8.GetBytes("OUTSIDE-PASTE-富格式-二")
    [ClipTxNative]::SetText($editHwnd, '')
    [ClipTxNative]::SetRich('OUTSIDE_PASTE_二', $dib2, $custom2, 'ANSI-PASTE-TWO')
    Wait-Until { ((Get-ClipList).data.items | Where-Object { $_.content -eq 'OUTSIDE_PASTE_二' }).Count -ge 1 } '第二次外部富格式进入历史'
    $beforePaste = @((Get-ClipList).data.items).Count
    Focus-Target
    CapsChord 0x56   # cx-v
    try {
        Wait-Until { (([ClipTxNative]::GetText($editHwnd)).Trim()) -eq 'COPY' } '槽位文本进入前台 Edit'
    } catch {
        $actualNow = [ClipTxNative]::GetText($editHwnd)
        $fgNow = [ClipTxNative]::GetForegroundWindow()
        Write-Host "[detail paste] target=[$actualNow] fgNow=$fgNow form=$formHwnd focus=$([ClipTxNative]::FocusedControlOf($formHwnd)) edit=$editHwnd"
        throw
    }
    Assert-Equal (([ClipTxNative]::GetText($editHwnd)).Trim()) 'COPY' '槽位 1 真的粘贴到了前台 Edit'
    Assert-RichPreserved '槽位粘贴后' 'OUTSIDE_PASTE_二' 'ANSI-PASTE-TWO' $dib2 $custom2
    Assert-Equal @((Get-ClipList).data.items).Count $beforePaste '槽位粘贴及其还原不产生新历史'
    Write-Host '[PASS] 槽位粘贴：前台收到槽位内容，富格式系统剪贴板还原，历史无回声'

    # ── 3. 纯文本粘贴：只投递 Unicode 文本，但系统剪贴板仍还原整套格式 ──
    $dib3 = [ClipTxNative]::MakeDib(2, 5, 73)
    $custom3 = [Text.Encoding]::UTF8.GetBytes("OUTSIDE-PLAIN-三")
    [ClipTxNative]::SetText($editHwnd, '')
    [ClipTxNative]::SetRich('OUTSIDE_PLAIN_三', $dib3, $custom3, 'ANSI-PLAIN-THREE')
    Wait-Until { ((Get-ClipList).data.items | Where-Object { $_.content -eq 'OUTSIDE_PLAIN_三' }).Count -ge 1 } '第三次外部富格式进入历史'
    $beforePlain = @((Get-ClipList).data.items).Count
    Focus-Target
    CapsChord 0x56 @(0x10)   # cx-shift-v
    try {
        Wait-Until { (([ClipTxNative]::GetText($editHwnd)).Trim()) -eq 'COPY' } '无格式槽位文本进入前台 Edit'
    } catch {
        Write-Host "[detail plain] target=[$([ClipTxNative]::GetText($editHwnd))] fgNow=$([ClipTxNative]::GetForegroundWindow()) form=$formHwnd focus=$([ClipTxNative]::FocusedControlOf($formHwnd)) edit=$editHwnd"
        throw
    }
    Assert-Equal (([ClipTxNative]::GetText($editHwnd)).Trim()) 'COPY' '无格式粘贴仍把文本送入前台'
    Assert-RichPreserved '纯文本粘贴后' 'OUTSIDE_PLAIN_三' 'ANSI-PLAIN-THREE' $dib3 $custom3
    Assert-Equal @((Get-ClipList).data.items).Count $beforePlain '纯文本粘贴及其还原不产生新历史'
    Write-Host '[PASS] 无格式粘贴：目标收到纯文本，系统剪贴板仍还原完整富格式'

    # ── 4. 剪切到槽位：目标选区被剪掉；系统剪贴板完整还原；剪切结果入历史 ──
    $dib4 = [ClipTxNative]::MakeDib(5, 2, 101)
    $custom4 = [Text.Encoding]::UTF8.GetBytes("OUTSIDE-CUT-四")
    [ClipTxNative]::SetText($editHwnd, 'CUTME_REST')
    [ClipTxNative]::SelectRange($editHwnd, 0, 6)
    [ClipTxNative]::SetRich('OUTSIDE_CUT_四', $dib4, $custom4, 'ANSI-CUT-FOUR')
    Wait-Until { ((Get-ClipList).data.items | Where-Object { $_.content -eq 'OUTSIDE_CUT_四' }).Count -ge 1 } '第四次外部富格式进入历史'
    $beforeCut = @((Get-ClipList).data.items).Count
    Focus-Target
    CapsChord 0x58   # cx-x
    try {
        Wait-Until { (([ClipTxNative]::GetText($editHwnd)).Trim()) -eq 'REST' } '剪切后的目标文本更新'
    } catch {
        Write-Host "[detail cut] target=[$([ClipTxNative]::GetText($editHwnd))] fgNow=$([ClipTxNative]::GetForegroundWindow()) form=$formHwnd focus=$([ClipTxNative]::FocusedControlOf($formHwnd)) edit=$editHwnd"
        throw
    }
    Wait-Until { @((Get-ClipList).data.items).Count -eq ($beforeCut + 1) } '剪切结果写入历史'
    Assert-Equal (([ClipTxNative]::GetText($editHwnd)).Trim()) 'REST' '剪切后目标选区确实被删除'
    Assert-RichPreserved '剪切到槽位后' 'OUTSIDE_CUT_四' 'ANSI-CUT-FOUR' $dib4 $custom4
    $listCut = Get-ClipList
    Assert-Equal @($listCut.data.items).Count ($beforeCut + 1) '用户主动剪切结果进入历史一次'
    Assert-True (@($listCut.data.items)[0].content -match 'CUTME_') '历史最新项是刚剪切的内容'
    Write-Host '[PASS] 剪切槽位：目标选区真实剪切，富格式系统剪贴板还原，剪切结果入历史'

    # ── 5. 历史记录点击路由：真正向前台粘贴；系统剪贴板还原；历史不增 ──
    # 选刚由 cx-x 产生的纯文本/RTF 历史（不含 DIB）；RichEdit 从带 DIB 的剪贴板粘贴时会插入图形占位符，不能拿来做文本断言。
    $histEntry = @((Get-ClipList).data.items | Where-Object { $_.kind -eq 'text' -and $_.content -match 'CUTME_' }) | Select-Object -First 1
    Assert-True ($null -ne $histEntry) '找到一条历史文本用于路由粘贴'
    $expectedHistoryPaste = ([string]$histEntry.content).Trim()
    $dib5 = [ClipTxNative]::MakeDib(6, 2, 149)
    $custom5 = [Text.Encoding]::UTF8.GetBytes("OUTSIDE-HISTORY-五")
    [ClipTxNative]::SetText($editHwnd, '')
    [ClipTxNative]::SetRich('OUTSIDE_HISTORY_五', $dib5, $custom5, 'ANSI-HISTORY-FIVE')
    Wait-Until { ((Get-ClipList).data.items | Where-Object { $_.content -eq 'OUTSIDE_HISTORY_五' }).Count -ge 1 } '第五次外部富格式进入历史'
    $beforeHist = @((Get-ClipList).data.items).Count
    Focus-Target
    $resp = Post-Clip '/qxe/clipboard/paste' @{ id = [int]$histEntry.id }
    Assert-Equal $resp.data.ok $true '历史粘贴路由返回 ok'
    try {
        Wait-Until { (([ClipTxNative]::GetText($editHwnd)).Trim()) -eq $expectedHistoryPaste } '历史文本进入前台 Edit'
    } catch {
        Write-Host "[detail history] expected=[$expectedHistoryPaste] actual=[$([ClipTxNative]::GetText($editHwnd))] fgNow=$([ClipTxNative]::GetForegroundWindow()) form=$formHwnd focus=$([ClipTxNative]::FocusedControlOf($formHwnd)) edit=$editHwnd histId=$($histEntry.id)"
        throw
    }
    Assert-Equal (([ClipTxNative]::GetText($editHwnd)).Trim()) $expectedHistoryPaste '历史记录全文粘到前台 Edit'
    Assert-RichPreserved '历史记录粘贴后' 'OUTSIDE_HISTORY_五' 'ANSI-HISTORY-FIVE' $dib5 $custom5
    Assert-Equal @((Get-ClipList).data.items).Count $beforeHist '历史记录粘贴及其还原不产生新历史'
    Write-Host '[PASS] 历史记录粘贴路由：前台收到历史全文，富格式系统剪贴板还原，历史无回声'

    # ── 6. 原剪贴板只有 CF_BITMAP（HBITMAP）时也能转成 DIB 保存并还原，不清空 ──
    $bmpPixels = New-Object byte[] 16
    for ($i = 0; $i -lt $bmpPixels.Length; $i++) { $bmpPixels[$i] = [byte](17 + $i) }
    [ClipTxNative]::SetBitmapOnly($bmpPixels, 2, 2)
    Wait-Until { (@((Get-ClipList).data.items)[0].kind -eq 'image') } '纯 CF_BITMAP 被识图并进入历史'
    $beforeBitmapPaste = @((Get-ClipList).data.items).Count
    [ClipTxNative]::SetText($editHwnd, '')
    Focus-Target
    CapsChord 0x56   # cx-v; slot1 当前为 CUTME_
    Wait-Until { (([ClipTxNative]::GetText($editHwnd)).Trim()) -eq 'CUTME_' } '纯位图剪贴板下槽位文本成功粘贴'
    $bitmapFormats = [ClipTxNative]::FormatIds()
    $restoredDib = [ClipTxNative]::GetBlob(8)
    Assert-True ($bitmapFormats -contains 8) "GDI-only 原剪贴板还原为 CF_DIB（formats=$($bitmapFormats -join ',')）"
    Assert-True ($null -ne $restoredDib -and $restoredDib.Length -ge 56) '还原的 DIB 头与 2x2 像素完整'
    Assert-Equal @((Get-ClipList).data.items).Count $beforeBitmapPaste 'GDI-only 还原不产生新历史'
    Write-Host '[PASS] GDI-only CF_BITMAP：自动转 DIB 保存，粘贴后恢复位图而不是清空'

    # ── 7. 外部普通复制仍能被监听线程采集（防回声不能吞真实复制）──
    $dib6 = [ClipTxNative]::MakeDib(3, 3, 199)
    $custom6 = [Text.Encoding]::UTF8.GetBytes("OUTSIDE-FINAL-六")
    $beforeExt = @((Get-ClipList).data.items).Count
    [ClipTxNative]::SetRich('EXTERNAL_AFTER_ACTIONS_六', $dib6, $custom6, 'ANSI-EXTERNAL-SIX')
    Wait-Until { ((Get-ClipList).data.items | Where-Object { $_.content -eq 'EXTERNAL_AFTER_ACTIONS_六' }).Count -ge 1 } '操作后外部普通复制仍进入历史'
    Assert-Equal @((Get-ClipList).data.items).Count ($beforeExt + 1) '外部复制只新增一条历史'

    # ── 8. 粘贴等待期间第三方写入：保留第三方内容，不拿旧剪贴板覆盖它，也不让临时槽位内容进历史 ──
    Set-Clipboard -Value 'ORIG_BEFORE_THIRD_PARTY'
    Wait-Until { ((Get-ClipList).data.items | Where-Object { $_.content -eq 'ORIG_BEFORE_THIRD_PARTY' }).Count -ge 1 } '原始剪贴板进入历史'
    [ClipTxNative]::SetText($editHwnd, '')
    Focus-Target
    $beforeThird = @((Get-ClipList).data.items).Count
    $http = [System.Net.Http.HttpClient]::new()
    try {
        $cmds = Invoke-RestMethod "$Base/qxe/commands" -Headers $Headers
        $pasteCmd = @($cmds.data.items | Where-Object {
            $_.action -and $_.action.action -eq 'clipboard_paste' -and $_.action.slot -eq '1'
        }) | Select-Object -First 1
        Assert-True ($null -ne $pasteCmd) '从 /qxe/commands 找到槽位 1 的粘贴命令'
        $runBody = @{ layer = [string]$pasteCmd.layer; keys = [string]$pasteCmd.keys } | ConvertTo-Json -Compress
        $runContent = [System.Net.Http.StringContent]::new($runBody, [System.Text.Encoding]::UTF8, 'application/json')
        $runReq = [System.Net.Http.HttpRequestMessage]::new([System.Net.Http.HttpMethod]::Post, "$Base/qxe/action/run")
        $runReq.Headers.TryAddWithoutValidation('X-Socket-Token', [string]$Headers['X-Socket-Token']) | Out-Null
        $runReq.Content = $runContent
        $runTask = $http.SendAsync($runReq)
        # 目标收到粘贴文本时事务正在 PASTE_SETTLE 等待窗口内；此时模拟另一个程序复制新内容。
        Wait-Until { (([ClipTxNative]::GetText($editHwnd)).Trim()) -eq 'CUTME_' } '第三方改写前槽位内容已进入目标'
        Set-Clipboard -Value 'THIRD_PARTY_WINS'
        Assert-True ($runTask.Wait(4000)) '并发粘贴请求在超时内返回'
        $runResp = $runTask.Result
        Assert-True ($runResp.IsSuccessStatusCode) '并发粘贴请求 HTTP 成功'
        $runJson = $runResp.Content.ReadAsStringAsync().GetAwaiter().GetResult() | ConvertFrom-Json
        Assert-True ($runJson.status -eq 'Ok' -and $runJson.data.ok) "并发粘贴动作成功（实际 $($runJson.status) / $($runJson.error)）"
    } finally {
        $http.Dispose()
    }
    Wait-Until { (Get-Clipboard -Raw).Trim() -eq 'THIRD_PARTY_WINS' } '第三方内容保留在系统剪贴板'
    Start-Sleep -Milliseconds 250
    Assert-Equal (Get-Clipboard -Raw).Trim() 'THIRD_PARTY_WINS' '粘贴事务结束后没有被旧内容回滚'
    Assert-Equal (([ClipTxNative]::GetText($editHwnd)).Trim()) 'CUTME_' '第三方写入不影响已经发出的粘贴'
    Wait-Until { @((Get-ClipList).data.items | Where-Object { $_.content -eq 'THIRD_PARTY_WINS' }).Count -ge 1 } '第三方复制进入历史'
    Assert-Equal @((Get-ClipList).data.items).Count ($beforeThird + 1) '第三方复制只新增一条历史，临时粘贴和无回声未被误记'
    Write-Host '[PASS] 第三方并发改写：保留新剪贴板、目标仍收到粘贴、历史只记录第三方内容'

    $logText = if (Test-Path $logPath) { (Get-Content $logPath -Raw -ErrorAction SilentlyContinue) } else { '' }
    Assert-True ($logText -notmatch '还原系统剪贴板失败') '运行日志无还原失败'
    Assert-True ($logText -notmatch '动作执行失败') '运行日志无动作执行失败'
    Assert-True ($logText -match '保留当前内容不再还原') '日志确认走到了第三方改写保留分支'
    Write-Host '[PASS] 防回声检查：动作后真实外部复制仍正常入历史，无还原失败/动作失败'
    Write-Host 'ALL CLIPBOARD TRANSACTION TESTS PASSED'
} finally {
    if ($engine -and -not $engine.HasExited) { try { $engine.Kill(); $engine.WaitForExit(3000) | Out-Null } catch {} }
    if ($target -and -not $target.HasExited) { try { $target.Kill(); $target.WaitForExit(3000) | Out-Null } catch {} }
    if (Test-Path $logPath) {
        Copy-Item -LiteralPath $logPath -Destination (Join-Path $script:Root 'target\clipboard-e2e-last.log') -Force -ErrorAction Continue
    } else {
        Write-Warning "未找到隔离引擎日志: $logPath"
    }
    $env:APPDATA = $oldAppData
    if ($null -eq $oldLog) { Remove-Item Env:LOG_LEVEL -ErrorAction SilentlyContinue } else { $env:LOG_LEVEL = $oldLog }
    try {
        if ($hadRun) { Set-ItemProperty -Path $runKey -Name QuickCaps -Value $runValue -ErrorAction SilentlyContinue }
        else { Remove-ItemProperty -Path $runKey -Name QuickCaps -ErrorAction SilentlyContinue }
    } catch {}
    Start-Sleep -Milliseconds 350
    try { [ClipTxNative]::RestoreClipboard($clipBackup) } catch {
        Write-Warning "恢复测试前系统剪贴板失败，回退恢复文本: $($_.Exception.Message)"
        if ($null -ne $origClipText) { try { Set-Clipboard -Value $origClipText } catch {} }
    }
    Start-Sleep -Milliseconds 150
    Remove-Item -LiteralPath $script:TempRoot -Recurse -Force -ErrorAction SilentlyContinue
}
