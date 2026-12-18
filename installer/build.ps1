# 一键构建安装包：release 构建 → 准备随包资源 → makensis
$ErrorActionPreference = 'Stop'
$installer = $PSScriptRoot                          # ...\quickcaps\installer
$repo = Split-Path -Parent $installer               # ...\quickcaps
$quickcapsRoot = Split-Path -Parent $repo             # ...\quickcaps

function Resolve-Makensis {
  if ($env:MAKENSIS) {
    if (-not (Test-Path -LiteralPath $env:MAKENSIS)) {
      throw "MAKENSIS 指向的文件不存在: $env:MAKENSIS"
    }
    return (Resolve-Path -LiteralPath $env:MAKENSIS).Path
  }
  $command = Get-Command makensis.exe -ErrorAction SilentlyContinue
  if ($command) { return $command.Source }
  $fallback = Join-Path $quickcapsRoot 'tools\nsis\Bin\makensis.exe'
  if (Test-Path -LiteralPath $fallback) { return $fallback }
  throw '未找到 makensis.exe：请将 NSIS 加入 PATH，或设置环境变量 MAKENSIS'
}

$nsis = Resolve-Makensis

Write-Host "== 1/4 关闭正在运行的实例 ==" -ForegroundColor Cyan
Get-Process QuickCaps, QuickCapsUI -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 700

Write-Host "== 2/4 release 构建 ==" -ForegroundColor Cyan
Push-Location $repo
try {
  cargo build --release --workspace
  if ($LASTEXITCODE -ne 0) { throw "cargo build 失败" }
} finally {
  Pop-Location
}

Write-Host "== 3/4 准备随包资源 ==" -ForegroundColor Cyan
$schemes = Join-Path $installer 'schemes'
New-Item -ItemType Directory -Force -Path $schemes | Out-Null
# 随包方案只取仓库内的文件；不能把构建机上 %APPDATA%\QuickCaps\keymap.jsonc
# 复制进来，否则会篡改受版本控制的资源，并可能把个人配置或坏配置带进安装包。
if (-not (Get-ChildItem -LiteralPath $schemes -Filter '*.jsonc' -File)) {
  throw '缺少随包方案: installer\schemes\*.jsonc'
}
# QuickCaps.nsi 会把两份说明一起打进安装包，并按安装语言打开对应文件。
$usageGuides = @('使用说明.txt', 'Usage.en.txt')
foreach ($guide in $usageGuides) {
  $guidePath = Join-Path $installer $guide
  if (-not (Test-Path -LiteralPath $guidePath)) { throw "缺少随包说明文件: $guide" }
}
Write-Host ("  随包说明: " + ($usageGuides -join ', ')) -ForegroundColor Gray
Get-ChildItem (Join-Path $repo 'target\release\QuickCaps.exe'), (Join-Path $repo 'target\release\QuickCapsUI.exe') |
  Select-Object Name, @{n = 'MB'; e = { [math]::Round($_.Length / 1MB, 2) } } | Format-Table -AutoSize

Write-Host "== 4/4 makensis ==" -ForegroundColor Cyan
Write-Host "  编译器: $nsis" -ForegroundColor Gray
$outDir = Join-Path $repo 'dist'
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
Push-Location $installer
try {
  # NSIS 靠字面量节名 "Uninstall" 识别卸载节。若把它本地化成 $(...)，安装器会把
  # 卸载节当普通安装节执行，装完立即删文件/注册表并追问是否删除用户数据。
  $nsiText = Get-Content -LiteralPath 'QuickCaps.nsi' -Raw -Encoding UTF8
  if ($nsiText -notmatch '(?m)^\s*Section\s+"Uninstall"\s*$') {
    throw 'QuickCaps.nsi 缺少保留节名 Section "Uninstall"（不能本地化该节名）'
  }
  & $nsis /V2 QuickCaps.nsi
  if ($LASTEXITCODE -ne 0) { throw "makensis 失败" }
} finally {
  Pop-Location
}

$out = Join-Path $outDir 'QuickCaps-1.0.0-setup.exe'
if (-not (Test-Path $out)) { throw '安装包没有生成' }
Get-Item $out | Select-Object FullName, @{n = 'MB'; e = { [math]::Round($_.Length / 1MB, 2) } }, LastWriteTime | Format-List
