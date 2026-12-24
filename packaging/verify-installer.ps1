<#
.SYNOPSIS
  WRouter Windows 安装包实测（P10 收口版：CPUI 桌面壳 + 无内置前端静态托管）。

.DESCRIPTION
  对 NSIS 安装器做端到端静默验证:

    1. 静默安装到指定目录(NSIS `/S` + `/D=`)
    2. 核查安装产物:主程序 / 卸载器 / 随包能力契约；确认无 frontend\ 目录、无 VC 运行库 DLL
    3. 核查快捷方式:开始菜单 + 桌面
    4. 核查注册表:HKCU 卸载项
    5. 启动已安装的程序 → 等管理面 `/api/v1/health` 就绪 → 读 `<data>\auth_token` →
       调 getAppInfo / getConfig，断言版本号与既有配置可读；
       断言管理面 `/` 为 JSON 404(无 Web 控制台)、`/api/wr/session` 为 404、
       能力契约含 `reliability`(来自随包文件而非内联 fallback)
    6. 采集进程树 RSS(仅 wrouter-desktop.exe 自身)
    7. 关闭程序 → 静默卸载 → 核查程序文件 / 快捷方式 / 注册表已清干净,
       且用户数据目录(默认 %APPDATA%\WRouter\data)保留

  所有校验点逐条输出 PASS/FAIL,最后汇总。失败即退出码 1。

.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File packaging/verify-installer.ps1 `
    -InstallerPath build/dist/release-v0.3.2/wrouter-desktop-0.3.2-x64-setup.exe

.NOTES
  版本号断言从**安装包文件名**推导(wrouter-desktop-<ver>-x64-setup.exe),不写死 ——
  写死会让每次升版都必须改脚本,漏改就变成一条假 FAIL。
#>

param(
  [Parameter(Mandatory = $true)][string]$InstallerPath,
  [string]$InstallDir = "",
  [switch]$SkipUninstall
)

$ErrorActionPreference = "Stop"
$script:Failures = 0
$script:Passes = 0

function Pass([string]$name, [string]$detail = "") {
  $script:Passes += 1
  Write-Host ("  PASS  " + $name + $(if ($detail) { "  ($detail)" } else { "" }))
}

function Fail([string]$name, [string]$detail = "") {
  $script:Failures += 1
  Write-Host ("  FAIL  " + $name + $(if ($detail) { "  ($detail)" } else { "" }))
}

function Check([bool]$ok, [string]$name, [string]$detail = "") {
  if ($ok) { Pass $name $detail } else { Fail $name $detail }
}

# 取 HTTP 状态码与响应体(不因 4xx/5xx 抛终止错误)。
function Get-Http([string]$url) {
  $code = 0
  $body = ""
  try {
    $req = [System.Net.HttpWebRequest]::Create($url)
    $req.Timeout = 5000
    $resp = $req.GetResponse()
    $code = [int]$resp.StatusCode
    $reader = New-Object System.IO.StreamReader($resp.GetResponseStream())
    $body = $reader.ReadToEnd()
    $resp.Close()
  } catch [System.Net.WebException] {
    if ($_.Exception.Response) {
      $resp = $_.Exception.Response
      $code = [int]$resp.StatusCode
      if ($resp.GetResponseStream()) {
        $reader = New-Object System.IO.StreamReader($resp.GetResponseStream())
        $body = $reader.ReadToEnd()
      }
    }
  } catch { }
  return @{ Status = $code; Body = $body }
}

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$Installer = (Resolve-Path $InstallerPath).Path
if (-not $InstallDir) {
  $InstallDir = Join-Path $env:TEMP ("wrouter-install-test-" + (Get-Date -Format "yyyyMMddHHmmss"))
}

Write-Host "=============================================="
Write-Host " WRouter 安装包实测"
Write-Host " installer : $Installer"
Write-Host " target dir: $InstallDir"
Write-Host "=============================================="

$portBusy = Get-NetTCPConnection -LocalPort 3462 -State Listen -ErrorAction SilentlyContinue
if ($portBusy) {
  Write-Host "  WARN  3462 已被占用:$($portBusy.OwningProcess) —— 先停掉再跑本脚本。"
  exit 1
}

$dataDir = Join-Path $env:APPDATA "WRouter\data"
$tokenFile = Join-Path $dataDir "auth_token"

# ---------------------------------------------------------------------------
# 1. 静默安装
# ---------------------------------------------------------------------------
Write-Host ""
Write-Host "=== 1. 静默安装 ==="
if (Test-Path $InstallDir) { Remove-Item -Recurse -Force $InstallDir }
# NSIS: /S 静默;/D=<dir> 指定安装目录,必须是最后一个参数且不能带引号。
$proc = Start-Process -FilePath $Installer -ArgumentList "/S", "/D=$InstallDir" -PassThru -Wait
Check ($proc.ExitCode -eq 0) "安装器退出码 0" ("exit=$($proc.ExitCode)")
if ($proc.ExitCode -ne 0) { exit 1 }

$exe = Join-Path $InstallDir "wrouter-desktop.exe"
$uninstaller = Join-Path $InstallDir "uninstall.exe"
$capFile = Join-Path $InstallDir "wrouter-capabilities.json"
Check (Test-Path $exe) "主程序已安装" $exe
Check (Test-Path $uninstaller) "卸载器已安装" $uninstaller
Check (Test-Path $capFile) "随包能力契约已安装" $capFile
Check (-not (Test-Path (Join-Path $InstallDir "frontend"))) "不含旧 frontend\ 静态前端目录"
$vcDlls = @(Get-ChildItem $InstallDir -Filter "*.dll" -ErrorAction SilentlyContinue |
  Where-Object { $_.Name -match "^(msvcp|vcruntime|concrt|vccorlib)140" })
Check ($vcDlls.Count -eq 0) "不携带 VC 运行库 DLL" ("count=$($vcDlls.Count)")

# ---------------------------------------------------------------------------
# 2. 快捷方式
# ---------------------------------------------------------------------------
Write-Host ""
Write-Host "=== 2. 快捷方式 ==="
$startMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\WRouter"
$startLnk = Join-Path $startMenu "WRouter.lnk"
Check (Test-Path $startLnk) "开始菜单快捷方式" $startLnk
$desktopDir = [Environment]::GetFolderPath("Desktop")
$desktopLnk = Join-Path $desktopDir "WRouter.lnk"
Check (Test-Path $desktopLnk) "桌面快捷方式" $desktopLnk

# ---------------------------------------------------------------------------
# 3. 注册表(卸载项)
# ---------------------------------------------------------------------------
Write-Host ""
Write-Host "=== 3. 注册表 ==="
$uninstallKey = Get-ChildItem "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall" -ErrorAction SilentlyContinue |
  Where-Object { $_.PSChildName -like "WRouter*" } |
  Select-Object -First 1
Check ($null -ne $uninstallKey) "HKCU 卸载项存在" $(if ($uninstallKey) { $uninstallKey.PSChildName } else { "" })
if ($uninstallKey) {
  $props = Get-ItemProperty $uninstallKey.PSPath
  $expectedVersion = $null
  if ($InstallerPath -match 'wrouter-desktop-([0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.]+)?)-x64-setup\.exe$') {
    $expectedVersion = $Matches[1]
  }
  if ($expectedVersion) {
    Check ($props.DisplayVersion -eq $expectedVersion) "卸载项 DisplayVersion=$expectedVersion" ("got=$($props.DisplayVersion)")
  }
  Check ($props.InstallLocation -eq ('"' + $InstallDir + '"')) "卸载项 InstallLocation 指向安装目录" ("got=$($props.InstallLocation)")
  Check ($props.MainBinaryName -eq "wrouter-desktop.exe") "卸载项 MainBinaryName 正确" ("got=$($props.MainBinaryName)")
}

# ---------------------------------------------------------------------------
# 4. 启动 → 管理面可用 → 数据目录可读
# ---------------------------------------------------------------------------
Write-Host ""
Write-Host "=== 4. 启动与管理 API ==="
$app = Start-Process -FilePath $exe -PassThru
$ready = $false
for ($i = 0; $i -lt 120; $i++) {
  Start-Sleep -Milliseconds 500
  $h = Get-Http "http://127.0.0.1:3462/api/v1/health"
  if ($h.Status -eq 200 -and $h.Body -match '"ok":true') { $ready = $true; break }
}
Check $ready "管理面就绪(/api/v1/health)" "127.0.0.1:3462"

$token = ""
if (Test-Path $tokenFile) { $token = (Get-Content $tokenFile -Raw).Trim() }
Check (-not [string]::IsNullOrWhiteSpace($token)) "auth_token 已就位" $(if ($token) { "长度 $($token.Length)" } else { "" })

if ($ready -and $token) {
  $headers = @{ "x-wrouter-web-auth" = $token }
  $info = Invoke-RestMethod -Method Post -Uri "http://127.0.0.1:3462/api/wr/rpc" `
    -Headers $headers -ContentType "application/json" `
    -Body '{"method":"getAppInfo","args":[]}' -TimeoutSec 10
  Check ($info.ok -eq $true) "getAppInfo RPC 可用"
  $version = $info.value.version
  # 期望版本从安装包文件名推导(wrouter-desktop-<ver>-x64-setup.exe),不写死。
  $expectedVersion = $null
  if ($InstallerPath -match 'wrouter-desktop-([0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.]+)?)-x64-setup\.exe$') {
    $expectedVersion = $Matches[1]
  }
  if ($expectedVersion) {
    Check ($version -eq $expectedVersion) "版本号为 $expectedVersion" ("got=$version")
  } else {
    Check ($true) "版本号已读取(未从文件名解析出期望值,跳过比对)" ("got=$version")
  }

  $cfg = Invoke-RestMethod -Method Post -Uri "http://127.0.0.1:3462/api/wr/rpc" `
    -Headers $headers -ContentType "application/json" `
    -Body '{"method":"getConfig","args":[]}' -TimeoutSec 10
  Check ($cfg.ok -eq $true) "getConfig RPC 可用(既有配置可读)"
  Check ($null -ne $cfg.value) "配置内容非空" ("providers=$(@($cfg.value.providers).Count)")

  # 管理面无内置前端：根路径与 session 均为 404；能力契约来自随包文件。
  $root = Get-Http "http://127.0.0.1:3462/"
  Check ($root.Status -eq 404 -and $root.Body -match "Not Found") "管理面 / 返回 JSON 404(无静态页面)" ("status=$($root.Status)")
  $session = Get-Http "http://127.0.0.1:3462/api/wr/session"
  Check ($session.Status -eq 404) "/api/wr/session 已移除(404)" ("status=$($session.Status)")
  $caps = Get-Http "http://127.0.0.1:3462/api/v1/capabilities"
  Check ($caps.Status -eq 200 -and $caps.Body -match '"reliability"') `
    "能力契约来自随包文件(含 reliability)" ("status=$($caps.Status)")
}

Check (Test-Path $dataDir) "数据目录位于 %APPDATA%\WRouter\data" $dataDir
Check (Test-Path (Join-Path $dataDir "config.sqlite")) "config.sqlite 已就位"
Check (Test-Path $tokenFile) "auth_token 已就位"

# ---------------------------------------------------------------------------
# 5. 进程树 RSS
# ---------------------------------------------------------------------------
Write-Host ""
Write-Host "=== 5. 内存占用(RSS) ==="
Start-Sleep -Seconds 3
$all = Get-CimInstance Win32_Process -ErrorAction SilentlyContinue
$roots = @($all | Where-Object { $_.Name -eq "wrouter-desktop.exe" })
$tree = New-Object System.Collections.Generic.HashSet[int]
foreach ($r in $roots) { [void]$tree.Add([int]$r.ProcessId) }
$changed = $true
while ($changed) {
  $changed = $false
  foreach ($p in $all) {
    if ($tree.Contains([int]$p.ParentProcessId) -and -not $tree.Contains([int]$p.ProcessId)) {
      [void]$tree.Add([int]$p.ProcessId)
      $changed = $true
    }
  }
}
$treeProcs = @($all | Where-Object { $tree.Contains([int]$_.ProcessId) })
$totalRss = 0
foreach ($p in $treeProcs) { $totalRss += [double]$p.WorkingSetSize }
Write-Host ("  进程树: wrouter-desktop.exe x$($roots.Count)")
Write-Host ("  进程树 RSS 合计: {0:N1} MB" -f ($totalRss / 1MB))

# ---------------------------------------------------------------------------
# 6. 关闭 + 卸载
# ---------------------------------------------------------------------------
Write-Host ""
Write-Host "=== 6. 关闭并卸载 ==="
Get-Process -Name "wrouter-desktop" -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Seconds 2

if (-not $SkipUninstall) {
  if (Test-Path $uninstaller) {
    $u = Start-Process -FilePath $uninstaller -ArgumentList "/S" -PassThru -Wait
    Check ($u.ExitCode -eq 0) "卸载器退出码 0" ("exit=$($u.ExitCode)")
    Start-Sleep -Seconds 2
  }
  Check (-not (Test-Path $exe)) "安装目录主程序已清除"
  Check (-not (Test-Path $capFile)) "随包能力契约已清除"
  Check (-not (Test-Path $startLnk)) "开始菜单快捷方式已清除"
  Check (-not (Test-Path $desktopLnk)) "桌面快捷方式已清除"
  $left = Get-ChildItem "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall" -ErrorAction SilentlyContinue |
    Where-Object { $_.PSChildName -like "WRouter*" } | Select-Object -First 1
  Check ($null -eq $left) "注册表卸载项已清除"
  Check (Test-Path $dataDir) "用户数据目录保留(不随卸载删除)"
}

# ---------------------------------------------------------------------------
# 汇总
# ---------------------------------------------------------------------------
Write-Host ""
Write-Host "=============================================="
Write-Host (" 通过: $script:Passes   失败: $script:Failures")
Write-Host "=============================================="
if ($script:Failures -gt 0) { exit 1 }
exit 0
