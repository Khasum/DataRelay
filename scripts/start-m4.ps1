param(
  [string]$Config = "$PSScriptRoot\..\config\m4-three-link-sanitized.json",
  [string[]]$Pause = @(),
  [string]$EnginePath = ""
)
$ErrorActionPreference = 'Stop'
if ([string]::IsNullOrWhiteSpace($EnginePath)) {
  $EnginePath = Join-Path $PSScriptRoot '..\target\release\datarelay-engine.exe'
  if (-not (Test-Path $EnginePath)) { $EnginePath = Join-Path $PSScriptRoot '..\target\debug\datarelay-engine.exe' }
}
$engine = $EnginePath
if (-not (Test-Path $engine)) { throw "Engine binary not found. Run cargo build --workspace first." }
& $engine --check-config $Config
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$args = @('--config', $Config)
foreach ($route in $Pause) { $args += @('--pause', $route) }
& $engine @args
exit $LASTEXITCODE
