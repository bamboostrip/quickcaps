# UI 冒烟测试：12 个窗口逐个开（NSH 纯 Rust 界面，QuickCapsUI.exe）
#
# 没有 web view 就没有 DOM 可查：Tauri 时代靠 CDP 做的检查——读侧栏文字、点主题按钮、验证 localStorage、
# 从高级页打开 IPC 调试——都做不了了。那些交互逻辑（主题切换、暂停 / 退出按钮、各标签页的表单）由
# cargo test 里的 nsh_testing headless 测试覆盖（crates/ck-ui/src/windows/** 的 #[cfg(test)]），
# run-all.ps1 的 01-unit.ps1 会跑。这里只看界面进程真正开出来的东西：
#   1. 窗口：EnumWindows 找到标题正确的可见窗口，外框尺寸不小于 src/windows/mod.rs 的内容尺寸；
#   2. ui.log：窗口已创建: <name>、已连接到引擎；
#   3. 浮层（hud / toast / which-key）与 activate:false 的面板（速查表 / 剪贴板历史 / 键盘图）不抢前台。
. (Join-Path $PSScriptRoot 'common.ps1')

# 注册表顺序（src/windows/mod.rs WINDOWS）：zh-CN 标题、内容尺寸（外框只会更大）、是否不该抢前台
$windows = @(
    @{ Name = 'preferences'; Title = '快键 QuickCaps 偏好设置'; W = 1000; H = 700 }
    @{ Name = 'cheat-sheet'; Title = '快捷键速查表';       W = 860;  H = 620; NoFocus = $true }
    @{ Name = 'edit-keymap';  Title = '编辑键位';           W = 760;  H = 640 }
    @{ Name = 'clipboard';    Title = '剪贴板历史';         W = 460;  H = 560; NoFocus = $true }
    @{ Name = 'app-info';     Title = '关于 快键 QuickCaps'; W = 460; H = 420 }
    @{ Name = 'hud';          Title = 'HUD';                W = 320;  H = 72;  NoFocus = $true }
    @{ Name = 'toast';        Title = 'Toast';              W = 360;  H = 84;  NoFocus = $true }
    @{ Name = 'keyboard-map'; Title = '键盘图';             W = 900;  H = 560; NoFocus = $true }
    @{ Name = 'command-pad';  Title = '命令面板';           W = 680;  H = 520 }
    @{ Name = 'ipc-debug';    Title = 'IPC 调试';           W = 1080; H = 720 }
    @{ Name = 'which-key';    Title = 'which-key';          W = 460;  H = 300; NoFocus = $true }
    @{ Name = 'apps';         Title = '应用规则';           W = 860;  H = 660 }
)

Start-TestEngine | Out-Null
$failed = @()
try {
    foreach ($w in $windows) {
        $p = $null
        try {
            if ($w.NoFocus) {
                $p = Test-ForegroundUnchanged -Body { Start-TestUI $w.Name } -Message "$($w.Name) 显示时抢了前台窗口"
            } else {
                $p = Start-TestUI $w.Name
            }
            $win = Assert-UiWindow -Title $w.Title -MinWidth $w.W -MinHeight $w.H -Process $p
            Assert-UiLog -Pattern ('窗口已创建: ' + [regex]::Escape($w.Name) + ' \(') -Message '开窗日志'
            Assert-UiLog -Pattern '已连接到引擎' -Message '界面连上了测试引擎'
            Assert-True (@(Get-UiWindows $p).Count -eq 1) "只开了一个可见窗口（$($w.Name)）"
            Write-TestResult "UI 窗口 $($w.Name)" $true "$($win.Width)x$($win.Height) class=$($win.Class)"
        } catch {
            $failed += "$($w.Name): $_"
            Write-TestResult "UI 窗口 $($w.Name)" $false $_
        } finally {
            Stop-TestUI $p
            Start-Sleep -Milliseconds 300
        }
    }
} finally {
    Stop-TestEngine
}
if ($failed.Count) { throw "UI 冒烟测试失败 $($failed.Count) 项：`n$($failed -join "`n")" }