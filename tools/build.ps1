# Builds dist\Akari-Setup-<version>.exe. The setup and Akari are the same program.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Push-Location $root
try {
    # Keeps the name of whoever built it out of the exe, and builds in the C runtime a fresh Windows doesn't have.
    $env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~", "--remap-path-prefix=$root=.", '-Ctarget-feature=+crt-static' -join [char]0x1f
    python tools/notices.py --check
    if ($LASTEXITCODE) { throw 'The licence texts are out of date.' }
    cargo build --release --offline --bin akari
    if ($LASTEXITCODE) { throw 'Akari did not build.' }
    $out = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$root\target" }
    $exe = "$out\release\akari.exe"
    $text = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($exe))
    if ($text -match '(?i)vcruntime140|api-ms-win-crt') { throw 'akari.exe needs the Visual C++ runtime.' }
    if ($text.Contains($env:USERPROFILE) -or $text.Contains($env:USERPROFILE.Replace('\', '/'))) { throw "akari.exe contains $env:USERPROFILE." }
    $version = (Select-String Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
    New-Item -ItemType Directory -Force dist | Out-Null
    Copy-Item $exe "dist\Akari-Setup-$version.exe"
    "Now sign dist\Akari-Setup-$version.exe with the suite's key. Without that, Seikatsu refuses it."
    Get-Item "dist\Akari-Setup-$version*"
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $null
    Pop-Location
}
