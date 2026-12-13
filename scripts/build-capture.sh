#!/usr/bin/env bash
# Build the nested macOS components. The packaging script signs them inside out.
set -euo pipefail
app=${1:?Expected path to Rista.app}
version=${2:?Expected version}
build=${3:?Expected build}
helper="$app/Contents/Helpers/RistaCapture.app/Contents"
share="$app/Contents/PlugIns/RistaShare.appex/Contents"
mkdir -p "$helper/MacOS" "$share/MacOS"
sed "s/@VERSION@/$version/g; s/@BUILD@/$build/g" macos/capture/Info.plist > "$helper/Info.plist"
sed "s/@VERSION@/$version/g; s/@BUILD@/$build/g" macos/capture/Share.plist > "$share/Info.plist"
plutil -lint "$helper/Info.plist" "$share/Info.plist"
flags=(-target "$(uname -m)-apple-macosx13.0" -O -warnings-as-errors)
xcrun swiftc "${flags[@]}" -parse-as-library macos/capture/{main,Capture,CaptureView,Shortcut,Transfer}.swift \
    -o "$helper/MacOS/RistaCapture"
xcrun swiftc "${flags[@]}" -application-extension -parse-as-library \
    -Xlinker -e -Xlinker _NSExtensionMain macos/capture/{ShareController,Transfer}.swift \
    -o "$share/MacOS/RistaShare"
