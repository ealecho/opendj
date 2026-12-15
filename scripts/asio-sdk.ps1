# Downloads Steinberg's ASIO SDK for cpal's ASIO support (asio-sys) and
# sets CPAL_ASIO_DIR (and the bindgen flags it needs) for later steps.
#
# asio-sys 0.4 expects the SDK's old layout: a folder holding common\,
# host\ and host\pc\, put on the include path one by one. Steinberg's zip
# keeps changing under the same URL:
# - 2026-11: the folder moved inside the zip (find it, don't assume it).
# - 2026-12: headers include each other by SDK-root paths
#   ("host/pc/asiolist.h"), which no folder on asio-sys's include path
#   resolves. Rewrite those includes to bare names, which do. Since then
#   bindgen also reaches MSVC's C++ library headers, whose version check
#   rejects the runner's older libclang: MSVC's own switch turns that
#   check off; bindgen only reads declarations, nothing is compiled by it.
#
# Usage: scripts/asio-sdk.ps1 (in a GitHub Actions step).
param([string]$Dir = (Join-Path $env:RUNNER_TEMP 'asiosdk'))
$ErrorActionPreference = 'Stop'

$zip = "$Dir.zip"
Invoke-WebRequest https://www.steinberg.net/asiosdk -OutFile $zip
Expand-Archive $zip -DestinationPath $Dir -Force

$common = Get-ChildItem $Dir -Recurse -Directory -Filter common |
  Where-Object { Test-Path (Join-Path $_.Parent.FullName 'host\pc') } |
  Select-Object -First 1
if (-not $common) {
  Get-ChildItem $Dir -Recurse -Depth 3 | ForEach-Object FullName | Write-Host
  throw "No common\ next to host\pc\ in the ASIO SDK"
}
$root = $common.Parent.FullName

# The headers asio-sys and its helpers include must be in those folders.
foreach ($h in 'common\asio.h', 'host\asiodrivers.h', 'host\pc\asiolist.h') {
  if (-not (Test-Path (Join-Path $root $h))) {
    Get-ChildItem $root -Recurse -File | ForEach-Object FullName | Write-Host
    throw "No $h in the ASIO SDK at $root"
  }
}

# Latin-1 reads and writes every byte back unchanged.
$latin1 = [Text.Encoding]::Latin1
$pattern = '(?m)^(\s*#\s*include\s*")(?:host[/\\]+pc[/\\]+|host[/\\]+|common[/\\]+)'
Get-ChildItem $root -Recurse -File -Include *.h, *.hpp, *.cpp | ForEach-Object {
  $text = [IO.File]::ReadAllText($_.FullName, $latin1)
  $fixed = [regex]::Replace($text, $pattern, '$1')
  if ($fixed -ne $text) {
    [IO.File]::WriteAllText($_.FullName, $fixed, $latin1)
    Write-Host "Flattened SDK-root includes in $($_.FullName)"
  }
}

"CPAL_ASIO_DIR=$root" >> $env:GITHUB_ENV
"BINDGEN_EXTRA_CLANG_ARGS=-D_ALLOW_COMPILER_AND_STL_VERSION_MISMATCH" >> $env:GITHUB_ENV
Write-Host "CPAL_ASIO_DIR=$root"
