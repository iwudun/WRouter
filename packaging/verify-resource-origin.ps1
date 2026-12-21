<#
.SYNOPSIS
  验证安装态的管理面能力契约确实来自安装包，且管理面不托管任何前端静态页面(P10 收口)。

.DESCRIPTION
  背景:后端 `Settings::from_env` 的 `capabilities_file` 默认值指向 `<repo_root>/contracts/...`
  —— 那是编译期常量 CARGO_MANIFEST_DIR 推出来的源码树路径。安装态机器上没有源码树 →
  能力契约会退到内联 fallback（缺少 `reliability` 等字段）。CPUI 桌面壳启动时会把
  `capabilities_file` 指向 exe 同级的随包契约文件。

  本脚本对**已安装**的程序做决定性验证:
    1. 启动已安装的 `wrouter-desktop.exe`（独立临时数据目录，不碰真实数据）；
    2. `/api/v1/health` 就绪后请求 `/api/v1/capabilities`:
       - 必须含 `"reliability"`（只有在真实契约文件里才有，内联 fallback 没有）；
    3. 管理面 `/` 必须返回 JSON 404，`/api/wr/session` 必须 404（无内置 Web 控制台）；
    4. 收尾结束进程并清理临时数据目录。

  用法:
    powershell -NoProfile -ExecutionPolicy Bypass -File packaging/verify-resource-origin.ps1 `
      -InstallDir <已安装目录>
#>

param(
  [Parameter(Mandatory = $true)][string]$InstallDir,
  [int]$TimeoutSeconds = 60
)

$ErrorActionPreference = "Stop"
$exe = Join-Path $InstallDir "wrouter-desktop.exe"
$contract = Join-Path $InstallDir "wrouter-capabilities.json"

$script:Failures = 0
function Check([bool]$ok, [string]$name, [string]$detail = "") {
  if ($ok) { Write-Host ("  PASS  " + $name + $(if ($detail) { "  ($detail)" } else { "" })) }
  else { $script:Failures += 1; Write-Host ("  FAIL  " + $name + $(if ($detail) { "  ($detail)" } else { "" })) }
}

if (-not (Test-Path $exe)) { Write-Error "已安装程序不存在: $exe"; exit 1 }
Check (Test-Path $contract) "随包能力契约文件存在" $contract

# 端口占用检查:必须确保 3462 上跑的是本脚本启动的那个实例。
$busy = Get-NetTCPConnection -LocalPort 3462 -State Listen -ErrorAction SilentlyContinue
if ($busy) { Write-Error "3462 已被占用(PID $($busy.OwningProcess)) —— 先停掉再跑。"; exit 1 }

# 独立临时数据目录,避免污染真实数据。
$dataDir = Join-Path ([System.IO.Path]::GetTempPath()) ("wrouter-origin-probe-" + [guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory -Path $dataDir -Force | Out-Null
$env:WROUTER_DATA_DIR = $dataDir
$env:WROUTER_DESKTOP_SKIP_AUTOSTART_SYNC = "1"

$app = $null
try {
  $app = Start-Process -FilePath $exe -PassThru
  $ready = $false
  for ($i = 0; $i -lt $TimeoutSeconds * 2; $i++) {
    Start-Sleep -Milliseconds 500
    try {
      $health = Invoke-RestMethod -Uri "http://127.0.0.1:3462/api/v1/health" -TimeoutSec 3
      if ($health.ok -eq $true) { $ready = $true; break }
    } catch { }
  }
  Check $ready "管理面就绪(/api/v1/health)"

  if ($ready) {
    $caps = Invoke-WebRequest -Uri "http://127.0.0.1:3462/api/v1/capabilities" -TimeoutSec 10 -UseBasicParsing
    Check ($caps.StatusCode -eq 200 -and $caps.Content -match '"reliability"') `
      "能力契约来自安装包(含仅契约文件才有的 reliability,非内联 fallback)" ("status=$($caps.StatusCode)")

    # 404 时 Invoke-WebRequest 会抛异常，改用 .NET 直接取状态码更稳。
    $resp = $null
    try {
      $req = [System.Net.HttpWebRequest]::Create("http://127.0.0.1:3462/")
      $req.Timeout = 5000
      $resp = $req.GetResponse()
    } catch [System.Net.WebException] {
      $resp = $_.Exception.Response
    }
    $code = if ($resp) { [int]$resp.StatusCode } else { 0 }
    $body = ""
    if ($resp -and $resp.GetResponseStream()) {
      $reader = New-Object System.IO.StreamReader($resp.GetResponseStream())
      $body = $reader.ReadToEnd()
    }
    Check ($code -eq 404 -and $body -match "Not Found") `
      "管理面 / 返回 JSON 404(无内置前端页面)" ("status=$code")

    $sessionCode = 0
    try {
      $req2 = [System.Net.HttpWebRequest]::Create("http://127.0.0.1:3462/api/wr/session")
      $req2.Timeout = 5000
      $resp2 = $req2.GetResponse()
      $sessionCode = [int]$resp2.StatusCode
    } catch [System.Net.WebException] {
      if ($_.Exception.Response) { $sessionCode = [int]$_.Exception.Response.StatusCode }
    }
    Check ($sessionCode -eq 404) "/api/wr/session 已移除(404)" ("status=$sessionCode")
  }
}
finally {
  if ($app) { Get-Process -Name "wrouter-desktop" -ErrorAction SilentlyContinue | Stop-Process -Force }
  Start-Sleep -Seconds 1
  Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue
}

Write-Host ""
if ($script:Failures -gt 0) { Write-Host "失败: $($script:Failures)"; exit 1 }
Write-Host "全部通过"
exit 0
