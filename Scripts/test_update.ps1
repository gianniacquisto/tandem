# Tests for `tandem update` on Windows (TAN-969), run under Windows PowerShell 5.1
# by the build-archive action's Windows leg, after test_install.ps1. That leg holds the
# only Windows binary stamped with a release version, and `tandem update` refuses
# on one built from source, so this is the one place the whole verb runs.
#
# The release is a local HTTP server on loopback (TANDEM_BASE_URL) that serves
# the zip the job just packaged and a SHA256SUMS for it. The binary under test is
# a copy of the zip's tandem.exe in a scratch folder, running a `tandem serve` on
# a scratch TANDEM_HOME while it is replaced. Every process it starts is stopped,
# and the user PATH is not touched.
#
# Usage: Scripts/test_update.ps1 -Archive <tandem-X.Y.Z-windows-x86_64.zip> -Version <X.Y.Z>
param(
  [Parameter(Mandatory = $true)][string]$Archive,
  [Parameter(Mandatory = $true)][string]$Version
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
Add-Type -AssemblyName System.IO.Compression.FileSystem

$archivePath = (Resolve-Path $Archive).Path
$archiveName = Split-Path -Leaf $archivePath
$root = Join-Path ([IO.Path]::GetTempPath()) ('tandem-test-update-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root | Out-Null

$script:pass = 0
$script:fail = 0
function Ok([string]$Name) { $script:pass++; Write-Host "ok: $Name" }
function No([string]$Name) { $script:fail++; Write-Host "NOT OK: $Name" }
function Check([bool]$Cond, [string]$Name) { if ($Cond) { Ok $Name } else { No $Name } }

function Sha([string]$Path) { (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash.ToLower() }

# A free loopback port: bind port 0, read it, release it.
function Get-FreePort {
  $listener = New-Object Net.Sockets.TcpListener([Net.IPAddress]::Loopback, 0)
  $listener.Start()
  $port = $listener.LocalEndpoint.Port
  $listener.Stop()
  return $port
}

# Run the tandem.exe under test to its end; its stdout, stderr and exit code.
function Invoke-Tandem([string[]]$Arguments) {
  $out = Join-Path $root 'run.out'
  $err = Join-Path $root 'run.err'
  Remove-Item -LiteralPath $out, $err -ErrorAction SilentlyContinue
  $process = Start-Process -FilePath $exe -ArgumentList $Arguments -NoNewWindow -Wait -PassThru `
    -RedirectStandardOutput $out -RedirectStandardError $err
  return [pscustomobject]@{
    Code = $process.ExitCode
    Out = [string](Get-Content -LiteralPath $out -Raw)
    Err = [string](Get-Content -LiteralPath $err -Raw)
  }
}

# The `.old` files `tandem update` leaves beside the binary.
function Get-Leftovers {
  @(Get-ChildItem -LiteralPath $work -File | Where-Object { $_.Name -match '^tandem\.exe\.[0-9a-f]{16}\.old$' })
}

function Test-Health([string]$Address) {
  try { return ((Invoke-WebRequest -Uri "$Address/health" -UseBasicParsing).StatusCode -eq 200) } catch { return $false }
}

$savedEnv = @{}
foreach ($k in 'TANDEM_BASE_URL', 'TANDEM_HOME', 'TANDEM_NO_UPDATE_CHECK') {
  $savedEnv[$k] = [Environment]::GetEnvironmentVariable($k, 'Process')
}
$web = $null
$serve = $null
try {
  # --- The binary under test: a copy of the release's tandem.exe ---
  $work = Join-Path $root 'bin'
  New-Item -ItemType Directory -Path $work | Out-Null
  $exe = Join-Path $work 'tandem.exe'
  $zip = [IO.Compression.ZipFile]::OpenRead($archivePath)
  try {
    $entry = $zip.Entries | Where-Object { $_.FullName -ceq 'tandem.exe' } | Select-Object -First 1
    [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $exe)
  } finally { $zip.Dispose() }
  $refHash = Sha $exe

  # --- The release: the zip and a SHA256SUMS that also lists a file never downloaded ---
  $site = Join-Path $root 'site'
  $folder = Join-Path $site "releases\download\v$Version"
  New-Item -ItemType Directory -Force -Path $folder | Out-Null
  Copy-Item -LiteralPath $archivePath -Destination (Join-Path $folder $archiveName)
  $sums = Join-Path $folder 'SHA256SUMS'
  $lines = @(
    ('{0}  tandem-{1}-linux-x86_64.tar.gz' -f ('0' * 64), $Version),
    ('{0}  {1}' -f (Sha $archivePath), $archiveName)
  )
  [IO.File]::WriteAllText($sums, (($lines -join "`n") + "`n"))

  $webPort = Get-FreePort
  $web = Start-Process -FilePath 'python' `
    -ArgumentList @('-m', 'http.server', "$webPort", '--bind', '127.0.0.1', '--directory', $site) `
    -PassThru -WindowStyle Hidden -RedirectStandardOutput (Join-Path $root 'web.out') -RedirectStandardError (Join-Path $root 'web.err')
  $base = "http://127.0.0.1:$webPort/releases"
  $ready = $false
  for ($i = 0; $i -lt 100 -and -not $ready; $i++) {
    Start-Sleep -Milliseconds 100
    try { $ready = ((Invoke-WebRequest -Uri "$base/download/v$Version/SHA256SUMS" -UseBasicParsing).StatusCode -eq 200) } catch { }
  }
  if (-not $ready) { throw 'the local release server did not start' }

  $env:TANDEM_BASE_URL = $base
  $env:TANDEM_HOME = Join-Path $root 'home'
  $env:TANDEM_NO_UPDATE_CHECK = '1'

  # --- 1: a serve running from the copy ---
  $serveOut = Join-Path $root 'serve.out'
  $serve = Start-Process -FilePath $exe -ArgumentList @('serve', '--port', '0', '--host', '127.0.0.1') `
    -PassThru -WindowStyle Hidden -RedirectStandardOutput $serveOut -RedirectStandardError (Join-Path $root 'serve.err')
  $address = $null
  for ($i = 0; $i -lt 150 -and -not $address; $i++) {
    Start-Sleep -Milliseconds 100
    $match = Select-String -Path $serveOut -Pattern 'http://[0-9.]+:[0-9]+' -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($match) { $address = $match.Matches[0].Value }
    if (-not $address -and $serve.HasExited) { throw 'the serve exited before it listened' }
  }
  Check ([bool]$address) 'tandem serve started from the copy prints its address'
  Check (Test-Health $address) 'the serve answers /health before the update'

  # --- 2: update while the serve runs ---
  $r2 = Invoke-Tandem @('update', '--version', $Version, '--force')
  Check ($r2.Code -eq 0) 'update --force exits zero beside a running serve'
  $answer = $null
  try { $answer = $r2.Out | ConvertFrom-Json } catch { }
  Check (($null -ne $answer) -and ($answer.from -eq $Version) -and ($answer.to -eq $Version) -and ($answer.updated -eq $true)) 'update prints {from, to, updated: true}'
  Check ($r2.Err -match 'keeps the old binary') 'update reminds the human to restart the serve'
  Check ((Get-Leftovers).Count -eq 1) 'one tandem.exe.<nonce>.old sits beside the binary'
  Check (-not $serve.HasExited) 'the serve is still running'
  Check (Test-Health $address) 'the serve still answers /health after the update'
  Check ((Sha $exe) -eq $refHash) 'tandem.exe holds the release bytes'

  # --- 3: the new binary answers ---
  $r3 = Invoke-Tandem @('--version')
  Check (($r3.Code -eq 0) -and ($r3.Out.Trim() -eq "tandem $Version")) "tandem --version prints tandem $Version"

  # --- 4: with the serve stopped, an up-to-date run sweeps the leftover ---
  Stop-Process -Id $serve.Id -Force
  $serve.WaitForExit(10000) | Out-Null
  Start-Sleep -Seconds 1
  $r4 = Invoke-Tandem @('update', '--version', $Version)
  Check ($r4.Code -eq 0) 'update on the current release exits zero'
  $answer4 = $null
  try { $answer4 = $r4.Out | ConvertFrom-Json } catch { }
  Check (($null -ne $answer4) -and ($answer4.updated -eq $false)) 'update on the current release prints updated: false'
  Check ((Get-Leftovers).Count -eq 0) 'the leftover is gone after that run'

  # --- 5: a wrong digest refuses and changes nothing ---
  [IO.File]::WriteAllText($sums, (('{0}  {1}' -f ('a' * 64), $archiveName) + "`n"))
  $namesBefore = (Get-ChildItem -LiteralPath $work -Force | ForEach-Object { $_.Name } | Sort-Object) -join '|'
  $r5 = Invoke-Tandem @('update', '--version', $Version, '--force')
  Check ($r5.Code -eq 1) 'a wrong digest exits 1'
  Check ($r5.Err -match 'checksum mismatch') 'a wrong digest says checksum mismatch'
  Check ((Sha $exe) -eq $refHash) 'a wrong digest leaves tandem.exe unchanged'
  $namesAfter = (Get-ChildItem -LiteralPath $work -Force | ForEach-Object { $_.Name } | Sort-Object) -join '|'
  Check ($namesAfter -ceq $namesBefore) 'a wrong digest leaves no new file beside the binary'
} finally {
  foreach ($p in @($serve, $web)) {
    if ($null -ne $p) { try { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } catch { } }
  }
  foreach ($k in $savedEnv.Keys) { [Environment]::SetEnvironmentVariable($k, $savedEnv[$k], 'Process') }
  Start-Sleep -Milliseconds 500
  Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host "$script:pass passed, $script:fail failed"
if ($script:fail -gt 0) { exit 1 }
exit 0
