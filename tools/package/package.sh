#!/usr/bin/env bash
# Linux cross-build of the Windows installer and portable zip, for when the Windows CI is not available.
# Same files as package.ps1, but the program is built with mingw (x86_64-pc-windows-gnu), not MSVC, and
# it has not been tried on Windows until someone installs it.
# Needs: mingw-w64, rustup target x86_64-pc-windows-gnu, cargo-about, wine (with wine32), zip, and the
# Inno Setup 6 files; set ISCC to the path of ISCC.exe.
set -euo pipefail
cd "$(dirname "$0")/../.."
: "${ISCC:?set ISCC to the path of ISCC.exe}"

target=x86_64-pc-windows-gnu
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc CARGO_PROFILE_RELEASE_DEBUG=false \
    CARGO_PROFILE_RELEASE_STRIP=true cargo build --release --locked --target "$target" -p nest-app -p nest-cli

rm -rf dist
stage=dist/app
mkdir -p "$stage"
cp "target/$target/release/nest-app.exe" "$stage/Nester.exe"
cp "target/$target/release/nest-cli.exe" tools/nest-quick.bat CHANGELOG.md "$stage/"
if [ -f docs/USER_GUIDE.md ]; then
    mkdir -p "$stage/docs"
    cp docs/USER_GUIDE*.md "$stage/docs/"
    [ -d docs/guide ] && cp -r docs/guide "$stage/docs/"
fi
if [ -d samples/getting-started ]; then
    mkdir -p "$stage/samples"
    cp -r samples/getting-started "$stage/samples/"
fi

notices="$stage/THIRD-PARTY-NOTICES.txt"
cargo about generate --locked --fail --workspace -o "$notices" tools/package/notices.hbs
for f in Inter-OFL.txt OFL.txt Lucide-LICENSE.txt; do
    printf '\n================================================================================\nBundled font/icon licence: %s\n\n' "$f" >>"$notices"
    cat "crates/nest-app/assets/fonts/$f" >>"$notices"
done

portable="Nester-$version-portable-x64"
cp -r "$stage" "dist/$portable"
(cd dist && zip -qr "$portable.zip" "$portable" && rm -rf "$portable")

# A clean environment: some shells carry variables that crash wineserver.
env -i HOME="$HOME" PATH="$PATH" WINEDEBUG=-all wine "$ISCC" "/DAppVersion=$version" 'installer\nest.iss'
echo "Built Nester $version into dist/"
