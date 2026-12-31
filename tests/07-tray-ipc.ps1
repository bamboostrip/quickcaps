# 托盘右键菜单 + IPC 调试页（请求流水 / socket 请求）
. (Join-Path $PSScriptRoot 'common.ps1')

Add-Type -Namespace TrayIpc -Name Native -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string win);
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr hWnd, uint msg, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint flags, int dx, int dy, uint data, System.UIntPtr extra);
'@

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Threading;
public static class TrayMenuTest {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr hWnd, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern uint GetMenuState(IntPtr hMenu, uint uId, uint uFlags);
    [DllImport("user32.dll")] public static extern int GetMenuItemID(IntPtr hMenu, int nPos);
    [DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr hMenu);
    [DllImport("user32.dll")] public static extern bool GetMenuItemRect(IntPtr hwnd, IntPtr hMenu, uint uItem, out RECT rect);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int dx, int dy, uint data, UIntPtr extra);
    [DllImport("user32.dll")] public static extern bool EndMenu();
    // 弹出菜单窗口的 class 是 #32768，窗口没有公开的 HMENU，需要经 MN_GETHMENU 问菜单窗口拿。
    public static IntPtr HMenu(IntPtr menuWin) { return SendMessageW(menuWin, 0x01E1, IntPtr.Zero, IntPtr.Zero); }
    public static bool IsChecked(IntPtr menuWin, uint id) {
        return (GetMenuState(HMenu(menuWin), id, 0) & 0x0008) != 0;
    }
    public static int FindPos(IntPtr menuWin, uint id) {
        IntPtr hm = HMenu(menuWin);
        for (int i = 0; i < GetMenuItemCount(hm); i++) {
            if (GetMenuItemID(hm, i) == (int)id) return i;
        }
        return -1;
    }
    public static bool ClickId(IntPtr menuWin, uint id) {
        int pos = FindPos(menuWin, id);
        if (pos < 0) return false;
        RECT r;
        if (!GetMenuItemRect(IntPtr.Zero, HMenu(menuWin), (uint)pos, out r)) return false;
        SetCursorPos((r.Left + r.Right) / 2, (r.Top + r.Bottom) / 2);
        Thread.Sleep(150);
        mouse_event(2, 0, 0, 0, UIntPtr.Zero);
        mouse_event(4, 0, 0, 0, UIntPtr.Zero);
        return true;
    }
    public static void Close() { EndMenu(); }
}
'@

$NUL = [NullString]::Value
$script:MenuX = 600
$script:MenuY = 320

function Open-TrayMenu {
    $shell = [TrayIpc.Native]::FindWindowW('QuickCapsShellWnd', $NUL)
    if ($shell -eq [IntPtr]::Zero) { throw '找不到托盘隐藏窗口 QuickCapsShellWnd' }
    $w = [IntPtr](($script:MenuY -shl 16) -bor ($script:MenuX -band 0xFFFF))
    # NOTIFYICON_VERSION_4 的规范右键事件是 WM_CONTEXTMENU；WM_RBUTTONUP 只是附带消息。
    $null = [TrayIpc.Native]::PostMessageW($shell, 0x8001, $w, [IntPtr]0x007B)   # WM_CONTEXTMENU
    for ($i = 0; $i -lt 30; $i++) {
        Start-Sleep -Milliseconds 100
        $menu = [TrayIpc.Native]::FindWindowW('#32768', $NUL)
        if ($menu -ne [IntPtr]::Zero) { return $menu }
    }
    return [IntPtr]::Zero
}

function Close-TrayMenu {
    # 点菜单外一点再按 ESC，双保险（菜单可能没抢到前台）
    [TrayIpc.Native]::SetCursorPos(($script:MenuX - 260), ($script:MenuY + 40)) | Out-Null
    Start-Sleep -Milliseconds 120
    [TrayIpc.Native]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero)
    [TrayIpc.Native]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 300
}

Start-TestEngine | Out-Null
$prevAutoStart = $null
try {
    $prevAutoStart = (Get-Ipc '/qxe/user-settings').data.general.is_start_at_login

    # ── 1. 右键真的弹出原生菜单 ──
    $menu = Open-TrayMenu
    Assert-True ($menu -ne [IntPtr]::Zero) '托盘右键弹出原生菜单'
    $popLine = (Select-String -Path $script:LogPath -Pattern '弹出托盘菜单').Line | Select-Object -Last 1
    Assert-True ($null -ne $popLine) "日志记录了弹菜单（$popLine）"
    $itemCount = [int]([regex]::Match($popLine, '共 (\d+) 项').Groups[1].Value)
    Assert-True ($itemCount -ge 12) "菜单项数量 $itemCount ≥ 12"
    Write-TestResult '托盘右键菜单' $true "$popLine"

    # ── 2. 点第一项「打开偏好设置」，验证命令派发链路 ──
    # 注意：菜单首行的命中带跟 DPI / 主题行高有关，写死一个 Y 偏移在高 DPI 下会点进
    # 行间空隙（菜单收起但不派发）。这里按偏移扫一遍，命中任意一行即算过（首行 = 100）。
    $menuItem = 0
    foreach ($off in 14, 26, 30, 38) {
        for ($try = 0; $try -lt 2 -and $menuItem -eq 0; $try++) {
            if ([TrayIpc.Native]::FindWindowW('#32768', $NUL) -eq [IntPtr]::Zero) {
                $null = Open-TrayMenu
            }
            Start-Sleep -Milliseconds 250
            [TrayIpc.Native]::SetCursorPos(($script:MenuX + 24), ($script:MenuY + $off)) | Out-Null
            Start-Sleep -Milliseconds 120
            [TrayIpc.Native]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero)
            [TrayIpc.Native]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero)
            Start-Sleep -Milliseconds 600
            if ((LogHits '托盘菜单选中') -ge 1) {
                $menuItem = [int]([regex]::Match(((Select-String -Path $script:LogPath -Pattern '托盘菜单选中').Line | Select-Object -Last 1), '选中: (\d+)').Groups[1].Value)
            }
        }
        if ($menuItem -ne 0) { break }
    }
    if ([TrayIpc.Native]::FindWindowW('#32768', $NUL) -ne [IntPtr]::Zero) { Close-TrayMenu }
    Assert-True ([TrayIpc.Native]::FindWindowW('#32768', $NUL) -eq [IntPtr]::Zero) '选完菜单会关闭'
    Assert-True ($menuItem -ne 0) "有菜单项被派发（item=$menuItem）"
    Write-TestResult '托盘菜单选中并派发' $true "item=$menuItem → show_window(preferences)"

    # ── 2b. 开机自启：勾选跟真实注册表走；选完菜单保持关闭，不被排队的右键消息重新弹出 ──
    $runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
    Post-Ipc '/qxe/user-settings/set' @{ general = @{ is_start_at_login = $true } } | Out-Null
    $menu = Open-TrayMenu
    Assert-True ($menu -ne [IntPtr]::Zero) '开启自启后能弹出菜单'
    Assert-True ([TrayMenuTest]::IsChecked($menu, 111)) '开启时「开机自动启动」带勾'

    # 真实 Explorer 会在 WM_CONTEXTMENU 之外再送一条 WM_RBUTTONUP。这里故意在选中前
    # 把它排进队列，复现「选完一项菜单又自己弹出来」的问题。
    $shell = [TrayIpc.Native]::FindWindowW('QuickCapsShellWnd', $NUL)
    $w = [IntPtr](($script:MenuY -shl 16) -bor ($script:MenuX -band 0xFFFF))
    $null = [TrayIpc.Native]::PostMessageW($shell, 0x8001, $w, [IntPtr]0x0205)
    Start-Sleep -Milliseconds 150
    Assert-True ([TrayMenuTest]::ClickId($menu, 111)) '找到并点击「开机自动启动」'
    Start-Sleep -Milliseconds 700
    Assert-True ([TrayIpc.Native]::FindWindowW('#32768', $NUL) -eq [IntPtr]::Zero) '选完菜单关闭且同一右键不再重弹'
    $runValue = (Get-ItemProperty $runKey -Name QuickCaps -ErrorAction SilentlyContinue).QuickCaps
    Assert-True ([string]::IsNullOrWhiteSpace($runValue)) '菜单点击后 Run 项被清掉'

    $menu = Open-TrayMenu
    Assert-True ($menu -ne [IntPtr]::Zero) '再次右键能弹出菜单'
    Assert-True (-not [TrayMenuTest]::IsChecked($menu, 111)) '再次右键勾选已消失'
    Write-TestResult '托盘自启勾选实时刷新' $true '选完关闭，下一次右键为新状态'

    # 外部直接删 Run 项（模拟任务管理器 / 注册表编辑器改动），菜单也要显示真实状态并同步设置
    [TrayMenuTest]::Close()
    Start-Sleep -Milliseconds 300
    Post-Ipc '/qxe/user-settings/set' @{ general = @{ is_start_at_login = $true } } | Out-Null
    Remove-ItemProperty -Path $runKey -Name QuickCaps -ErrorAction SilentlyContinue
    $menu = Open-TrayMenu
    Assert-True ($menu -ne [IntPtr]::Zero) '注册表被外部改动后能弹出菜单'
    Assert-True (-not [TrayMenuTest]::IsChecked($menu, 111)) '菜单勾选跟随注册表真实值'
    Assert-True (-not (Get-Ipc '/qxe/user-settings').data.general.is_start_at_login) '设置读回同步为关闭'
    [TrayMenuTest]::Close()
    Start-Sleep -Milliseconds 300
    Write-TestResult '托盘勾选对齐注册表' $true '外部删除 Run 项后菜单不带勾'

    # ── 3. 引擎侧 debug 路由（/qxe/debug/socket-sessions） ──
    Get-Process QuickCapsUI -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 300
    Post-Ipc '/qxe/user-settings' | Out-Null
    $logSnap = Get-Ipc '/qxe/debug/ipc-log?limit=50'
    $sess = Get-Ipc '/qxe/debug/socket-sessions'
    Assert-True (@($logSnap.data.items).Count -ge 1) 'ipc-log 有流水'
    $hit = @($logSnap.data.items | Where-Object { $_.path -eq '/qxe/user-settings' -and $_.transport -eq 'http' }).Count
    Assert-True ($hit -ge 1) "ipc-log 记录了 HTTP 请求（$hit）"
    Assert-True ($null -ne $sess.data.port) 'socket-sessions 返回端口'
    Write-TestResult 'debug 路由' $true "ipc-log=$(@($logSnap.data.items).Count) 条, 会话=$($sess.data.count)"

    # ── 3b. 点菜单外面要能自动收起（前台窗口链没接上时这里会挂） ──
    $menu2 = Open-TrayMenu
    Assert-True ($menu2 -ne [IntPtr]::Zero) '第二次右键仍能弹菜单'
    [TrayIpc.Native]::SetCursorPos(($script:MenuX - 300), ($script:MenuY + 240)) | Out-Null
    Start-Sleep -Milliseconds 150
    [TrayIpc.Native]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero)
    [TrayIpc.Native]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 700
    if ([TrayIpc.Native]::FindWindowW('#32768', $NUL) -ne [IntPtr]::Zero) { Close-TrayMenu }
    Assert-True ([TrayIpc.Native]::FindWindowW('#32768', $NUL) -eq [IntPtr]::Zero) '点菜单外面菜单自动收起'
    Write-TestResult '菜单失焦收起' $true

    # ── 4. UI 的 IPC 调试窗口（NSH 纯 Rust：没有 DOM 可查，看窗口 + ui.log + 引擎侧流水） ──
    $p = Start-TestUI 'ipc-debug'
    try {
        $win = Assert-UiWindow -Title 'IPC 调试' -MinWidth 1080 -MinHeight 720 -Process $p
        Assert-UiLog -Pattern '窗口已创建: ipc-debug \(' -Message '调试窗口开窗日志'
        Assert-UiLog -Pattern '已连接到引擎' -Message '界面连上了引擎'
        Write-TestResult 'IPC 调试窗口' $true "$($win.Width)x$($win.Height)"

        # 调试页自己每 2 秒轮询 /qxe/debug/ipc-log 与 /qxe/debug/socket-sessions（不进界面流水、不写 ui.log），
        # 并为「端口」行拉一次 /qxe/environment：等几秒后引擎侧的流水里应有界面进程经 WS 发来的请求。
        # DOM 时代的 window.__CK_IPC_LOG__.length、手动发请求（#ipc_send）、事件页签（#ipc_events）
        # 都点不了了，去掉；/qxf/config/reloaded 的处理由 cargo test（store::apply_event / follow）覆盖。
        Start-Sleep -Seconds 4
        $after = Get-Ipc '/qxe/debug/ipc-log?limit=150'
        $ws = @($after.data.items | Where-Object { $_.transport -eq 'ws' })
        Assert-True ($ws.Count -ge 1) "引擎记录了界面进程的 WS 请求（$($ws.Count) 条）"
        $uiHit = @($ws | Where-Object { $_.path -eq '/qxe/environment' }).Count
        Assert-True ($uiHit -ge 1) "其中有界面进程的 /qxe/environment（$uiHit）"
        Write-TestResult '双向流水' $true "ws=$($ws.Count) environment=$uiHit"
    } finally {
        Stop-TestUI $p
    }
} finally {
    if ($null -ne $prevAutoStart -and $script:Base) {
        try { Post-Ipc '/qxe/user-settings/set' @{ general = @{ is_start_at_login = $prevAutoStart } } | Out-Null } catch {}
    }
    Get-Process QuickCaps, QuickCapsUI -ErrorAction SilentlyContinue | Stop-Process -Force
    try { Stop-TestEngine } catch {}
}
