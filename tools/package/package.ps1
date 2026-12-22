# Builds the Windows release files into dist/ (PLAN §15.4, T7.2, ADR-090):
#   Nester-Setup-<version>-x64.exe      installer (Inno Setup, installer/nest.iss)
#   Nester-<version>-portable-x64.zip   the same files, no installation
# Needs: rustup, cargo-about (cargo install cargo-about --locked --features cli), Inno Setup 6.
#Requires -Version 7
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Join-Path $PSScriptRoot '..\..')

# The version has one source: [workspace.package] in Cargo.toml.
$meta = cargo metadata --no-deps --format-version 1 | ConvertFrom-Json
$version = ($meta.packages | Where-Object name -eq 'nest-app').version

cargo build --release --locked -p nest-app -p nest-cli

$dist = 'dist'
$stage = Join-Path $dist 'app'
if (Test-Path $dist) { Remove-Item $dist -Recurse -Force }
New-Item -ItemType Directory -Force -Path $stage | Out-Null
Copy-Item target/release/nest-app.exe (Join-Path $stage 'Nester.exe')
Copy-Item target/release/nest-cli.exe $stage
Copy-Item tools/nest-quick.bat $stage
Copy-Item CHANGELOG.md $stage

# User guide and sample job (installed users have no repository); the relative links in the guide
# need the same docs/ and samples/ layout.
if (Test-Path docs/USER_GUIDE.md) {
    New-Item -ItemType Directory -Force -Path (Join-Path $stage 'docs') | Out-Null
    Copy-Item docs/USER_GUIDE*.md (Join-Path $stage 'docs')
    if (Test-Path docs/guide) { Copy-Item docs/guide (Join-Path $stage 'docs') -Recurse }
}
if (Test-Path samples/getting-started) {
    New-Item -ItemType Directory -Force -Path (Join-Path $stage 'samples') | Out-Null
    Copy-Item samples/getting-started (Join-Path $stage 'samples') -Recurse
}

# Licence texts: Rust crates (cargo-about), then the bundled fonts and icons.
$notices = Join-Path $stage 'THIRD-PARTY-NOTICES.txt'
cargo about generate --locked --fail --workspace -o $notices tools/package/notices.hbs
foreach ($f in 'Inter-OFL.txt', 'OFL.txt', 'Lucide-LICENSE.txt') {
    Add-Content $notices "`n================================================================================`nBundled font/icon licence: $f`n"
    Get-Content "crates/nest-app/assets/fonts/$f" -Raw | Add-Content $notices
}

$portable = Join-Path $dist "Nester-$version-portable-x64"
Copy-Item $stage $portable -Recurse
Compress-Archive -Path $portable -DestinationPath "$portable.zip"
Remove-Item $portable -Recurse -Force

$iscc = (Get-Command iscc.exe -ErrorAction SilentlyContinue).Source
if (-not $iscc) { $iscc = Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe' }
& $iscc "/DAppVersion=$version" installer\nest.iss
Write-Host "Built Nester $version into $dist"
