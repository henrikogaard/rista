#!/usr/bin/env node
// Changes Rísta's internal testing track through the Google Play Developer API.
// Run scripts/release-android-beta.sh instead: it checks the build and asks for
// the approval text first. This file uses only Node's own modules.
//
//   play-publish.mjs status     --service-account FILE
//   play-publish.mjs upload     --service-account FILE --aab FILE --sha256 HEX
//                               --code N --name TEXT --notes FILE [--language en-US]
//   play-publish.mjs distribute --service-account FILE --code N --sha256 HEX
//   play-publish.mjs halt       --service-account FILE --code N
//
// Exit status: 0 done, 1 nothing changed on Google Play, 2 wrong arguments,
// 3 Google Play may have changed. After 3, run status before anything else.

import { createHash, createSign } from "node:crypto";
import { readFileSync } from "node:fs";
import { parseArgs } from "node:util";

const PACKAGE = "no.ogard.rista";
const TRACK = "internal";
const SCOPE = "https://www.googleapis.com/auth/androidpublisher";

class Usage extends Error {}
class Uncertain extends Error {}

/** Google's addresses, or a test server on this machine. */
function endpoints(env) {
  const test = env.RISTA_PLAY_TEST_SERVER;
  if (!test) {
    const google = "https://androidpublisher.googleapis.com";
    return { token: "https://oauth2.googleapis.com/token", api: google, upload: `${google}/upload` };
  }
  if (!/^http:\/\/127\.0\.0\.1:\d+$/.test(test)) throw new Usage("RISTA_PLAY_TEST_SERVER must be http://127.0.0.1:PORT.");
  return { token: `${test}/token`, api: test, upload: `${test}/upload` };
}

async function request(url, { method = "GET", headers = {}, body, seconds = 60 }) {
  const call = `${method} ${new URL(url).pathname}`;
  let response, text;
  try {
    // A redirect would send the access token somewhere else.
    response = await fetch(url, { method, headers, body, redirect: "error", signal: AbortSignal.timeout(seconds * 1000) });
    text = await response.text();
  } catch (error) {
    throw new Error(`${call} got no answer: ${error.cause?.message ?? error.message}.`);
  }
  let json = {};
  try {
    json = text ? JSON.parse(text) : {};
  } catch {
    // The status below says enough.
  }
  if (!response.ok) {
    const reason = json.error?.message ?? json.error_description ?? "no reason given";
    const error = new Error(`${call} failed (${response.status}): ${reason}`);
    error.status = response.status;
    throw error;
  }
  return json;
}

function serviceAccount(path) {
  let account;
  try {
    account = JSON.parse(readFileSync(path, "utf8"));
  } catch {
    // Node quotes part of the file in a JSON error. Do not repeat it.
    throw new Usage("The service account file is missing or is not JSON.");
  }
  if (!account.client_email || !account.private_key) throw new Usage("The service account file lacks client_email or private_key.");
  return account;
}

async function connect(options) {
  const at = endpoints(process.env);
  const account = serviceAccount(options["service-account"]);
  const now = Math.floor(Date.now() / 1000);
  const encode = (value) => Buffer.from(JSON.stringify(value)).toString("base64url");
  const unsigned = `${encode({ alg: "RS256", typ: "JWT" })}.${encode({
    iss: account.client_email, scope: SCOPE, aud: at.token, iat: now, exp: now + 3600,
  })}`;
  const signature = createSign("RSA-SHA256").update(unsigned).sign(account.private_key).toString("base64url");
  const { access_token: token } = await request(at.token, {
    method: "POST",
    body: new URLSearchParams({ grant_type: "urn:ietf:params:oauth:grant-type:jwt-bearer", assertion: `${unsigned}.${signature}` }),
  });
  if (!token) throw new Error("Google returned no access token.");

  const app = `/androidpublisher/v3/applications/${PACKAGE}/edits`;
  const Authorization = `Bearer ${token}`;
  return {
    call: (method, path, json) => request(`${at.api}${app}${path}`, {
      method,
      headers: { Authorization, ...(json && { "Content-Type": "application/json" }) },
      body: json && JSON.stringify(json),
    }),
    send: (path, body) => request(`${at.upload}${app}${path}`, {
      method: "POST", headers: { Authorization, "Content-Type": "application/octet-stream" }, body, seconds: 600,
    }),
  };
}

/** Release lists by track name, written the same way each time for comparison. */
async function readTracks(play, edit) {
  const { tracks = [] } = await play.call("GET", `/${edit}/tracks`);
  const sorted = (value) => Array.isArray(value) ? value.map(sorted)
    : value && typeof value === "object" ? Object.fromEntries(Object.keys(value).sort().map((key) => [key, sorted(value[key])]))
    : value;
  const order = (a, b) => (JSON.stringify(a) < JSON.stringify(b) ? -1 : 1);
  return Object.fromEntries(tracks.map(({ track, releases = [] }) => [track, releases.map(sorted).sort(order)]));
}

async function withEdit(play, work) {
  const { id } = await play.call("POST", "", {});
  try {
    return await work(id);
  } finally {
    // Fails after a commit or when Google Play already dropped the edit.
    await play.call("DELETE", `/${id}`).catch(() => {});
  }
}

const codes = (release) => (release.versionCodes ?? []).map(Number);
const holds = (code) => (release) => codes(release).length === 1 && codes(release)[0] === code;

function assertOthersUnchanged(before, after) {
  for (const track of new Set([...Object.keys(before), ...Object.keys(after)])) {
    if (track !== TRACK && JSON.stringify(before[track] ?? []) !== JSON.stringify(after[track] ?? []))
      throw new Error(`The ${track} track differs from before this change.`);
  }
}

function assertResult(before, after, code, status, keepOthers) {
  assertOthersUnchanged(before, after);
  const now = after[TRACK] ?? [];
  if (now.find(holds(code))?.status !== status) throw new Error(`Build ${code} is not ${status} on the ${TRACK} track.`);
  const text = now.map((release) => JSON.stringify(release));
  if (keepOthers && !(before[TRACK] ?? []).every((release) => text.includes(JSON.stringify(release))))
    throw new Error(`An earlier release on the ${TRACK} track differs from before this change.`);
}

const actions = {
  upload: {
    status: "draft",
    // A draft must leave the build testers have now in place.
    keepOthers: true,
    prepare(options, code) {
      const bundle = readFileSync(options.aab);
      if (createHash("sha256").update(bundle).digest("hex") !== options.sha256)
        throw new Usage("The bundle is not the one that was inspected: its SHA-256 differs.");
      const notes = readFileSync(options.notes, "utf8").trim();
      if (!notes || [...notes].length > 500) throw new Usage("Release notes need 1 to 500 characters.");
      return { bundle, release: {
        name: options.name, versionCodes: [String(code)], status: "draft",
        releaseNotes: [{ language: options.language, text: notes }],
      } };
    },
    async stage(play, edit, before, code, options, { bundle, release }) {
      const highest = Math.max(0, ...Object.values(before).flat().flatMap(codes));
      if (highest >= code) throw new Error(`Google Play already has build ${highest}. Build again with a higher number.`);
      const draft = (before[TRACK] ?? []).find((item) => item.status === "draft");
      if (draft) throw new Error(`Build ${codes(draft)} is still a draft on the ${TRACK} track. Distribute it, or discard it in Play Console.`);
      const stored = await play.send(`/${edit}/bundles?uploadType=media`, bundle);
      if (stored.versionCode !== code || stored.sha256?.toLowerCase() !== options.sha256)
        throw new Error("Google Play stored a different bundle than the one sent.");
      return release;
    },
  },
  distribute: {
    status: "completed",
    async stage(play, edit, before, code, options) {
      const release = (before[TRACK] ?? []).find(holds(code));
      if (release?.status !== "draft") throw new Error(`Build ${code} is not a draft on the ${TRACK} track (${release?.status ?? "absent"}).`);
      const newer = (before[TRACK] ?? []).flatMap(codes).find((other) => other > code);
      if (newer) throw new Error(`Testers already have build ${newer}, which is newer.`);
      const { bundles = [] } = await play.call("GET", `/${edit}/bundles`);
      if (bundles.find((item) => item.versionCode === code)?.sha256?.toLowerCase() !== options.sha256)
        throw new Error(`Build ${code} on Google Play is not the inspected bundle.`);
      return { ...release, status: "completed" };
    },
  },
  halt: {
    status: "halted",
    async stage(play, edit, before, code) {
      const release = (before[TRACK] ?? []).find(holds(code));
      if (release?.status !== "completed") throw new Error(`Build ${code} is not distributed on the ${TRACK} track (${release?.status ?? "absent"}).`);
      return { ...release, status: "halted" };
    },
  },
};

async function change(action, play, code, options, prepared) {
  const { status, keepOthers = false, stage } = actions[action];
  const before = await withEdit(play, async (edit) => {
    const current = await readTracks(play, edit);
    const release = await stage(play, edit, current, code, options, prepared);
    await play.call("PUT", `/${edit}/tracks/${TRACK}`, { track: TRACK, releases: [release] });
    assertResult(current, await readTracks(play, edit), code, status, keepOthers);
    await play.call("POST", `/${edit}:validate`);
    try {
      // By default a commit cancels a review in progress on any track.
      await play.call("POST", `/${edit}:commit?changesInReviewBehavior=ERROR_IF_IN_REVIEW`);
    } catch (error) {
      // Google Play refused the edit, for example because Console changed the app.
      if (error.status >= 400 && error.status < 500) throw error;
      throw new Uncertain(`No clear answer to the commit: ${error.message}`);
    }
    return current;
  });
  try {
    const after = await withEdit(play, (edit) => readTracks(play, edit));
    assertResult(before, after, code, status, keepOthers);
    return { action, package: PACKAGE, track: TRACK, versionCode: code, status, at: new Date().toISOString(), before, after };
  } catch (error) {
    throw new Uncertain(`The change was committed, but the check afterwards failed: ${error.message}`);
  }
}

async function main() {
  let action, options;
  try {
    const text = { type: "string" };
    const parsed = parseArgs({ allowPositionals: true, options: {
      "service-account": text, aab: text, sha256: text, code: text, name: text, notes: text,
      language: { ...text, default: "en-US" }, track: { ...text, default: TRACK },
    } });
    [action, options] = [parsed.positionals.join(" "), parsed.values];
  } catch (error) {
    throw new Usage(error.message);
  }
  const needed = {
    status: [], halt: ["code"], distribute: ["code", "sha256"], upload: ["code", "sha256", "aab", "name", "notes"],
  }[action];
  if (!needed) throw new Usage("Choose status, upload, distribute or halt.");
  if (options.track !== TRACK) throw new Usage(`This tool changes the ${TRACK} track only.`);
  for (const name of ["service-account", ...needed]) if (!options[name]) throw new Usage(`--${name} is required.`);
  const code = Number(options.code);
  if (options.code && !/^[1-9]\d{0,9}$/.test(options.code)) throw new Usage("--code must be a whole number.");
  if (options.sha256 && !/^[0-9a-f]{64}$/.test(options.sha256)) throw new Usage("--sha256 must be 64 lowercase hex characters.");

  // Everything local is checked before the first request.
  const prepared = actions[action]?.prepare?.(options, code);
  const play = await connect(options);
  if (action !== "status") return change(action, play, code, options, prepared);
  return { package: PACKAGE, at: new Date().toISOString(), tracks: await withEdit(play, (edit) => readTracks(play, edit)) };
}

try {
  console.log(JSON.stringify(await main(), null, 2));
} catch (error) {
  const [code, advice] = error instanceof Usage ? [2, ""]
    : error instanceof Uncertain ? [3, " Google Play may have changed. Do not run this again. Check the status first."]
    : [1, " Nothing changed on Google Play."];
  console.error(`play-publish: ${error.message}${advice}`);
  process.exitCode = code;
}
