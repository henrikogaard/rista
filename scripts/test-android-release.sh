#!/usr/bin/env bash
# Runs the Android release script and its publisher against fake build tools and
# a fake Google Play on this machine. Needs git, node and python3. Reads no real
# settings and contacts nothing outside.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/rista-android-test.XXXXXX")"
WORK="$(cd "$WORK" && pwd -P)"
server=""
cleanup() {
  if [[ -n "$server" ]]; then
    kill "$server" 2>/dev/null || true
    wait "$server" 2>/dev/null || true
  fi
  rm -rf "$WORK"
}
trap cleanup EXIT

export TEST_WORK="$WORK" TEST_LOG="$WORK/calls.log" RISTA_RELEASE_HOME="$WORK/state"
export HOME="$WORK/home" GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test@example.com GIT_COMMITTER_NAME=test GIT_COMMITTER_EMAIL=test@example.com
unset RISTA_ANDROID_SIGNING_PROPERTIES JAVA_HOME ANDROID_HOME GRADLE_USER_HOME
STATE="$RISTA_RELEASE_HOME"
OUT="$WORK/out.log"
SIGNER=$(printf 'ab%.0s' {1..32})
mkdir -p "$HOME" "$WORK/bin" "$WORK/jdk/bin" "$WORK/sdk" "$WORK/keys" "$STATE"
chmod 700 "$STATE"
: >"$TEST_LOG"

# ── Fake build tools ─────────────────────────────────────────────────────────
checkout="$WORK/checkout"
mkdir -p "$checkout/scripts" "$checkout/android"
cp "$ROOT/scripts/release-android-beta.sh" "$ROOT/scripts/play-publish.mjs" "$checkout/scripts/"
printf '[package]\nname = "rista"\nversion = "1.2.3"\n' >"$checkout/Cargo.toml"
cat >"$checkout/android/gradlew" <<'FAKE'
#!/usr/bin/env bash
set -eu
code=""
for word in "$@"; do case "$word" in -PristaVersionCode=*) code="${word#*=}" ;; esac; done
tasks="$(printf '%s\n' "$@" | grep -v '^-' | xargs)"
echo "gradle $tasks, code $code, signing ${RISTA_ANDROID_SIGNING_PROPERTIES:+on}" >>"$TEST_LOG"
case "$tasks" in
  *lintRelease*) [[ -z "${TEST_LINT_FAILS:-}" ]] ;;
  *bundleRelease*)
    mkdir -p build/outputs/bundle/release
    echo "bundle code=$code" >build/outputs/bundle/release/Rista-release.aab ;;
  *dumpBundleManifest*)
    mkdir -p build
    cat >build/bundle-manifest.xml <<XML
<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="no.ogard.rista"
  android:versionCode="$code" android:versionName="${TEST_VERSION:-1.2.3}">
  <uses-sdk android:minSdkVersion="26" android:targetSdkVersion="36"/>${TEST_MANIFEST:-}
  <application ${TEST_APPLICATION:-}/></manifest>
XML
    ;;
esac
FAKE
cat >"$WORK/jdk/bin/jarsigner" <<'FAKE'
#!/usr/bin/env bash
echo "${TEST_JARSIGNER:-jar verified.}"
FAKE
cat >"$WORK/jdk/bin/keytool" <<'FAKE'
#!/usr/bin/env bash
printf 'Certificate fingerprints:\n\t SHA1: 00:11\n\t SHA256: %s\n' "${TEST_SIGNER:-$(printf 'AB:%.0s' {1..31})AB}"
FAKE
cat >"$WORK/bin/curl" <<'FAKE'
#!/usr/bin/env bash
echo "curl ${*: -1}" >>"$TEST_LOG"
printf '{"check_runs":[{"name":"Android build","conclusion":"success","app":{"slug":"github-actions"}},
{"name":"Android emulator (API 36)","conclusion":"%s","app":{"slug":"github-actions"}},
{"name":"fmt, clippy, test","conclusion":"failure","app":{"slug":"github-actions"}}]}' "${TEST_CI:-success}"
FAKE
chmod +x "$checkout/android/gradlew" "$checkout/scripts/release-android-beta.sh" "$WORK/jdk/bin/"* "$WORK/bin/"*
export PATH="$WORK/bin:$PATH"

git init --quiet --bare --initial-branch=main "$WORK/origin.git"
git init --quiet --initial-branch=main "$checkout"
git -C "$checkout" add .
git -C "$checkout" commit --quiet -m main
git -C "$checkout" remote add origin "$WORK/origin.git"
git -C "$checkout" push --quiet origin main
MAIN="$(git -C "$checkout" rev-parse HEAD)"
git -C "$checkout" commit --quiet --allow-empty -m "not on main"
ASIDE="$(git -C "$checkout" rev-parse HEAD)"
# A build must not pick this up.
echo "exit 9" >"$checkout/android/gradlew"

# ── Fake Google Play ─────────────────────────────────────────────────────────
cat >"$WORK/play.mjs" <<'JS'
import { createHash, createVerify, generateKeyPairSync } from "node:crypto";
import { appendFileSync, existsSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";

const work = process.env.TEST_WORK;
const { publicKey, privateKey } = generateKeyPairSync("rsa", {
  modulusLength: 2048, publicKeyEncoding: { type: "spki", format: "pem" }, privateKeyEncoding: { type: "pkcs8", format: "pem" },
});
const email = "publisher@example.iam.gserviceaccount.com";
writeFileSync(`${work}/keys/play.json`, JSON.stringify({ client_email: email, private_key: privateKey }), { mode: 0o600 });

const copy = (value) => JSON.parse(JSON.stringify(value));
const live = {
  bundles: [],
  history: [],
  tracks: { production: [{ name: "old", versionCodes: ["7"], status: "completed" }], alpha: [], internal: [] },
};
let edit = null;
let next = 1;
const fault = (name) => existsSync(`${work}/fault`) && readFileSync(`${work}/fault`, "utf8").trim() === name;

function answer(method, url, body, headers) {
  const refuse = (status, message) => [status, { error: { code: status, message } }];
  if (url.pathname === "/token") {
    const [head, claims, signature] = new URLSearchParams(body.toString()).get("assertion").split(".");
    const { iss, aud, scope } = JSON.parse(Buffer.from(claims, "base64url"));
    const valid = createVerify("RSA-SHA256").update(`${head}.${claims}`).verify(publicKey, signature, "base64url");
    if (!valid || iss !== email || !aud.endsWith("/token") || !scope.endsWith("/androidpublisher"))
      return [400, { error: "invalid_grant", error_description: "Bad assertion" }];
    return [200, { access_token: "secret-access-token" }];
  }
  if (headers.authorization !== "Bearer secret-access-token") return refuse(401, "No token");
  const match = url.pathname.match(/^(\/upload)?\/androidpublisher\/v3\/applications\/no\.ogard\.rista\/edits(?:\/([^/:]+))?(.*)$/);
  if (!match) return refuse(404, "Unknown path");
  const [, upload, id, rest] = match;
  if (!id) {
    // A new edit drops the one that was open.
    edit = { id: `edit-${next++}`, ...copy(live) };
    return [200, { id: edit.id }];
  }
  if (!edit || edit.id !== id) return refuse(400, "This Edit has been deleted.");
  if (method === "DELETE") { edit = null; return [204]; }
  if (upload && rest === "/bundles") {
    const versionCode = Number(body.toString().match(/code=(\d+)/)[1]);
    const sha256 = fault("wrong-hash") ? "0".repeat(64) : createHash("sha256").update(body).digest("hex");
    edit.bundles.push({ versionCode, sha256 });
    return [200, { versionCode, sha256 }];
  }
  if (rest === "/bundles") return [200, { bundles: edit.bundles }];
  if (rest === "/tracks") {
    return [200, { tracks: Object.entries(edit.tracks).map(([track, releases]) => ({ track, releases })) }];
  }
  if (method === "PUT" && rest.startsWith("/tracks/")) {
    const track = rest.slice(8);
    // A request names the wanted changes, not the whole track.
    for (const release of JSON.parse(body).releases) {
      const code = release.versionCodes[0];
      let releases = edit.tracks[track].filter((item) => item.versionCodes[0] !== code);
      if (release.status === "completed") {
        releases = releases.filter((item) => item.status === "draft");
        edit.history.push(release);
      }
      if (release.status === "halted") {
        const fallback = edit.history.filter((item) => item.versionCodes[0] !== code).pop();
        if (!fallback) return refuse(400, "There is no earlier release to serve.");
        releases.push(fallback);
      }
      edit.tracks[track] = [release, ...releases];
    }
    if (fault("other-track")) edit.tracks.production = [];
    return [200, {}];
  }
  if (rest === ":validate") {
    // Someone saves a change in Play Console.
    if (fault("console-change")) edit = null;
    return [200, { id }];
  }
  if (rest === ":commit") {
    if (url.searchParams.get("changesInReviewBehavior") !== "ERROR_IF_IN_REVIEW") return refuse(400, "Would cancel a review");
    Object.assign(live, copy({ bundles: edit.bundles, history: edit.history, tracks: edit.tracks }));
    edit = null;
    writeFileSync(`${work}/live.json`, JSON.stringify(live.tracks));
    return fault("lost-answer") ? refuse(503, "Try later") : [200, { id }];
  }
  return refuse(404, "Unknown call");
}

const server = createServer(async (request, response) => {
  const parts = [];
  for await (const part of request) parts.push(part);
  const url = new URL(request.url, "http://127.0.0.1");
  appendFileSync(`${work}/play.log`, `${request.method} ${url.pathname}\n`);
  const [status, json] = answer(request.method, url, Buffer.concat(parts), request.headers);
  response.writeHead(status, { "Content-Type": "application/json" }).end(json && JSON.stringify(json));
});
server.listen(0, "127.0.0.1", () => writeFileSync(`${work}/port`, String(server.address().port)));
JS
node "$WORK/play.mjs" &
server=$!
for _ in {1..100}; do [[ -s "$WORK/port" ]] && break; sleep 0.1; done
[[ -s "$WORK/port" ]] || { echo "The fake Google Play did not start." >&2; exit 1; }
RISTA_PLAY_TEST_SERVER="http://127.0.0.1:$(cat "$WORK/port")"
export RISTA_PLAY_TEST_SERVER

# ── Helpers ──────────────────────────────────────────────────────────────────
STORE_PASSWORD=never-print-this
printf 'storeFile=upload.jks\nstorePassword=%s\nkeyAlias=a\nkeyPassword=b\n' "$STORE_PASSWORD" >"$WORK/keys/signing.properties"
write_settings() {
  cat >"$STATE/release.env" <<ENV
ASC_KEY_ID=not-for-android
JAVA_HOME=$WORK/jdk
ANDROID_HOME="$WORK/sdk"
RISTA_ANDROID_SIGNING_PROPERTIES=$WORK/keys/signing.properties
RISTA_ANDROID_UPLOAD_CERT_SHA256=$SIGNER
RISTA_PLAY_SERVICE_ACCOUNT=$WORK/keys/play.json
ENV
  chmod 600 "$STATE/release.env"
}
passed=0
die() { echo "FAILED: $1" >&2; echo "--- output" >&2; cat "$OUT" >&2; exit 1; }
# expect STATUS TEXT NAME COMMAND...
expect() {
  local wanted="$1" text="$2" name="$3" status=0
  shift 3
  "$@" >"$OUT" 2>&1 || status=$?
  cat "$OUT" >>"$WORK/all.log"
  [[ "$status" == "$wanted" ]] || die "$name: exit $status, expected $wanted"
  grep -Fq -- "$text" "$OUT" || die "$name: no '$text' in the output"
  passed=$((passed + 1))
}
holds() { # NAME COMMAND...
  local name="$1"
  shift
  "$@" || die "$name"
  passed=$((passed + 1))
}
release() { "$checkout/scripts/release-android-beta.sh" "$@"; }
publisher() { node "$ROOT/scripts/play-publish.mjs" "$@" --service-account "$WORK/keys/play.json"; }
requests() { if [[ -f "$WORK/play.log" ]]; then wc -l <"$WORK/play.log" | tr -d ' '; else echo 0; fi; }
quiet() { local before; before="$(requests)"; "$@"; [[ "$(requests)" == "$before" ]] || die "Google Play was contacted by: $*"; }
on_play() { # TRACK CODE STATUS, where a dash means absent
  node -e 'const [file, track, code, status] = process.argv.slice(1);
    const found = JSON.parse(fs.readFileSync(file))[track].find((item) => item.versionCodes[0] === code)?.status ?? "-";
    process.exit(found === status ? 0 : 1)' "$WORK/live.json" "$@"
}
fault() { echo "${1:-}" >"$WORK/fault"; }

# ── check and build ──────────────────────────────────────────────────────────
JAVA_HOME="$WORK/jdk" ANDROID_HOME="$WORK/sdk" expect 0 "Checked 1.2.3" "check needs no settings" release check --revision "$MAIN"
expect 1 "release.env must exist" "build needs settings" release build --revision "$MAIN"
write_settings
expect 2 "full 40-character" "a short commit is refused" release build --revision "${MAIN:0:12}"
expect 1 "not on origin/main" "a commit outside main is refused" release build --revision "$ASIDE"
chmod 755 "$STATE"
expect 1 "mode 700" "an open settings folder is refused" release build --revision "$MAIN"
chmod 700 "$STATE"
cp "$WORK/keys/signing.properties" "$checkout/signing.properties"
sed -i.bak "s|^RISTA_ANDROID_SIGNING_PROPERTIES=.*|RISTA_ANDROID_SIGNING_PROPERTIES=$checkout/signing.properties|" "$STATE/release.env"
expect 1 "inside the checkout" "a key file in the checkout is refused" release build --revision "$MAIN"
rm "$STATE/release.env.bak"
write_settings
TEST_CI=skipped expect 1 "CI has not passed" "skipped emulator tests are refused" release build --revision "$MAIN"
TEST_LINT_FAILS=1 expect 1 "" "failing lint stops the build" release build --revision "$MAIN"
for script in release-android-beta.sh play-publish.mjs; do
  echo "# edited" >>"$checkout/scripts/$script"
  expect 1 "$script is not the one in $MAIN" "an edited $script is refused" release build --revision "$MAIN"
  git -C "$checkout" checkout --quiet -- "scripts/$script"
done
holds "no number was taken so far" test ! -e "$STATE/build-number"

: >"$TEST_LOG"
RISTA_ANDROID_SIGNING_PROPERTIES=/stray expect 0 "Build number 100 is still free" "a dry run signs" release build --revision "$MAIN" --dry-run
holds "a dry run takes no number" test ! -e "$STATE/build-number"
holds "a dry run keeps nothing" test ! -e "$STATE/android"
holds "tests run without signing settings" grep -Fxq "gradle testDebugUnitTest testReleaseUnitTest lintRelease, code 100, signing " "$TEST_LOG"
holds "the bundle gets the signing settings" grep -Fxq "gradle bundleRelease, code 100, signing on" "$TEST_LOG"

permission='<uses-permission android:name="android.permission.INTERNET"/>'
TEST_MANIFEST="$permission" expect 1 "permission android.permission.INTERNET" "a permission is refused" release build --revision "$MAIN" --dry-run
TEST_APPLICATION='android:debuggable="true"' expect 1 "debuggable is on" "a debuggable build is refused" release build --revision "$MAIN" --dry-run
TEST_VERSION=1.2.2 expect 1 "versionName is 1.2.2" "a wrong version is refused" release build --revision "$MAIN" --dry-run
TEST_SIGNER="AB:CD" expect 1 "another signer: abcd" "another signer is refused" release build --revision "$MAIN" --dry-run
TEST_JARSIGNER="jar is unsigned." expect 1 "not fully signed" "an unsigned bundle is refused" release build --revision "$MAIN" --dry-run

expect 0 "Nothing was uploaded" "a build is kept" release build --revision "$MAIN"
holds "the first number is 100" test "$(cat "$STATE/build-number")" = 100
bundle="$STATE/android/100/Rista-1.2.3-100.aab"
hash="$(shasum -a 256 "$bundle" | cut -d ' ' -f 1)"
holds "the receipt names the bundle" grep -Fq "\"sha256\": \"$hash\"" "$STATE/android/100/receipt.json"
holds "the receipt names the commit" grep -Fq "\"commit\": \"$MAIN\"" "$STATE/android/100/receipt.json"
echo 99999999 >"$STATE/release.lock"
expect 1 "A stopped release left" "a stale lock is reported" release build --revision "$MAIN"
rm "$STATE/release.lock"

# ── Uploading ────────────────────────────────────────────────────────────────
echo "Try quick capture." >"$WORK/notes.txt"
upload="upload 1.2.3 (100) from ${MAIN:0:12}"
quiet expect 2 "--confirm \"$upload\"" "upload shows the approval text" release upload 100 --notes-file "$WORK/notes.txt"
quiet expect 2 "Nothing was sent" "a wrong approval is refused" release upload 100 --notes-file "$WORK/notes.txt" --confirm "upload"
quiet expect 1 "no receipt" "an unknown build is refused" release upload 101 --notes-file "$WORK/notes.txt" --confirm "$upload"
cp "$bundle" "$WORK/saved.aab"
echo changed >>"$bundle"
quiet expect 1 "not the one that was inspected" "a changed bundle is refused" release upload 100 --notes-file "$WORK/notes.txt" --confirm "$upload"
cp "$WORK/saved.aab" "$bundle"

direct=(--code 100 --sha256 "$hash" --aab "$bundle" --name "1.2.3 (100)" --notes "$WORK/notes.txt")
quiet expect 2 "internal track only" "the production track is refused" publisher upload "${direct[@]}" --track production
quiet expect 2 "internal track only" "the closed track is refused" publisher distribute --code 100 --sha256 "$hash" --track alpha
quiet expect 2 "SHA-256 differs" "the publisher checks the bundle too" publisher upload "${direct[@]}" --sha256 "${hash//[0-9]/0}"
RISTA_PLAY_TEST_SERVER=https://example.com quiet expect 2 "must be http://127.0.0.1" "another server is refused" publisher status
printf 'not json %s' "$STORE_PASSWORD" >"$WORK/keys/broken.json"
quiet expect 2 "is not JSON" "a broken key file is not quoted" \
  node "$ROOT/scripts/play-publish.mjs" status --service-account "$WORK/keys/broken.json"

fault console-change
expect 1 "This Edit has been deleted. Nothing changed" "a dropped edit changes nothing" \
  release upload 100 --notes-file "$WORK/notes.txt" --confirm "$upload"
fault other-track
expect 1 "The production track differs" "a change to another track stops the commit" \
  release upload 100 --notes-file "$WORK/notes.txt" --confirm "$upload"
fault wrong-hash
expect 1 "stored a different bundle" "another stored bundle stops the commit" \
  release upload 100 --notes-file "$WORK/notes.txt" --confirm "$upload"
holds "nothing has been committed" test ! -e "$WORK/live.json"
fault

expect 0 "Every other track is unchanged" "the draft is uploaded" \
  release upload 100 --notes-file "$WORK/notes.txt" --confirm "$upload"
holds "testers have not got it" on_play internal 100 draft
holds "production is as before" on_play production 7 completed
holds "the upload is recorded" grep -Fq '"status": "draft"' "$STATE"/android/100/upload-*.json
expect 1 "already has build 100" "the same build is not sent twice" \
  release upload 100 --notes-file "$WORK/notes.txt" --confirm "$upload"

# ── Distributing and halting ─────────────────────────────────────────────────
quiet expect 2 "distribute 1.2.3 (100) to internal testers" "distribution asks again" release distribute 100 --confirm "$upload"
expect 1 "is not the inspected bundle" "distribution checks the stored bundle" \
  publisher distribute --code 100 --sha256 "${hash//[0-9]/0}"
expect 0 "Every other track is unchanged" "the draft is distributed" \
  release distribute 100 --confirm "distribute 1.2.3 (100) to internal testers"
holds "testers have it" on_play internal 100 completed
expect 1 "pause the track in Play Console" "the only build cannot be halted" release halt 100 --confirm "halt 1.2.3 (100)"
holds "it is still distributed" on_play internal 100 completed

expect 0 "Nothing was uploaded" "a corrective build is kept" release build --revision "$MAIN"
holds "it has the next number" test "$(cat "$STATE/build-number")" = 101
expect 0 "Every other track is unchanged" "it is uploaded" \
  release upload 101 --notes-file "$WORK/notes.txt" --confirm "upload 1.2.3 (101) from ${MAIN:0:12}"
holds "a draft leaves the current build in place" on_play internal 100 completed
fault lost-answer
expect 3 "Check the status first" "a lost answer is not called a failure" \
  release distribute 101 --confirm "distribute 1.2.3 (101) to internal testers"
fault
expect 0 '"status": "completed"' "status shows what happened" release status
holds "it replaced the earlier build" on_play internal 100 -
expect 0 "Every other track is unchanged" "it is halted" release halt 101 --confirm "halt 1.2.3 (101)"
holds "the build is halted" on_play internal 101 halted
holds "the earlier build is served again" on_play internal 100 completed
holds "production is still as before" on_play production 7 completed

# ── Across all runs ──────────────────────────────────────────────────────────
holds "only the internal track was written" test "$(sed -n 's|^PUT .*/||p' "$WORK/play.log" | sort -u)" = internal
if grep -Fq -e "$STORE_PASSWORD" -e secret-access-token -e "PRIVATE KEY" -e "BEGIN" "$WORK/all.log" "$TEST_LOG"; then
  die "a secret was printed"
fi
holds "no lock is left" test ! -e "$STATE/release.lock"
echo "Android release checks passed: $passed"
