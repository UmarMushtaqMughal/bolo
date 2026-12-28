#!/bin/sh
# Builds and installs Bolo for the current user on macOS (Apple Silicon) or
# Linux (x86-64 with X11), then downloads the models that suit this computer.
#
#   curl -fsSL https://raw.githubusercontent.com/UmarMushtaqMughal/bolo/redesign/install.sh | sh
#
# Options: --commercial    only models whose licence allows commercial work
#          --no-rewriting  leave out the language model
#          --no-models     install the program only
#
# Windows is the tested platform. Here the program builds and passes its tests,
# but nobody has used it for daily work yet. Please report what you find.
set -eu

repository=https://github.com/UmarMushtaqMughal/bolo
setup_options=""
models=yes
for option in "$@"; do
    case "$option" in
        --commercial) setup_options="$setup_options --commercial" ;;
        --no-rewriting) setup_options="$setup_options --llm none" ;;
        --no-models) models=no ;;
        *) echo "Unknown option: $option" >&2; exit 2 ;;
    esac
done

say() { printf '\n%s\n' "$1"; }
stop() { printf '\n%s\n' "$1" >&2; exit 1; }

system="$(uname -s) $(uname -m)"
case "$system" in
    "Darwin arm64" | "Linux x86_64") ;;
    *) stop "There are no engines for $system yet, only for Apple Silicon and x86-64 Linux." ;;
esac
command -v cargo >/dev/null || stop "Building needs Rust: https://rustup.rs"
command -v git >/dev/null || stop "Building needs git."

if [ "$(uname -s)" = Linux ]; then
    if ! pkg-config --exists webkit2gtk-4.1 alsa ayatana-appindicator3-0.1 openssl 2>/dev/null; then
        stop "Some libraries are missing. On Debian or Ubuntu:
  sudo apt install build-essential cmake pkg-config libwebkit2gtk-4.1-dev \\
    libayatana-appindicator3-dev librsvg2-dev libxdo-dev libasound2-dev libssl-dev
On Fedora:
  sudo dnf install gcc-c++ cmake webkit2gtk4.1-devel libappindicator-gtk3-devel \\
    librsvg2-devel libxdo-devel alsa-lib-devel openssl-devel"
    fi
else
    xcode-select -p >/dev/null 2>&1 || stop "Run this first: xcode-select --install"
    command -v cmake >/dev/null || stop "Building needs cmake: brew install cmake"
fi

# Use the copy this script is in, or fetch one.
source="$(cd "$(dirname "$0")" 2>/dev/null && pwd || echo "")"
if [ ! -f "$source/crates/bolo-app/Cargo.toml" ]; then
    source="${XDG_CACHE_HOME:-$HOME/.cache}/bolo-redesign-source"
    say "Fetching the source into $source"
    if [ -d "$source/.git" ]; then
        git -C "$source" pull --ff-only
    else
        git clone --depth 1 --branch redesign "$repository" "$source"
    fi
fi

say "Building Bolo"
(cd "$source" && cargo build --release --workspace)

programs="$HOME/.local/bin"
mkdir -p "$programs"
install -m 755 "$source/target/release/bolo-cli" "$programs/bolo-cli"

if [ "$(uname -s)" = Darwin ]; then
    # macOS gives permissions to app bundles, so Bolo has to be one.
    app="$HOME/Applications/Bolo.app"
    version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$source/Cargo.toml" | head -n 1)"
    rm -rf "$app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    install -m 755 "$source/target/release/bolo" "$app/Contents/MacOS/bolo"
    cp "$source/crates/bolo-app/icons/icon.png" "$app/Contents/Resources/"
    cat >"$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key><string>bolo</string>
    <key>CFBundleIdentifier</key><string>io.github.therajpoots.bolo</string>
    <key>CFBundleName</key><string>Bolo</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>13.0</string>
    <key>NSMicrophoneUsageDescription</key>
    <string>Bolo writes down what you say. The sound never leaves this Mac.</string>
    <key>NSAudioCaptureUsageDescription</key>
    <string>Bolo records the other side of a meeting when you start a recording.</string>
</dict>
</plist>
PLIST
    codesign --force --sign - "$app"
    started="open \"$app\""
else
    install -m 755 "$source/target/release/bolo" "$programs/bolo"
    icons="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/256x256/apps"
    launchers="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
    mkdir -p "$icons" "$launchers"
    cp "$source/crates/bolo-app/icons/icon.png" "$icons/bolo.png"
    cat >"$launchers/bolo.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Bolo
Comment=Speak Roman Urdu or English into any app
Exec=$programs/bolo
Icon=bolo
Categories=Utility;AudioVideo;
DESKTOP
    started="$programs/bolo"
fi

if [ "$models" = yes ]; then
    say "Choosing and downloading the models (once, about 2 GB)"
    # shellcheck disable=SC2086
    "$programs/bolo-cli" setup $setup_options
    "$programs/bolo-cli" doctor || true
fi

say "Done. Start it with: $started
Then hold F9 in any app, speak, and let go."
if [ "$(uname -s)" = Darwin ]; then
    echo "Allow Bolo under System Settings > Privacy & Security > Microphone and > Accessibility."
fi
