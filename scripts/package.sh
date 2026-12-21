#!/usr/bin/env bash
# Packs target/release/halyard for the system it runs on into dist/, as the release publishes it:
#   halyard-macos-<arch>.tar.gz    Halyard.app
#   halyard-linux-<arch>.tar.gz    halyard/ with the program, desktop file and icons
#   halyard-windows-<arch>.zip     halyard/ with halyard.exe
# <arch> is x64 or arm64.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
case "$(uname -m)" in arm64 | aarch64) arch=arm64 ;; *) arch=x64 ;; esac
python=$(command -v python3 || command -v python)
rm -rf dist
mkdir -p dist

case "$(uname -s)" in
Darwin)
	inside=dist/Halyard.app/Contents
	mkdir -p "$inside/MacOS" "$inside/Resources"
	cp target/release/halyard "$inside/MacOS/halyard"
	sed "s/@VERSION@/$version/g" packaging/Info.plist >"$inside/Info.plist"
	plutil -lint "$inside/Info.plist"
	cp assets/halyard.icns "$inside/Resources/halyard.icns"
	cp LICENSE "$inside/Resources/LICENSE"
	"$python" scripts/notices.py "$inside/Resources/THIRD_PARTY_LICENSES.txt"
	# Signed for this machine only: there is no Apple developer account behind it.
	codesign --force --sign - --timestamp=none dist/Halyard.app
	codesign --verify --strict dist/Halyard.app
	tar -C dist -czf "dist/halyard-macos-$arch.tar.gz" Halyard.app
	;;
Linux)
	mkdir -p dist/halyard/icons
	cp target/release/halyard packaging/halyard.desktop LICENSE README.md dist/halyard/
	cp assets/halyard-*.png dist/halyard/icons/
	"$python" scripts/notices.py dist/halyard/THIRD_PARTY_LICENSES.txt
	tar -C dist -czf "dist/halyard-linux-$arch.tar.gz" halyard
	;;
*)
	mkdir -p dist/halyard
	cp target/release/halyard.exe LICENSE README.md dist/halyard/
	"$python" scripts/notices.py dist/halyard/THIRD_PARTY_LICENSES.txt
	(cd dist && 7z a -tzip -bd "halyard-windows-$arch.zip" halyard >/dev/null)
	;;
esac
rm -rf dist/halyard dist/Halyard.app
(cd dist && if command -v sha256sum >/dev/null; then sha256sum --text halyard-*; else shasum -a 256 halyard-*; fi | tee "SHA256SUMS-$(uname -s | cut -c1-5)-$arch")
