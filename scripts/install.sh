#!/bin/sh
# Nebulon installer for macOS and Linux.
#
#   curl -fsSL https://raw.githubusercontent.com/ktsrivastava29/nebulon/main/scripts/install.sh | sh
#
# Downloads the latest release from GitHub, verifies its SHA-256 checksum and
# installs it:
#   macOS:  Nebulon.app into /Applications (or ~/Applications), `nebulon` CLI in ~/.local/bin
#   Linux:  .deb (apt) or .rpm (dnf/zypper) with sudo; otherwise the AppImage in ~/.local/bin
# Set NEBULON_VERSION=v0.1.1 to pin a version, NEBULON_LINUX_FORMAT=appimage to skip sudo.
#
# Everything runs from main() on the last line, so a partial download does nothing.

set -eu

REPO="ktsrivastava29/nebulon"

say() { printf 'nebulon: %s\n' "$*"; }
die() { printf 'nebulon: error: %s\n' "$*" >&2; exit 1; }
have() { command -v "$1" >/dev/null 2>&1; }

sha256() {
  if have sha256sum; then sha256sum "$1" | cut -d' ' -f1
  elif have shasum; then shasum -a 256 "$1" | cut -d' ' -f1
  else die "need sha256sum or shasum to verify the download"; fi
}

fetch() { curl -fsSL --proto '=https' --tlsv1.2 -H 'User-Agent: nebulon-installer' "$@"; }

main() {
  have curl || die "curl is required"
  os=$(uname -s)
  arch=$(uname -m)

  # No GitHub API (it allows 60 requests an hour per connection): the latest
  # tag comes from the releases/latest redirect, and the file list from the
  # release's own SHA256SUMS.txt.
  if [ -n "${NEBULON_VERSION:-}" ]; then
    tag=$NEBULON_VERSION
  else
    say "finding the latest release..."
    latest=$(curl -fsS --proto '=https' --tlsv1.2 -o /dev/null -w '%{redirect_url}' -H 'User-Agent: nebulon-installer' "https://github.com/$REPO/releases/latest") \
      || die "could not reach GitHub"
    tag=${latest##*/tag/}
  fi
  case "$tag" in
    v[0-9]*) ;;
    *) die "could not find the latest release (got '$tag')" ;;
  esac
  base="https://github.com/$REPO/releases/download/$tag"
  sums=$(fetch "$base/SHA256SUMS.txt") || die "release $tag has no SHA256SUMS.txt; refusing to install an unverified file"
  urls=$(printf '%s\n' "$sums" | awk 'NF>=2 {sub(/^\*/, "", $2); print $2}' | grep -E '^[A-Za-z0-9._-]+$' | sed "s#^#$base/#")
  [ -n "$urls" ] || die "release $tag lists no downloads"

  pick() { printf '%s\n' "$urls" | grep -E "$1" | head -n1; }

  sudo_cmd=""
  [ "$(id -u)" -eq 0 ] || sudo_cmd="sudo"
  format=""
  case "$os" in
    Darwin)
      case "$arch" in
        arm64|aarch64) url=$(pick '_aarch64\.dmg$') ;;
        x86_64) url=$(pick '_x64\.dmg$') ;;
        *) die "unsupported Mac architecture: $arch" ;;
      esac
      format=dmg ;;
    Linux)
      [ "$arch" = "x86_64" ] || die "prebuilt Linux packages are x86_64 only (you have $arch); build from source: https://github.com/$REPO#build-from-source"
      want=${NEBULON_LINUX_FORMAT:-auto}
      if [ "$want" = auto ]; then
        if have apt-get && have dpkg; then want=deb
        elif have dnf || have zypper; then want=rpm
        else want=appimage; fi
        if [ "$want" != appimage ] && [ -n "$sudo_cmd" ] && ! have sudo; then want=appimage; fi
      fi
      case "$want" in
        deb) url=$(pick '_amd64\.deb$') ;;
        rpm) url=$(pick '\.x86_64\.rpm$') ;;
        appimage) url=$(pick '_amd64\.AppImage$') ;;
        *) die "NEBULON_LINUX_FORMAT must be deb, rpm or appimage" ;;
      esac
      format=$want ;;
    *) die "unsupported OS: $os (on Windows use install.ps1)" ;;
  esac

  [ -n "${url:-}" ] || die "release $tag has no package for $os/$arch ($format)"
  sums_url="$base/SHA256SUMS.txt"
  for u in "$url" "$sums_url"; do
    case "$u" in
      "https://github.com/$REPO/releases/download/"*) ;;
      *) die "unexpected download URL: $u" ;;
    esac
  done

  tmp=$(mktemp -d 2>/dev/null || mktemp -d -t nebulon)
  trap 'rm -rf "$tmp"' EXIT INT TERM
  file="$tmp/${url##*/}"
  say "downloading ${url##*/}..."
  fetch -o "$file" "$url"
  fetch -o "$tmp/SHA256SUMS.txt" "$sums_url"
  expected=$(grep -E "[[:space:]]\*?${url##*/}\$" "$tmp/SHA256SUMS.txt" | head -n1 | cut -d' ' -f1 | tr 'A-F' 'a-f')
  [ -n "$expected" ] || die "no checksum listed for ${url##*/}"
  actual=$(sha256 "$file")
  [ "$actual" = "$expected" ] || die "checksum mismatch for ${url##*/} (expected $expected, got $actual). Nothing was installed."
  say "checksum verified"

  bindir="$HOME/.local/bin"
  case "$format" in
    dmg)
      dest=/Applications
      [ -w "$dest" ] || { dest="$HOME/Applications"; mkdir -p "$dest"; }
      mnt="$tmp/mnt"
      mkdir -p "$mnt"
      hdiutil attach -nobrowse -readonly -quiet -mountpoint "$mnt" "$file"
      app=$(find "$mnt" -maxdepth 1 -name '*.app' | head -n1)
      [ -n "$app" ] || { hdiutil detach -quiet "$mnt" || true; die "no app found in the disk image"; }
      rm -rf "$dest/Nebulon.app"
      cp -R "$app" "$dest/Nebulon.app"
      hdiutil detach -quiet "$mnt" || true
      xattr -dr com.apple.quarantine "$dest/Nebulon.app" 2>/dev/null || true
      mkdir -p "$bindir"
      ln -sf "$dest/Nebulon.app/Contents/MacOS/nebulon" "$bindir/nebulon"
      say "installed $dest/Nebulon.app" ;;
    deb)
      say "installing the .deb (sudo may ask for your password)..."
      $sudo_cmd apt-get install -y "$file" ;;
    rpm)
      say "installing the .rpm (sudo may ask for your password)..."
      if have dnf; then $sudo_cmd dnf install -y "$file"; else $sudo_cmd zypper --non-interactive install --allow-unsigned-rpm "$file"; fi ;;
    appimage)
      mkdir -p "$bindir"
      install -m 0755 "$file" "$bindir/nebulon"
      say "installed $bindir/nebulon (AppImage; needs FUSE 2, e.g. 'sudo apt install libfuse2')" ;;
  esac

  if [ "$format" = dmg ] || [ "$format" = appimage ]; then
    case ":$PATH:" in
      *":$bindir:"*) ;;
      *) say "add $bindir to your PATH to use the 'nebulon' command, e.g.: echo 'export PATH=\"\$HOME/.local/bin:\$PATH\"' >> ~/.profile" ;;
    esac
  fi
  have claude || say "note: Claude Code ('claude') was not found on PATH. Install it first: https://docs.anthropic.com/en/docs/claude-code"
  say "done: Nebulon $tag. Launch it from your applications menu, or run: nebulon"
}

main "$@"
