#!/bin/sh
# Builds the Rust Fido for Windows from Linux, and its installer.
# Needs: Rust (nightly features through RUSTC_BOOTSTRAP), the x86_64-pc-windows-gnu target and rust-src,
# MinGW-w64 (x86_64-w64-mingw32-gcc and g++), NSIS (makensis), curl, unzip and sha256sum.
set -e
cd "$(dirname "$0")"
VERSION=${1:-0.10.4}
mkdir -p tools build/speech out

# The speech engine (whisper.cpp, MIT license), fetched once and checked against its known fingerprint.
WHISPER_VERSION=1.8.2
WHISPER_SHA=b1514ebc099765e39fa37eb780b92a140a94c86bb0b3b3d98226b38825979732
if [ ! -f tools/whisper-bin-x64-$WHISPER_VERSION.zip ]; then
  curl -sSL -o tools/whisper-bin-x64-$WHISPER_VERSION.zip https://github.com/ggml-org/whisper.cpp/releases/download/v$WHISPER_VERSION/whisper-bin-x64.zip
fi
echo "$WHISPER_SHA  tools/whisper-bin-x64-$WHISPER_VERSION.zip" | sha256sum -c --quiet
unzip -o -j -q tools/whisper-bin-x64-$WHISPER_VERSION.zip Release/whisper-cli.exe Release/whisper.dll Release/ggml.dll Release/ggml-base.dll Release/ggml-cpu.dll -d build/speech
cp installer/whisper-license.txt build/speech/LICENSE-whisper.cpp.txt

# The tests of Fido's core run on this computer; the program itself is built for Windows.
(cd core && cargo test --target "$(rustc -vV | sed -n 's/host: //p')" -Z build-std=std,panic_abort 2>/dev/null || cargo test)
RUSTC_BOOTSTRAP=1 cargo build --release
cp target/x86_64-pc-windows-gnu/release/Fido.exe build/Fido.exe
makensis -V2 -DVERSION="$VERSION" -DOUTDIR="$PWD/out" -DBUILD="$PWD/build" installer/FidoPreview.nsi
echo "Built out/Fido Rust Preview Setup $VERSION.exe"
