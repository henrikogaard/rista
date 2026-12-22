#!/usr/bin/env bash
# Build Rísta for Android and move it through Google Play internal testing.
#
#   release-android-beta.sh check --revision SHA
#       Tests, lint, unsigned bundle and inspection. Needs no keys or settings.
#   release-android-beta.sh build --revision SHA [--dry-run]
#       Signs and inspects a bundle, then keeps it with a receipt. A dry run
#       takes no build number and deletes the bundle.
#   release-android-beta.sh upload CODE --notes-file FILE [--language en-US] --confirm TEXT
#       Sends that bundle to the internal track as a draft. Testers get nothing.
#   release-android-beta.sh distribute CODE --confirm TEXT
#       Gives the draft to the internal testers.
#   release-android-beta.sh halt CODE --confirm TEXT
#       Stops new installs of a distributed build.
#   release-android-beta.sh status
#       Lists the releases on every Google Play track. Changes nothing.
#
# SHA is a full commit on origin/main. Without --confirm, upload, distribute and
# halt show what they would do and the text to type. No other track is changed.
# Settings, build numbers and receipts live in ~/.rista-release. See
# docs/play-testing.md.
set -euo pipefail
umask 077

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
STATE="${RISTA_RELEASE_HOME:-$HOME/.rista-release}"
CHECKS="https://api.github.com/repos/henrikogaard/rista/commits"
PACKAGE=no.ogard.rista
TARGET_SDK=36
FIRST_CODE=100

fail() { echo "release-android-beta: $1" >&2; exit "${2:-1}"; }
usage() { sed -n '2,/^set -euo/{/^set/d;s/^# \{0,1\}//;p;}' "${BASH_SOURCE[0]}"; }

# ── Arguments ────────────────────────────────────────────────────────────────
command="${1:-help}"
[[ $# -eq 0 ]] || shift
revision="" code="" notes="" language=en-US confirm="" dry_run=false
case "$command" in
  upload | distribute | halt)
    code="${1:-}"
    [[ "$code" =~ ^[1-9][0-9]*$ ]] || fail "$command needs the build number." 2
    shift ;;
  check | build | status) ;;
  help | -h | --help) usage; exit 0 ;;
  *) usage >&2; exit 2 ;;
esac
while [[ $# -gt 0 ]]; do
  case "$command $1" in
    "check --revision" | "build --revision") revision="${2:-}"; shift ;;
    "build --dry-run") dry_run=true ;;
    "upload --notes-file") notes="${2:-}"; shift ;;
    "upload --language") language="${2:-}"; shift ;;
    "upload --confirm" | "distribute --confirm" | "halt --confirm") confirm="${2:-}"; shift ;;
    *) fail "$command does not take $1." 2 ;;
  esac
  [[ $# -gt 0 ]] || fail "The last option needs a value." 2
  shift
done

# ── Settings outside the checkout ────────────────────────────────────────────
# release.env holds plain KEY=VALUE lines. It is read, never run, so settings
# for other platforms stay out of this script and the programs it starts.
setting() {
  local value
  [[ -f "$STATE/release.env" ]] || return 0
  value="$(sed -n "s/^$1=//p" "$STATE/release.env" | tail -1)"
  value="${value#[\"\']}"
  printf '%s' "${value%[\"\']}"
}

need_state() {
  [[ -d "$STATE" ]] || fail "$STATE is missing, so this is not the release Mac. See docs/play-testing.md."
  [[ -n "$(find "$STATE/" -prune -perm 700)" ]] || fail "$STATE must have mode 700."
  [[ -n "$(find "$STATE/release.env" -prune -perm 600 2>/dev/null)" ]] || fail "$STATE/release.env must exist with mode 600."
}

# Prints the full path in a setting. The file must exist outside the checkout.
private_file() {
  local path folder
  path="$(setting "$1")"
  [[ -n "$path" ]] || fail "$1 is missing from $STATE/release.env."
  [[ "$path" == /* && -f "$path" ]] || fail "$1 must be the full path of a file."
  folder="$(cd "$(dirname "$path")" && pwd -P)"
  case "$folder/" in "$ROOT"/*) fail "$1 points inside the checkout. Move the file out." ;; esac
  printf '%s' "$path"
}

need_tools() {
  local name value
  for name in JAVA_HOME ANDROID_HOME GRADLE_USER_HOME; do
    value="${!name:-$(setting "$name")}"
    [[ -z "$value" ]] || export "$name=$value"
  done
  [[ -x "${JAVA_HOME:-}/bin/keytool" ]] || fail "Set JAVA_HOME to a JDK 17 or later."
  [[ -d "${ANDROID_HOME:-}" ]] || fail "Set ANDROID_HOME to the Android SDK."
}

WORK="$(mktemp -d "${TMPDIR:-/tmp}/rista-android.XXXXXX")"
lock=""
cleanup() {
  rm -rf "$WORK"
  [[ -z "$lock" ]] || rm -f "$lock"
}
trap cleanup EXIT

# One release at a time. The lock and the build numbers are shared with iOS.
take_lock() {
  local file="$STATE/release.lock" owner
  if ! (set -o noclobber; echo "$$" >"$file") 2>/dev/null; then
    owner="$(cat "$file" 2>/dev/null || true)"
    if [[ "$owner" =~ ^[0-9]+$ ]] && kill -0 "$owner" 2>/dev/null; then
      fail "Another release is running (process $owner)."
    fi
    fail "A stopped release left $file. Check that nothing is running, then delete it."
  fi
  lock="$file"
}

next_code() {
  local last=$((FIRST_CODE - 1))
  if [[ -f "$STATE/build-number" ]]; then
    last="$(tr -d '[:space:]' <"$STATE/build-number")"
    [[ "$last" =~ ^[0-9]+$ ]] || fail "$STATE/build-number does not hold a number."
  fi
  echo $((last + 1 > FIRST_CODE ? last + 1 : FIRST_CODE))
}

# ── Source and gates ─────────────────────────────────────────────────────────
export_source() {
  [[ "$revision" =~ ^[0-9a-f]{40}$ ]] || fail "--revision needs a full 40-character commit SHA." 2
  git -C "$ROOT" fetch --quiet --no-tags origin +refs/heads/main:refs/remotes/origin/main
  git -C "$ROOT" merge-base --is-ancestor "$revision" refs/remotes/origin/main 2>/dev/null ||
    fail "$revision is not on origin/main."
  # An export holds the commit and nothing else, whatever the checkout looks like.
  mkdir "$WORK/source"
  git -C "$ROOT" archive "$revision" | tar -x -C "$WORK/source"
  # An older or edited copy could sign or upload without a check that the commit has.
  local script
  for script in release-android-beta.sh play-publish.mjs; do
    cmp -s "$ROOT/scripts/$script" "$WORK/source/scripts/$script" ||
      fail "$script is not the one in $revision. Check out that commit in the release clone."
  done
  version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$WORK/source/Cargo.toml" | head -1)"
  [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "Cargo.toml has no X.Y.Z version."
}

# The emulator tests run on GitHub, because no Mac here runs an emulator.
need_ci() {
  curl -fsSL "$CHECKS/$revision/check-runs?per_page=100" >"$WORK/checks.json" ||
    fail "Could not read the CI result for $revision."
  python3 -I - "$WORK/checks.json" <<'PY' || fail "CI has not passed for $revision. Run it on that commit first."
import json, sys
runs = {}
for run in json.load(open(sys.argv[1]))["check_runs"]:
    if run["name"].startswith("Android ") and run["app"]["slug"] == "github-actions":
        runs.setdefault(run["name"], set()).add(run["conclusion"])
for name in sorted(runs):
    print(f"CI: {name}: {', '.join(sorted(map(str, runs[name])))}")
kinds = [any(name.startswith(kind) for name in runs) for kind in ("Android build", "Android emulator")]
sys.exit(not (all(kinds) and all("success" in found for found in runs.values())))
PY
}

gradle() { (cd "$WORK/source/android" && ./gradlew --no-daemon --console=plain "$@"); }

# Reads the finished bundle itself, not the build's intermediate files.
inspect() {
  gradle --quiet dumpBundleManifest "-PristaBundle=$bundle" "-PristaVersionCode=$code"
  python3 -I - "$WORK/source/android/build/bundle-manifest.xml" \
    "package=$PACKAGE" "versionName=$version" "versionCode=$code" "targetSdkVersion=$TARGET_SDK" <<'PY' ||
import sys
import xml.etree.ElementTree as tree
android = "{http://schemas.android.com/apk/res/android}"
root = tree.parse(sys.argv[1]).getroot()
app, sdk = root.find("application"), root.find("uses-sdk")
found = {
    "package": root.get("package"),
    "versionName": root.get(android + "versionName"),
    "versionCode": root.get(android + "versionCode"),
    "targetSdkVersion": sdk.get(android + "targetSdkVersion"),
}
wrong = [f"{key} is {found[key]}, expected {value}"
         for key, value in (item.split("=", 1) for item in sys.argv[2:]) if found[key] != value]
wrong += [f"{key} is on" for key in ("debuggable", "testOnly") if app.get(android + key, "false") != "false"]
wrong += [f"permission {item.get(android + 'name')}" for item in root.iter() if item.tag.startswith("uses-permission")]
print("\n".join(f"Bundle: {line}" for line in wrong), end="\n" if wrong else "", file=sys.stderr)
sys.exit(bool(wrong))
PY
    fail "The bundle did not pass inspection."
  echo "Bundle: $PACKAGE $version ($code), target SDK $TARGET_SDK, not debuggable, no permissions"
}

inspect_signer() {
  local expected found verified
  expected="$(tr -d ':[:space:]' <<<"$1" | tr '[:upper:]' '[:lower:]')"
  [[ "$expected" =~ ^[0-9a-f]{64}$ ]] || fail "RISTA_ANDROID_UPLOAD_CERT_SHA256 must be a SHA-256 fingerprint."
  # jarsigner exits 0 for an unsigned file, so read what it says.
  verified="$("$JAVA_HOME/bin/jarsigner" -J-Duser.language=en -verify "$bundle" 2>&1)" || true
  if [[ "$verified" != *"jar verified"* || "$verified" == *"unsigned entries"* ]]; then
    fail "The bundle is not fully signed."
  fi
  found="$("$JAVA_HOME/bin/keytool" -J-Duser.language=en -printcert -jarfile "$bundle" |
    sed -n 's/^[[:space:]]*SHA-\{0,1\}256: //p' | tr -d ':[:blank:]' | tr '[:upper:]' '[:lower:]' | sort -u)"
  [[ "$found" == "$expected" ]] || fail "The bundle has another signer: ${found:-none}, expected $expected."
  signer="$found"
  echo "Signer: $signer"
}

digest() { shasum -a 256 "$1" | cut -d ' ' -f 1; }

# ── check and build ──────────────────────────────────────────────────────────
make_bundle() {
  local signing="" fingerprint="" folder
  if [[ "$command" == build ]]; then
    need_state
    signing="$(private_file RISTA_ANDROID_SIGNING_PROPERTIES)"
    fingerprint="$(setting RISTA_ANDROID_UPLOAD_CERT_SHA256)"
    [[ -n "$fingerprint" ]] || fail "RISTA_ANDROID_UPLOAD_CERT_SHA256 is missing from $STATE/release.env."
  fi
  need_tools
  export_source
  echo "Rísta $version from $revision"
  if [[ "$command" == build ]]; then
    if $dry_run; then echo "Dry run: the CI result is not checked."; else need_ci; fi
    take_lock
    code="$(next_code)"
  else
    code=1
  fi
  # Tests and lint never see the signing settings.
  unset RISTA_ANDROID_SIGNING_PROPERTIES
  gradle "-PristaVersionCode=$code" testDebugUnitTest testReleaseUnitTest lintRelease
  if [[ "$command" == build ]] && ! $dry_run; then
    # A number is used once, also when a later step fails.
    echo "$code" >"$STATE/build-number.new"
    mv "$STATE/build-number.new" "$STATE/build-number"
  fi
  RISTA_ANDROID_SIGNING_PROPERTIES="$signing" gradle "-PristaVersionCode=$code" bundleRelease
  bundle="$WORK/Rista-$version-$code.aab"
  cp "$WORK/source/android/build/outputs/bundle/release/Rista-release.aab" "$bundle"
  inspect
  if [[ "$command" == check ]]; then
    echo "Checked $version from $revision. The bundle is unsigned and was deleted."
    return
  fi
  inspect_signer "$fingerprint"
  sha256="$(digest "$bundle")"
  echo "SHA-256: $sha256"
  if $dry_run; then
    echo "Dry run finished. Build number $code is still free and the bundle was deleted."
    return
  fi
  folder="$STATE/android/$code"
  mkdir -p "$STATE/android"
  mkdir "$folder" || fail "$folder already exists."
  mv "$bundle" "$folder/"
  python3 -I - "$folder/receipt.json" "versionName=$version" "versionCode=$code" "commit=$revision" \
    "bundle=$(basename "$bundle")" "sha256=$sha256" "signerSha256=$signer" "targetSdk=$TARGET_SDK" "package=$PACKAGE" <<'PY'
import datetime, json, sys
receipt = dict(item.split("=", 1) for item in sys.argv[2:])
receipt["builtAt"] = datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")
with open(sys.argv[1], "w") as file:
    file.write(json.dumps(receipt, indent=2) + "\n")
PY
  echo "Kept in $folder. Nothing was uploaded."
}

# ── upload, distribute and halt ──────────────────────────────────────────────
publish() {
  local folder="$STATE/android/$code" account answer expected field status=0
  local -a arguments=()
  need_state
  [[ -f "$folder/receipt.json" ]] || fail "There is no receipt for build $code in $STATE/android."
  for field in versionName commit bundle sha256; do
    answer="$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))[sys.argv[2]])' "$folder/receipt.json" "$field")"
    case "$field" in
      versionName) version="$answer" ;;
      commit) revision="$answer" ;;
      bundle) bundle="$folder/$answer" ;;
      sha256) sha256="$answer" ;;
    esac
  done
  echo "Rísta $version ($code) from $revision"
  echo "SHA-256: $sha256"
  case "$command" in
    upload)
      [[ -f "$notes" ]] || fail "upload needs --notes-file with the text testers see." 2
      [[ -f "$bundle" && "$(digest "$bundle")" == "$sha256" ]] || fail "The bundle is not the one that was inspected."
      expected="upload $version ($code) from ${revision:0:12}"
      arguments=(--sha256 "$sha256" --aab "$bundle" --name "$version ($code)" --notes "$notes" --language "$language")
      echo "Track: internal, as a draft. Release notes ($language):"
      sed 's/^/  /' "$notes" ;;
    distribute)
      expected="distribute $version ($code) to internal testers"
      arguments=(--sha256 "$sha256")
      echo "Track: internal. The testers get this build." ;;
    halt)
      expected="halt $version ($code)"
      echo "Track: internal. New installs stop. Installed copies stay." ;;
  esac
  if [[ "$confirm" != "$expected" ]]; then
    echo "Nothing was sent. To go on, repeat the command with --confirm \"$expected\"" >&2
    exit 2
  fi
  account="$(private_file RISTA_PLAY_SERVICE_ACCOUNT)"
  take_lock
  answer="$folder/$command-$(date -u +%Y%m%dT%H%M%SZ).json"
  node "$ROOT/scripts/play-publish.mjs" "$command" --service-account "$account" --code "$code" \
    ${arguments[@]+"${arguments[@]}"} >"$answer" || status=$?
  if [[ $status -ne 0 ]]; then
    rm -f "$answer"
    if [[ "$command" == halt ]]; then
      echo "Google Play halts a build only when an earlier one was distributed. Otherwise pause the track in Play Console." >&2
    fi
    exit "$status"
  fi
  echo "Done. Every other track is unchanged. Record: $answer"
}

case "$command" in
  check | build) make_bundle ;;
  upload | distribute | halt) publish ;;
  status)
    need_state
    account="$(private_file RISTA_PLAY_SERVICE_ACCOUNT)"
    node "$ROOT/scripts/play-publish.mjs" status --service-account "$account" ;;
esac
