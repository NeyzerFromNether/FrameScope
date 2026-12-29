param([switch]$BundlePresentMon)
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$cargo = Get-Command cargo.exe -ErrorAction SilentlyContinue
if (-not $cargo) { throw 'Install Rust for Windows (MSVC target) and make cargo.exe available on PATH.' }
& $cargo.Source test --manifest-path (Join-Path $root 'native\Cargo.toml') --locked --offline
if ($LASTEXITCODE -ne 0) { throw 'Rust tests failed.' }
& $cargo.Source build --manifest-path (Join-Path $root 'native\Cargo.toml') --release --locked --offline
if ($LASTEXITCODE -ne 0) { throw 'Rust release build failed.' }
$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force -Path $dist,(Join-Path $dist 'tools') | Out-Null
foreach ($name in @('framescope.exe','framescope-core.exe')) {
    Copy-Item -LiteralPath (Join-Path $root ('native\target\release\' + $name)) -Destination (Join-Path $dist $name)
}
foreach ($name in @('README.md','index.html','styles.css','app.js','core.js')) {
    Copy-Item -LiteralPath (Join-Path $root $name) -Destination (Join-Path $dist $name)
}
New-Item -ItemType Directory -Force -Path (Join-Path $dist 'docs') | Out-Null
foreach ($name in @('recorded-report.png','recorder.png','third-party.md')) { Copy-Item -LiteralPath (Join-Path $root ('docs\' + $name)) -Destination (Join-Path $dist ('docs\' + $name)) }
if ($BundlePresentMon) {
    $name = 'PresentMon-2.6.1-x64.exe'
    $source = Join-Path $root ('tools\' + $name)
    if (-not (Test-Path -LiteralPath $source)) { throw 'Get PresentMon 2.6.1 x64 from the official release in README and place it in tools/.' }
    $expected = '809C339627136CB618B1C702A330045614D90BED42A9A4C74F0D817D8142845A'
    if ((Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash -ne $expected) { throw 'PresentMon SHA-256 mismatch.' }
    Copy-Item -LiteralPath $source -Destination (Join-Path $dist ('tools\' + $name))
    Copy-Item -LiteralPath (Join-Path $root 'tools\PresentMon-LICENSE.txt') -Destination (Join-Path $dist 'tools\PresentMon-LICENSE.txt')
}
Get-ChildItem -LiteralPath $dist -File | Select-Object Name,Length