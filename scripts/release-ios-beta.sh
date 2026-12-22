#!/usr/bin/env bash
# Check, sign and upload one iPhone and iPad beta from an exact commit on main.
#
#   scripts/release-ios-beta.sh check  --revision SHA
#   scripts/release-ios-beta.sh build  --revision SHA [--dry-run]
#   scripts/release-ios-beta.sh upload --build NUMBER --confirm "VERSION (NUMBER) SHA"
#
# check runs the tests and an unsigned archive. It never contacts Apple.
# build signs and inspects an IPA. Signing can register identifiers, profiles and
# certificates with Apple, also with --dry-run, which keeps neither the IPA nor a number.
# upload sends that inspected IPA to App Store Connect. No command distributes a build.
#
# Runs only on the release Mac, with settings in ~/.rista-release. See docs/testflight.md.
set -euo pipefail
{ set +x; } 2>/dev/null
umask 077

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
home=${RISTA_RELEASE_HOME:-$HOME/.rista-release}
app_id=no.ogard.rista.mobile
app_group=group.no.ogard.rista.mobile

fail() { echo "release-ios-beta: $*" >&2; exit 1; }
usage() { sed -n '3,5p' "${BASH_SOURCE[0]}" | cut -c 5- >&2; exit 2; }

command=${1:-}
[ $# -eq 0 ] || shift
revision='' build='' confirm='' dry_run=''
while [ $# -gt 0 ]; do
  case $command:$1 in
    check:--revision | build:--revision) revision=${2:-} ;;
    upload:--build) build=${2:-} ;;
    upload:--confirm) confirm=${2:-} ;;
    build:--dry-run) dry_run=1; shift; continue ;;
    *) usage ;;
  esac
  [ $# -ge 2 ] || usage
  shift 2
done

# release.env holds plain KEY=VALUE lines, shared with the Android release. It is read, never run.
setting() {
  local value
  value=$(sed -n "s/^$1=//p" "$home/release.env" | tail -1)
  value=${value#[\"\']}
  printf '%s' "${value%[\"\']}"
}

# Messages name a setting and never show its value.
load_settings() {
  local name settings=$home/release.env
  [ -d "$home" ] && [ "$(stat -f %Lp "$home")" = 700 ] ||
    fail "needs $home with mode 700. See docs/testflight.md."
  [ -f "$settings" ] && [ "$(stat -f %Lp "$settings")" = 600 ] || fail "needs $settings with mode 600."
  for name in ASC_KEY_ID ASC_ISSUER_ID ASC_KEY_PATH APPLE_TEAM_ID SIGNING_KEYCHAIN SIGNING_KEYCHAIN_PASSWORD_FILE; do
    printf -v "$name" '%s' "$(setting "$name")"
  done
  for name in ASC_KEY_ID ASC_ISSUER_ID ASC_KEY_PATH APPLE_TEAM_ID; do
    [ -n "${!name}" ] || fail "$name is missing from $settings."
  done
  [[ $ASC_KEY_ID =~ ^[A-Z0-9]+$ ]] || fail "ASC_KEY_ID is not a key ID."
  [[ $ASC_ISSUER_ID =~ ^[0-9a-fA-F-]+$ ]] || fail "ASC_ISSUER_ID is not an issuer ID."
  [[ $APPLE_TEAM_ID =~ ^[A-Z0-9]{10}$ ]] || fail "APPLE_TEAM_ID is not a team ID."
  [ -z "$SIGNING_KEYCHAIN" ] || [ -n "$SIGNING_KEYCHAIN_PASSWORD_FILE" ] ||
    fail "SIGNING_KEYCHAIN also needs SIGNING_KEYCHAIN_PASSWORD_FILE."
  for name in ASC_KEY_PATH SIGNING_KEYCHAIN SIGNING_KEYCHAIN_PASSWORD_FILE; do
    [ -z "${!name}" ] || [ -f "${!name}" ] || fail "$name points to a missing file."
  done
}

# Apple's tools repeat their arguments in the output.
hide() {
  sed -l -e "s|$ASC_KEY_PATH|<hidden>|g" -e "s|$ASC_KEY_ID|<hidden>|g" -e "s|$ASC_ISSUER_ID|<hidden>|g"
}

work='' lock=''
cleanup() {
  [ -z "$work" ] || rm -rf "$work"
  [ -z "$lock" ] || rm -f "$lock"
}
trap cleanup EXIT

# The Android release shares this lock and the build number.
take_lock() {
  local file=$home/release.lock pid
  if ! (set -C; echo $$ > "$file") 2>/dev/null; then
    pid=$(cat "$file" 2>/dev/null || true)
    if [[ $pid =~ ^[0-9]+$ ]] && kill -0 "$pid" 2>/dev/null; then fail "another release is running (pid $pid)."; fi
    fail "a stopped release left $file. Check that nothing is running and delete the file."
  fi
  lock=$file
}

# Builds come from a clean export, so local changes never reach one.
take_revision() {
  [[ $revision =~ ^[0-9a-f]{40}$ ]] || fail "--revision needs a full commit SHA of 40 characters."
  git -C "$root" fetch --quiet --no-tags origin +refs/heads/main:refs/remotes/origin/main
  git -C "$root" merge-base --is-ancestor "$revision" refs/remotes/origin/main 2>/dev/null ||
    fail "$revision is not on origin/main."
  source=$work/source
  mkdir "$source"
  git -C "$root" archive "$revision" | tar -x -C "$source"
  # An older or edited copy of this script could sign without a check that the commit has.
  cmp -s "$root/scripts/release-ios-beta.sh" "$source/scripts/release-ios-beta.sh" ||
    fail "this script is not the one in $revision. Check out that commit in the release clone."
  version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$source/Cargo.toml" | head -1)
  [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "Cargo.toml has no X.Y.Z version."
  project=(-project "$source/ios/Rista.xcodeproj" -scheme Rista -derivedDataPath "$work/DerivedData")
}

archive() { # build number, more settings
  local number=$1
  shift
  xcodebuild "${project[@]}" -configuration Release -destination generic/platform=iOS \
    -archivePath "$work/Rista.xcarchive" "MARKETING_VERSION=$version" "CURRENT_PROJECT_VERSION=$number" \
    "$@" archive 2>&1 | hide
}

value() { # plist, key path
  local found
  if found=$(plutil -extract "$2" raw -o - "$1" 2>/dev/null); then printf '%s' "$found"; fi
}

same() { [ "$2" = "$3" ] || fail "$1 is '$2', expected '$3'."; }

inspect() { # app, build number, signed
  local app=$1 number=$2 signed=${3:-} bundle name groups wanted entitlements=$work/entitlements.plist
  same "the extension list" "$(cd "$app/PlugIns" && echo *)" "RistaShare.appex RistaWidget.appex"
  for name in '' .share .widget; do
    case $name in
      .share) bundle=$app/PlugIns/RistaShare.appex wanted="[\"$app_group\"]" ;;
      .widget) bundle=$app/PlugIns/RistaWidget.appex wanted='' ;;
      *) bundle=$app wanted="[\"$app_group\"]" ;;
    esac
    same "the bundle ID of ${bundle##*/}" "$(value "$bundle/Info.plist" CFBundleIdentifier)" "$app_id$name"
    same "the version of ${bundle##*/}" "$(value "$bundle/Info.plist" CFBundleShortVersionString)" "$version"
    same "the build of ${bundle##*/}" "$(value "$bundle/Info.plist" CFBundleVersion)" "$number"
    [ -n "$signed" ] || continue
    codesign --verify --strict "$bundle" || fail "the signature of ${bundle##*/} is not valid."
    codesign -d --entitlements - --xml "$bundle" > "$entitlements" 2>/dev/null
    [ "$(value "$entitlements" application-identifier)" = "$APPLE_TEAM_ID.$app_id$name" ] ||
      fail "${bundle##*/} is signed for another team or app."
    [ "$(value "$entitlements" get-task-allow)" != true ] || fail "${bundle##*/} is signed for development."
    groups=$(plutil -extract 'com\.apple\.security\.application-groups' json -o - "$entitlements" 2>/dev/null) || groups=''
    same "the App Group of ${bundle##*/}" "$groups" "$wanted"
  done
  same "ITSAppUsesNonExemptEncryption" "$(value "$app/Info.plist" ITSAppUsesNonExemptEncryption)" false
  same "the icon" "$(value "$app/Info.plist" CFBundleIcons.CFBundlePrimaryIcon.CFBundleIconName)" AppIcon
  [ -f "$app/Assets.car" ] || fail "the app has no asset catalog."
  same "NSPrivacyTracking" "$(value "$app/PrivacyInfo.xcprivacy" NSPrivacyTracking)" false
  for name in en nb; do
    [ -n "$(value "$app/$name.lproj/InfoPlist.strings" NSPhotoLibraryAddUsageDescription)" ] ||
      fail "the photo text is missing in $name."
  done
}

inspect_ipa() { # IPA, build number
  rm -rf "$work/ipa"
  ditto -x -k "$1" "$work/ipa"
  inspect "$work/ipa/Payload/Rista.app" "$2" signed
}

run_check() {
  local kind udid
  take_revision
  bash "$source/scripts/test-ios-release.sh"
  for kind in iPhone iPad; do
    udid=$(xcrun simctl list devices available | sed -nE "s/^ +$kind.*\(([0-9A-F-]{36})\) \(Shutdown\).*/\1/p" | tail -1)
    [ -n "$udid" ] || fail "no idle $kind simulator is available."
    xcodebuild "${project[@]}" -destination "platform=iOS Simulator,id=$udid" test 2>&1 | hide
  done
  archive 1 CODE_SIGNING_ALLOWED=NO
  inspect "$work/Rista.xcarchive/Products/Applications/Rista.app" 1
  mkdir -p "$home/ios"
  date -u +%Y-%m-%dT%H:%M:%SZ > "$home/ios/checked-$revision"
  echo "Checked $version at $revision. Nothing was signed or sent."
}

run_build() {
  local number=1 out counter=$home/build-number auth keychain=() last=99
  take_revision
  [ -f "$home/ios/checked-$revision" ] || fail "run check for $revision first."
  take_lock
  if [ -z "$dry_run" ]; then
    # Taken before the build and never given back, so a number always means one build.
    if [ -f "$counter" ]; then last=$(tr -d '[:space:]' < "$counter"); fi
    [[ $last =~ ^[1-9][0-9]{0,8}$ ]] || fail "$counter does not hold a build number."
    number=$((last < 100 ? 100 : last + 1))
    out=$home/ios/$number
    [ ! -e "$out" ] || fail "$out already exists."
    echo "$number" > "$counter.new"
    mv "$counter.new" "$counter"
  fi

  if [ -n "$SIGNING_KEYCHAIN" ]; then
    # Through standard input, so the password never shows in the process list.
    printf 'unlock-keychain -p "%s" "%s"\n' "$(tr -d '\n' < "$SIGNING_KEYCHAIN_PASSWORD_FILE")" "$SIGNING_KEYCHAIN" |
      security -i >/dev/null 2>&1 || fail "SIGNING_KEYCHAIN could not be unlocked."
    keychain=("OTHER_CODE_SIGN_FLAGS=--keychain $SIGNING_KEYCHAIN")
  fi
  auth=(-allowProvisioningUpdates -authenticationKeyPath "$ASC_KEY_PATH"
    -authenticationKeyID "$ASC_KEY_ID" -authenticationKeyIssuerID "$ASC_ISSUER_ID")
  archive "$number" "DEVELOPMENT_TEAM=$APPLE_TEAM_ID" ${keychain[@]+"${keychain[@]}"} "${auth[@]}"
  cat > "$work/export.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>method</key><string>app-store-connect</string>
	<key>destination</key><string>export</string>
	<key>teamID</key><string>$APPLE_TEAM_ID</string>
	<key>signingStyle</key><string>automatic</string>
	<key>manageAppVersionAndBuildNumber</key><false/>
	<key>testFlightInternalTestingOnly</key><true/>
	<key>uploadSymbols</key><true/>
</dict>
</plist>
PLIST
  xcodebuild -exportArchive -archivePath "$work/Rista.xcarchive" -exportPath "$work/export" \
    -exportOptionsPlist "$work/export.plist" "${auth[@]}" 2>&1 | hide
  inspect_ipa "$work/export/Rista.ipa" "$number"
  if [ -n "$dry_run" ]; then
    echo "Dry run passed for $version at $revision. Nothing was kept or uploaded."
    return
  fi

  mkdir -p "$home/ios"
  mkdir "$out"
  mv "$work/export/Rista.ipa" "$work/Rista.xcarchive" "$out/"
  cat > "$out/manifest.json" <<JSON
{
  "version": "$version",
  "build": "$number",
  "commit": "$revision",
  "sha256": "$(shasum -a 256 "$out/Rista.ipa" | cut -d ' ' -f 1)",
  "xcode": "$(xcodebuild -version | tr '\n' ' ' | sed 's/ $//')",
  "built": "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
}
JSON
  echo "Signed and inspected. Nothing was uploaded. Files are in $out."
  cat "$out/manifest.json"
  echo "After approval: scripts/release-ios-beta.sh upload --build $number --confirm \"$version ($number) $revision\""
}

run_upload() {
  local out=$home/ios/$build manifest wanted auth
  [[ $build =~ ^[1-9][0-9]*$ ]] || fail "--build needs a build number."
  manifest=$out/manifest.json
  [ -f "$manifest" ] && [ -f "$out/Rista.ipa" ] || fail "there is no inspected build $build in $home/ios."
  version=$(value "$manifest" version)
  wanted="$version ($build) $(value "$manifest" commit)"
  [ "$confirm" = "$wanted" ] || fail "this needs --confirm \"$wanted\"."
  take_lock
  [ ! -e "$out/uploaded" ] || fail "build $build is already uploaded."
  [ ! -e "$out/upload-started" ] ||
    fail "an earlier upload of build $build may have arrived. Look in App Store Connect first. See docs/testflight.md."
  [ "$(shasum -a 256 "$out/Rista.ipa" | cut -d ' ' -f 1)" = "$(value "$manifest" sha256)" ] ||
    fail "the IPA is not the one that was inspected."
  inspect_ipa "$out/Rista.ipa" "$build"

  auth=(--api-key "$ASC_KEY_ID" --api-issuer "$ASC_ISSUER_ID" --p8-file-path "$ASC_KEY_PATH")
  xcrun altool --validate-app "$out/Rista.ipa" "${auth[@]}" 2>&1 | hide
  date -u +%Y-%m-%dT%H:%M:%SZ > "$out/upload-started"
  xcrun altool --upload-package "$out/Rista.ipa" "${auth[@]}" 2>&1 | hide
  mv "$out/upload-started" "$out/uploaded"
  echo "Uploaded $wanted. Apple is processing it and no tester has it yet."
}

case $command in
  check | build) [ -n "$revision" ] || usage ;;
  upload) [ -n "$build" ] || usage ;;
  *) usage ;;
esac
load_settings
work=$(mktemp -d "${TMPDIR:-/tmp}/rista-ios.XXXXXX")
"run_$command"
