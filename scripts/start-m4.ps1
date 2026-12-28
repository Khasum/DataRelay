param(
  [string]$Config = "$PSScriptRoot\..\config\m4-three-link-sanitized.json",
  [string[]]$Pause = @()
)
$ErrorActionPreference = 'Stop'
$engine = Join-Path $PSScriptRoot '..\target\release\datarelay-engine.exe'
if (-not (Test-Path $engine)) { throw "Release binary not found. Run cargo build --release --workspace first." }
& $engine --check-config $Config
$args = @('--config', $Config)
foreach ($route in $Pause) { $args += @('--pause', $route) }
& $engine @args
exit $LASTEXITCODE
