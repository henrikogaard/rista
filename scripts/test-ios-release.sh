#!/usr/bin/env bash
# Check what an App Store upload depends on, then drive release-ios-beta.sh against fake tools.
# Runs on macOS without secrets, a simulator or a build.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
fail() { echo "test-ios-release: $*" >&2; exit 1; }
value() { plutil -extract "$2" raw -o - "$1" 2>/dev/null || true; }
same() { [ "$2" = "$3" ] || fail "$1 is '$2', expected '$3'."; }

# ---- The project ----

project=ios/Rista.xcodeproj/project.pbxproj
bash -n scripts/release-ios-beta.sh
find ios \( -name '*.plist' -o -name '*.strings' -o -name '*.xcprivacy' -o -name '*.entitlements' \) -print0 |
  xargs -0 plutil -lint -s
[ -z "$(find ios -name '*.p8' -o -name '*.p12' -o -name '*.mobileprovision' -o -name '*.cer')" ] ||
  fail "signing material is inside ios/."

icon=ios/App/Assets.xcassets/AppIcon.appiconset/Icon.png
same "the icon size" "$(sips -g pixelWidth -g pixelHeight "$icon" | awk 'NR > 1 { print $2 }' | xargs)" "1024 1024"
same "transparency in the icon" "$(sips -g hasAlpha "$icon" | awk 'NR > 1 { print $2 }')" no

same "ITSAppUsesNonExemptEncryption" "$(value ios/Config/App.plist ITSAppUsesNonExemptEncryption)" false
for language in en nb; do
  [ -n "$(value ios/App/$language.lproj/InfoPlist.strings NSPhotoLibraryAddUsageDescription)" ] ||
    fail "the photo text is missing in $language."
done
same "the English photo text" "$(value ios/App/en.lproj/InfoPlist.strings NSPhotoLibraryAddUsageDescription)" \
  "$(value ios/Config/App.plist NSPhotoLibraryAddUsageDescription)"

same "NSPrivacyTracking" "$(value ios/App/PrivacyInfo.xcprivacy NSPrivacyTracking)" false
same "the number of collected data types" "$(value ios/App/PrivacyInfo.xcprivacy NSPrivacyCollectedDataTypes)" 0
# The manifest and the answers in docs/testflight.md say that the app uses none of these.
if grep -rniE 'UserDefaults|AppStorage|systemUptime|mach_absolute_time|volume(Available|Total)|systemFreeSize|systemSize|attributesOfFileSystem|creationDate|modificationDate|[^a-z](l|f)?stat(fs|vfs)?\(|getattrlist|activeInputModes|URLSession|NWConnection|WKWebView' \
  ios/App ios/Core ios/Share ios/Shared ios/Widget --include='*.swift'; then
  fail "update ios/App/PrivacyInfo.xcprivacy and the privacy answers for this API first."
fi

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
same "MARKETING_VERSION" "$(sed -n 's/.*MARKETING_VERSION = \(.*\);/\1/p' "$project" | sort -u)" "$version"
same "the bundle IDs" "$(sed -n 's/.*PRODUCT_BUNDLE_IDENTIFIER = \(.*\);/\1/p' "$project" | sort | uniq -c | xargs)" \
  "2 no.ogard.rista.mobile 2 no.ogard.rista.mobile.share 2 no.ogard.rista.mobile.tests 2 no.ogard.rista.mobile.widget"
# Debug and Release of the app and Share. The widget only opens the app and needs no group.
same "the number of configurations with the App Group" \
  "$(grep -c 'CODE_SIGN_ENTITLEMENTS = Config/Shared.entitlements;' "$project")" 4
group=$(value ios/Config/Shared.entitlements 'com\.apple\.security\.application-groups.0')
grep -qF "\"$group\"" ios/Shared/Capture.swift || fail "the app looks for another App Group than '$group'."
if grep -qE 'DEVELOPMENT_TEAM|PROVISIONING_PROFILE' "$project"; then fail "the project names a team or profile."; fi

# ---- The release script ----

work=$(mktemp -d "${TMPDIR:-/tmp}/rista-ios-test.XXXXXX")
trap 'rm -rf "$work"' EXIT
export TEST_LOG=$work/calls.log RISTA_RELEASE_HOME=$work/home
key_id=TESTKEY123 issuer=11111111-2222-3333-4444-555555555555 password='pass word'
repo=$work/repo
mkdir -p "$work/bin" "$repo/scripts"

fake() { cat > "$work/bin/$1"; chmod +x "$work/bin/$1"; }
fake xcodebuild <<'SH'
#!/bin/bash
set -eu
echo "xcodebuild $*" >> "$TEST_LOG"
echo "Command line invocation: xcodebuild $*"
[ "$1" != -version ] || { echo "Xcode 27.2"; exit; }
version='' build='' archive='' out='' mode=''
for argument; do
  case $argument in
    MARKETING_VERSION=*) version=${argument#*=} ;;
    CURRENT_PROJECT_VERSION=*) build=${argument#*=} ;;
    test | archive | -exportArchive) mode=$argument ;;
  esac
  case ${previous:-} in
    -archivePath) archive=$argument ;;
    -exportPath) out=$argument ;;
    -exportOptionsPlist) options=$argument ;;
  esac
  previous=$argument
done
[ "${TEST_FAIL:-}" != "$mode" ] || exit 65
app=$archive/Products/Applications/Rista.app
if [ "$mode" = archive ]; then
  bundle() { # path, ID suffix, App Group
    local version=$version build=$build id=no.ogard.rista.mobile$2 group='' debug=false
    [ "$2" != "${TEST_SUFFIX-none}" ] || case $TEST_BREAK in
      version) version=9.9.9 ;;
      build) build=1000 ;;
      id) id=no.ogard.other ;;
      group) set -- "$1" "$2" '' ;;
      extra-group) set -- "$1" "$2" yes ;;
      debug) debug=true ;;
    esac
    [ -z "$3" ] || group='<key>com.apple.security.application-groups</key><array><string>group.no.ogard.rista.mobile</string></array>'
    mkdir -p "$1"
    cat > "$1/Info.plist" <<PLIST
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>$id</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$build</string>
<key>ITSAppUsesNonExemptEncryption</key><false/>
<key>CFBundleIcons</key><dict><key>CFBundlePrimaryIcon</key><dict><key>CFBundleIconName</key><string>AppIcon</string></dict></dict>
</dict></plist>
PLIST
    cat > "$1/entitlements" <<PLIST
<plist version="1.0"><dict>
<key>application-identifier</key><string>${TEST_TEAM:-ABCDE12345}.$id</string>
<key>get-task-allow</key><$debug/>
$group
</dict></plist>
PLIST
  }
  bundle "$app" '' yes
  bundle "$app/PlugIns/RistaShare.appex" .share yes
  bundle "$app/PlugIns/RistaWidget.appex" .widget ''
  touch "$app/Assets.car"
  mkdir "$app/en.lproj" "$app/nb.lproj"
  printf '"NSPhotoLibraryAddUsageDescription" = "Text";\n' | tee "$app/en.lproj/InfoPlist.strings" > "$app/nb.lproj/InfoPlist.strings"
  [ "${TEST_BREAK:-}" = privacy ] ||
    echo '<plist version="1.0"><dict><key>NSPrivacyTracking</key><false/></dict></plist>' > "$app/PrivacyInfo.xcprivacy"
elif [ "$mode" = -exportArchive ]; then
  for key in method destination testFlightInternalTestingOnly manageAppVersionAndBuildNumber; do
    echo "export $key=$(plutil -extract $key raw -o - "$options")" >> "$TEST_LOG"
  done
  mkdir -p "$out/Payload"
  cp -R "$app" "$out/Payload/"
  ditto -c -k --keepParent "$out/Payload" "$out/Rista.ipa"
fi
SH
fake xcrun <<'SH'
#!/bin/bash
echo "xcrun $*" >> "$TEST_LOG"
case "$1 $2" in
  "simctl list") cat <<LIST
-- iOS 27.2 --
    iPhone Air (AAAAAAAA-0000-0000-0000-000000000001) (Shutdown)
    iPhone 17 (AAAAAAAA-0000-0000-0000-000000000002) (Booted)
    iPad Air 11-inch (M4) (AAAAAAAA-0000-0000-0000-000000000003) (Shutdown)
LIST
    ;;
  altool*) echo "altool $*"; [ "${TEST_FAIL:-}" != "$2" ] || exit 1 ;;
esac
SH
fake codesign <<'SH'
#!/bin/bash
echo "codesign $*" >> "$TEST_LOG"
[ "$1" != -d ] || cat "${!#}/entitlements"
[ "$1 ${TEST_BREAK:-}" != "--verify signature" ]
SH
fake security <<'SH'
#!/bin/bash
echo "security $* < $(cat | sed 's/pass word/PASSWORD-ON-STDIN/')" >> "$TEST_LOG"
[ "${TEST_FAIL:-}" != security ]
SH
export PATH="$work/bin:/usr/bin:/bin:/usr/sbin:/sbin"

# A repository of its own, with one commit on main and one that never reached it.
cp scripts/release-ios-beta.sh "$repo/scripts/"
printf '[package]\nname = "rista"\nversion = "1.2.3"\n' > "$repo/Cargo.toml"
# shellcheck disable=SC2016
printf 'echo "static checks" >> "$TEST_LOG"\n' > "$repo/scripts/test-ios-release.sh"
commit() {
  git -C "$repo" add .
  git -C "$repo" -c user.name=Test -c user.email=test@example.com -c commit.gpgsign=false commit -qm "$1"
  git -C "$repo" rev-parse HEAD
}
git -c init.defaultBranch=main init -q "$repo"
main=$(commit main)
touch "$repo/later"
next=$(commit later)
git clone -q --bare "$repo" "$work/origin.git"
git -C "$repo" remote add origin "$work/origin.git"
touch "$repo/other"
stray=$(commit stray)

show() { cat "$work/out.log" "$TEST_LOG" >&2; }
run() {
  local status=0
  : > "$TEST_LOG"
  bash "$repo/scripts/release-ios-beta.sh" "$@" > "$work/out.log" 2>&1 || status=$?
  if grep -qF -e "$key_id" -e "$issuer" -e "$password" -e "$work/key.p8" "$work/out.log"; then
    fail "a private setting was printed: $*"
  fi
  if grep -qF -- "$password" "$TEST_LOG"; then fail "the password was an argument: $*"; fi
  return $status
}
passes() { run "$@" || { show; fail "should pass: $*"; }; }
refuses() { # expected message, arguments
  local expected=$1
  shift
  if run "$@"; then fail "should be refused ($expected): $*"; fi
  grep -qF -- "$expected" "$work/out.log" || { show; fail "expected '$expected' for: $*"; }
}
called() { grep -qF -- "$1" "$TEST_LOG" || { show; fail "expected the call '$1'."; }; }
not_called() { if grep -qF -- "$1" "$TEST_LOG"; then show; fail "unexpected call '$1'."; fi; }

# Without private settings nothing runs.
for arguments in "check --revision $main" "build --revision $main" "upload --build 100"; do
  # shellcheck disable=SC2086
  refuses "mode 700" $arguments
done
mkdir -m 755 "$work/home"
refuses "mode 700" check --revision "$main"
chmod 700 "$work/home"
refuses "release.env with mode 600" check --revision "$main"
touch "$work/key.p8" "$work/signing.keychain-db"
printf '%s\n' "$password" > "$work/password"
settings() {
  cat > "$work/home/release.env" <<ENV
ASC_KEY_ID=$key_id
ASC_ISSUER_ID=$issuer
ASC_KEY_PATH=$work/key.p8
APPLE_TEAM_ID=ABCDE12345
SIGNING_KEYCHAIN=$work/signing.keychain-db
SIGNING_KEYCHAIN_PASSWORD_FILE="$work/password"
JAVA_HOME=/path with spaces/\$(touch "$work/executed")
ENV
  chmod 600 "$work/home/release.env"
}
settings
chmod 644 "$work/home/release.env"
refuses "release.env with mode 600" check --revision "$main"
settings
sed -i '' /ASC_ISSUER_ID/d "$work/home/release.env"
refuses "ASC_ISSUER_ID is missing" check --revision "$main"
settings
mv "$work/key.p8" "$work/moved.p8"
refuses "ASC_KEY_PATH points to a missing file" check --revision "$main"
mv "$work/moved.p8" "$work/key.p8"
[ ! -s "$TEST_LOG" ] || fail "a tool ran without complete settings."

# Only a full SHA on origin/main. The settings file is shared, read and never run.
refuses "full commit SHA" check --revision "${main:0:12}"
refuses "full commit SHA" check --revision main
refuses "not on origin/main" check --revision "$stray"
refuses "release-ios-beta.sh check" distribute --build 100
refuses "release-ios-beta.sh check" upload --build 100 --revision "$main"

# A build needs a passed check of the same commit.
refuses "run check for $main first" build --revision "$main"
TEST_FAIL="test" refuses "" check --revision "$main"
refuses "run check for $main first" build --revision "$main"
TEST_BREAK=privacy refuses "NSPrivacyTracking" check --revision "$main"
passes check --revision "$main"
refuses "run check for $next first" build --revision "$next"
passes check --revision "$main"
called "static checks"
called "id=AAAAAAAA-0000-0000-0000-000000000001 test"
called "id=AAAAAAAA-0000-0000-0000-000000000003 test"
called "MARKETING_VERSION=1.2.3 CURRENT_PROJECT_VERSION=1 CODE_SIGNING_ALLOWED=NO archive"
not_called "-allowProvisioningUpdates"
not_called "security"
not_called "altool"
[ ! -e "$work/executed" ] || fail "the settings file was run."
echo '# edited' >> "$repo/scripts/release-ios-beta.sh"
refuses "this script is not the one in $main" build --revision "$main" --dry-run
git -C "$repo" checkout -q -- scripts/release-ios-beta.sh

# A dry run signs and inspects, and keeps neither the IPA nor a number.
passes build --revision "$main" --dry-run
called "export destination=export"
called "export method=app-store-connect"
called "export testFlightInternalTestingOnly=true"
called "export manageAppVersionAndBuildNumber=false"
called "PASSWORD-ON-STDIN"
not_called "altool"
[ ! -e "$work/home/build-number" ] || fail "a dry run took a build number."
[ ! -e "$work/home/release.lock" ] || fail "the lock was left behind."

# An IPA that differs from the plan in any bundle is refused.
broken() { # what, bundle suffix, expected message
  TEST_BREAK=$1 TEST_SUFFIX=$2 refuses "$3" build --revision "$main" --dry-run
}
for suffix in '' .share .widget; do
  broken version "$suffix" "the version of"
  broken build "$suffix" "the build of"
  broken id "$suffix" "the bundle ID of"
  broken debug "$suffix" "signed for development"
done
broken group .share "the App Group of RistaShare.appex"
broken group '' "the App Group of Rista.app"
broken extra-group .widget "the App Group of RistaWidget.appex"
broken signature none "is not valid"
TEST_TEAM=ZZZZZ99999 refuses "another team" build --revision "$main" --dry-run
TEST_FAIL=security refuses "could not be unlocked" build --revision "$main" --dry-run
[ ! -e "$work/home/build-number" ] || fail "a dry run took a build number."

# Numbers start at 100, continue the shared counter and are never reused.
passes build --revision "$main"
called "CURRENT_PROJECT_VERSION=100"
not_called "altool"
same "the counter" "$(cat "$work/home/build-number")" 100
ipa=$work/home/ios/100/Rista.ipa
same "the digest in the manifest" "$(value "$work/home/ios/100/manifest.json" sha256)" "$(shasum -a 256 "$ipa" | cut -d ' ' -f 1)"
same "the commit in the manifest" "$(value "$work/home/ios/100/manifest.json" commit)" "$main"
[ -d "$work/home/ios/100/Rista.xcarchive" ] || fail "the archive was not kept."
echo 140 > "$work/home/build-number"
TEST_FAIL=-exportArchive refuses "" build --revision "$main"
same "the counter" "$(cat "$work/home/build-number")" 141
passes build --revision "$main"
called "CURRENT_PROJECT_VERSION=142"
echo many > "$work/home/build-number"
refuses "does not hold a build number" build --revision "$main"
echo $$ > "$work/home/release.lock"
refuses "another release is running" build --revision "$main"
sleep 0 &
wait $!
echo $! > "$work/home/release.lock"
refuses "a stopped release left" build --revision "$main" --dry-run
rm "$work/home/release.lock"

# Upload takes exactly the inspected IPA, once, after a typed confirmation.
confirmation="1.2.3 (100) $main"
refuses "there is no inspected build 101" upload --build 101 --confirm "$confirmation"
refuses "this needs --confirm" upload --build 100
refuses "this needs --confirm" upload --build 100 --confirm yes
refuses "this needs --confirm" upload --build 142 --confirm "$confirmation"
not_called "altool"
cp "$ipa" "$work/kept.ipa"
cp "$work/home/ios/142/Rista.ipa" "$ipa"
refuses "not the one that was inspected" upload --build 100 --confirm "$confirmation"
not_called "altool"
cp "$work/kept.ipa" "$ipa"
TEST_FAIL=--validate-app refuses "" upload --build 100 --confirm "$confirmation"
not_called "--upload-package"
passes upload --build 100 --confirm "$confirmation"
called "altool --validate-app $ipa"
called "altool --upload-package $ipa"
not_called "xcodebuild"
refuses "already uploaded" upload --build 100 --confirm "$confirmation"
not_called "altool"
TEST_FAIL=--upload-package refuses "" upload --build 142 --confirm "1.2.3 (142) $main"
refuses "may have arrived" upload --build 142 --confirm "1.2.3 (142) $main"
not_called "altool"

echo "test-ios-release: OK"
