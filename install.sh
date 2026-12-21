#!/bin/sh
# Installs Halyard for this user and opens it. No root needed.
#
#   curl -fsSL https://github.com/smrdotgg/halyard/releases/latest/download/install.sh | sh
#
# macOS: /Applications/Halyard.app, or ~/Applications when that is not writable.
# Linux: ~/.local/bin/halyard, with a desktop entry and icons in ~/.local/share.
# Run it again to update. Set HALYARD_VERSION=v0.1.0 for one release, HALYARD_NO_OPEN=1 to only
# install.
set -eu

repo=https://github.com/smrdotgg/halyard/releases
say() { printf '%s\n' "$*"; }
die() { printf 'halyard: %s\n' "$*" >&2; exit 1; }

main() {
	case "$(uname -m)" in
	arm64 | aarch64) arch=arm64 ;;
	x86_64 | amd64) arch=x64 ;;
	*) die "there is no build for $(uname -m) processors" ;;
	esac
	case "$(uname -s)" in
	Darwin)
		os=macos
		# A shell running under Rosetta says x86_64 on Apple silicon.
		[ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = 1 ] && arch=arm64
		;;
	Linux) os=linux ;;
	*) die "this installer is for macOS and Linux; on Windows use install.ps1" ;;
	esac
	command -v curl >/dev/null || die "curl is needed"
	file=halyard-$os-$arch.tar.gz
	if [ -n "${HALYARD_FROM:-}" ]; then
		from=$HALYARD_FROM
	elif [ -n "${HALYARD_VERSION:-}" ]; then
		from=$repo/download/$HALYARD_VERSION
	else
		from=$repo/latest/download
	fi

	tmp=$(mktemp -d)
	trap 'rm -rf "$tmp"' EXIT
	trap 'exit 1' INT TERM
	say "Downloading Halyard for $os $arch"
	curl -fL --progress-bar -o "$tmp/$file" "$from/$file" || die "could not download $from/$file"
	curl -fsSL -o "$tmp/SHA256SUMS" "$from/SHA256SUMS" || die "could not download the checksums"
	want=$(awk -v f="$file" '$2 == f || $2 == "*" f { print $1 }' "$tmp/SHA256SUMS")
	if command -v sha256sum >/dev/null; then
		got=$(sha256sum "$tmp/$file" | cut -d ' ' -f 1)
	else
		got=$(shasum -a 256 "$tmp/$file" | cut -d ' ' -f 1)
	fi
	[ -n "$want" ] && [ "$want" = "$got" ] || die "the download does not match its checksum"
	tar -xzf "$tmp/$file" -C "$tmp"

	if [ "$os" = macos ]; then macos; else linux; fi
}

macos() {
	apps=/Applications
	[ -w "$apps" ] || apps=$HOME/Applications
	mkdir -p "$apps"
	app=$apps/Halyard.app
	if [ -e "$app" ]; then
		id=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Contents/Info.plist" 2>/dev/null || true)
		[ "$id" = io.github.smrdotgg.halyard ] || die "$app is another app; move it away first"
	fi
	rm -rf "$app.new"
	cp -R "$tmp/Halyard.app" "$app.new"
	rm -rf "$app"
	mv "$app.new" "$app"
	say "Installed $app"
	if running; then
		say "Halyard is open: quit it and open it again to use this version."
	elif [ -z "${HALYARD_NO_OPEN:-}" ]; then
		open "$app"
	fi
}

linux() {
	bin=$HOME/.local/bin
	data=${XDG_DATA_HOME:-$HOME/.local/share}
	mkdir -p "$bin" "$data/applications" "$data/halyard"
	cp "$tmp/halyard/halyard" "$bin/halyard.new"
	chmod 755 "$bin/halyard.new"
	mv -f "$bin/halyard.new" "$bin/halyard"
	cp "$tmp/halyard/LICENSE" "$tmp/halyard/THIRD_PARTY_LICENSES.txt" "$data/halyard/"
	# Quoted as a desktop entry wants it, so a home folder with a space in it works.
	exe=$(printf '%s' "$bin/halyard" | sed -e 's/%/%%/g' -e 's/[\\"`$]/\\\\&/g')
	while IFS= read -r line; do
		case $line in
		Exec=*) printf 'Exec="%s"\n' "$exe" ;;
		*) printf '%s\n' "$line" ;;
		esac
	done <"$tmp/halyard/halyard.desktop" >"$data/applications/halyard.desktop"
	for icon in "$tmp"/halyard/icons/halyard-*.png; do
		n=${icon##*-}
		n=${n%.png}
		mkdir -p "$data/icons/hicolor/${n}x$n/apps"
		cp "$icon" "$data/icons/hicolor/${n}x$n/apps/halyard.png"
	done
	if command -v update-desktop-database >/dev/null; then
		update-desktop-database -q "$data/applications" || true
	fi
	say "Installed $bin/halyard"
	case ":$PATH:" in
	*":$bin:"*) ;;
	*) say "$bin is not on your PATH; open Halyard from your app menu, or by that full path." ;;
	esac
	# Desktops have this one; a bare window manager may not.
	if [ -n "${DISPLAY:-}" ] && [ -z "${WAYLAND_DISPLAY:-}" ] && command -v ldconfig >/dev/null && ! ldconfig -p | grep -q libxkbcommon-x11; then
		say "Halyard needs libxkbcommon-x11 to open here (Debian and Ubuntu: sudo apt install libxkbcommon-x11-0)."
		return
	fi
	if running; then
		say "Halyard is open: close it and open it again to use this version."
	elif [ -z "${HALYARD_NO_OPEN:-}" ]; then
		if [ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]; then
			nohup "$bin/halyard" >/dev/null 2>&1 &
		else
			say "There is no desktop in this session, so it was not opened."
		fi
	fi
}

running() { pgrep -x -u "$(id -u)" halyard >/dev/null 2>&1; }

# Called last, so a download cut short runs nothing.
main
