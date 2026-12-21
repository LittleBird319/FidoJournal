#!/bin/sh
# Builds Fido.exe (for .NET Framework 4.8, built into Windows 10 and 11), runs the tests,
# then builds the installer and update.json for the updater.
# Needs Mono (mcs, mono) and NSIS (makensis).
set -e
cd "$(dirname "$0")"
R=/usr/lib/mono/4.8-api
VERSION=$(sed -n 's/.*VersionNumber = "\([0-9.]*\)".*/\1/p' src/Program.cs)
ASM=$(sed -n 's/.*AssemblyVersion("\([0-9.]*\)\.0\.0").*/\1/p' src/Program.cs)
if [ "$ASM" != "$VERSION" ]; then echo "AssemblyVersion ($ASM) must match VersionNumber ($VERSION) in src/Program.cs, or the updater offers the same version forever." >&2; exit 1; fi
REFS="-r:$R/mscorlib.dll -r:$R/System.dll -r:$R/System.Core.dll -r:$R/System.Windows.Forms.dll -r:$R/System.Drawing.dll -r:$R/Accessibility.dll -r:$R/System.Runtime.Serialization.dll -r:$R/System.Xml.dll -r:$R/System.Security.dll -r:$R/System.IO.Compression.dll"
mkdir -p build dist
CORE="src/Export.cs src/Learning.cs src/Brain.cs src/Thoughts.cs src/Email.cs src/Connections.cs src/Weather.cs src/Media.cs src/SpeechToText.cs src/Calendar.cs src/MusicFinder.cs src/Model.cs src/DateText.cs src/Fingerprint.cs src/OfficeCrypto.cs src/Importers.cs src/Storage.cs"
if [ -z "$SKIP_TESTS" ]; then
  PRIV=""; [ -f tests/SampleFiles.private.cs ] && PRIV="-define:PRIVATE_SAMPLES"
  mcs $PRIV -langversion:7 -nowarn:162,429 -r:System.IO.Compression.dll -r:System.Runtime.Serialization.dll -r:System.Xml.dll -r:System.Security.dll -r:System.Core.dll -out:build/tests.exe $CORE tests/*.cs
  mono build/tests.exe | grep -v '^PASS' ; rm -f build/tests.exe
fi
mcs -target:winexe -langversion:7 -optimize+ -nowarn:162,429 -nostdlib $REFS \
  -resource:data/emoji.txt,Fido.emoji.txt \
  $(for f in sounds/*.wav; do printf -- '-resource:%s,Fido.Sounds.%s ' "$f" "$(basename "$f")"; done) \
  -out:build/Fido.exe src/*.cs
cp src/App.config build/Fido.exe.config
# The speech engine (whisper.cpp, MIT license), fetched once and checked against its known fingerprint.
WHISPER_VERSION=1.8.2
WHISPER_SHA=b1514ebc099765e39fa37eb780b92a140a94c86bb0b3b3d98226b38825979732
mkdir -p tools build/speech
if [ ! -f tools/whisper-bin-x64-$WHISPER_VERSION.zip ]; then
  curl -sSL -o tools/whisper-bin-x64-$WHISPER_VERSION.zip https://github.com/ggml-org/whisper.cpp/releases/download/v$WHISPER_VERSION/whisper-bin-x64.zip
fi
echo "$WHISPER_SHA  tools/whisper-bin-x64-$WHISPER_VERSION.zip" | sha256sum -c --quiet
unzip -o -j -q tools/whisper-bin-x64-$WHISPER_VERSION.zip Release/whisper-cli.exe Release/whisper.dll Release/ggml.dll Release/ggml-base.dll Release/ggml-cpu.dll -d build/speech
cp installer/whisper-license.txt build/speech/LICENSE-whisper.cpp.txt
if command -v makensis >/dev/null 2>&1; then
  makensis -V2 -DVERSION="$VERSION" -DBUILD="$(pwd)/build" -DOUTDIR="$(pwd)/dist" installer/Fido.nsi
  ASSET="FidoJournal-Setup-$VERSION.exe"
  cp "dist/Fido Setup $VERSION.exe" "dist/$ASSET"
  SHA=$(sha256sum "dist/$ASSET" | cut -c1-64)
  BASE=${UPDATE_BASE_URL:-https://github.com/LittleBird319/FidoJournal/releases/download/v$VERSION}
  cat > dist/update.json <<JSON
{
  "Version": "$VERSION",
  "Notes": "See the release notes on GitHub.",
  "InstallerUrl": "$BASE/$ASSET",
  "Sha256": "$SHA"
}
JSON
  echo "Built dist/Fido Setup $VERSION.exe, dist/$ASSET and dist/update.json"
fi
