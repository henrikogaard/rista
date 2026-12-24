# Android betas on Google Play

How to deliver Rísta to internal testers through Google Play. Delivery and
upgrade results go on [#479](https://github.com/henrikogaard/rista/issues/479),
device and provider results on [#406](https://github.com/henrikogaard/rista/issues/406).
This is a procedure. No build has been sent to Google Play yet.

- [What the beta covers](#what-the-beta-covers)
- [Set up once](#set-up-once), then the [first upload](#first-upload-in-play-console)
- [Send a build](#send-a-build) and [who approves what](#approvals)
- [Data safety and privacy](#data-safety-and-privacy) and [store assets](#store-assets)
- [Tester notes](#tester-notes) and [what to record](#what-to-record)
- [When something goes wrong](#when-something-goes-wrong)
- [Public rollout](#public-rollout)

## What the beta covers

The agreed scope for Android, iPhone and iPad is **local only**. Each device
keeps its own vault. Rísta has no account and no sync, and the beta makes no
promise about opening the same vault on two devices.

| Question | Answer for testers |
| --- | --- |
| Where to keep the vault | In a folder on the device, chosen with Android's own picker. |
| Cloud folders | A provider can appear in the picker. None has been checked on a physical device, and none is confirmed to work with the desktop or iOS apps. |
| Offline | Editing, capture and drafts need no network when the folder is on the device. |
| What stays on the device | Drafts, history, staged attachments, settings and copies of notes you opened. Android backup and moving to a new phone don't include them. |
| Lost folder access | Drafts stay. Choose the same folder again under **Open → Choose vault**. |
| The file changed elsewhere | Save refuses to replace it. Save a copy, or reload and use **History**. |

Two apps that write to one note at the same moment can still collide. See
[drafts and recovery](../android/README.md#drafts-and-recovery).

## Set up once

The account owner does these steps. The application ID can't be changed after
the first upload.

1. In Play Console create the app **Rísta** with the application ID
   `no.ogard.rista`. Accept the declarations and Play App Signing, and let
   Google create the app signing key.
2. Check that the [package name is registered](https://support.google.com/googleplay/android-developer/answer/16984799).
   Google tries to do it automatically. It has been required since 30 September 2026.
3. Choose the upload key before the first upload. A key used only for Rísta
   limits what a leak can reach. This asks for the password and prints the
   fingerprint afterwards:

   ```sh
   keytool -genkeypair -keystore ~/.rista-release/android-upload.jks \
     -alias rista-upload -keyalg RSA -keysize 4096 -validity 10000
   keytool -list -v -keystore ~/.rista-release/android-upload.jks
   ```

   Keep a copy of the key and its password outside the release Mac.
4. In Google Cloud create a service account and turn on the Google Play
   Android Developer API. In Play Console invite the account for Rísta only,
   with the right to view the app and release to testing tracks. Leave out
   production.
5. Under **Test and release → Testing → Internal testing** make an email list
   of testers. The limit is 100.

### The release Mac

Settings live in `~/.rista-release` with mode 700, never in the repository.
The iPhone and iPad release uses the same folder. `release.env` has mode 600
and holds plain lines with full paths:

```sh
RISTA_ANDROID_SIGNING_PROPERTIES=/Users/me/.rista-release/android-signing.properties
RISTA_ANDROID_UPLOAD_CERT_SHA256=the SHA-256 fingerprint of the upload key
RISTA_PLAY_SERVICE_ACCOUNT=/Users/me/.rista-release/play-service-account.json
JAVA_HOME=/path/to/a/jdk
ANDROID_HOME=/path/to/the/android/sdk
```

The signing file has `storeFile`, `storePassword`, `keyAlias` and
`keyPassword`. Gradle gets it only while the bundle is signed. Tests and lint
run without it, and no pull request job has any of these files.

The Mac also needs JDK 17 or later, SDK 36, Git, Python 3 and Node 22 or
later.

| In `~/.rista-release` | Purpose |
| --- | --- |
| `build-number` | The last number taken. Android and iOS share it, so numbers rise with gaps. The first is 100. |
| `android/NUMBER/` | The bundle, its receipt and a record of each change on Google Play. |
| `release.lock` | Stops two releases from running at once. |

The version name comes from `Cargo.toml`. A build number is used once, also
when a later step fails.

## Send a build

Start from a full commit SHA on `main`. The **Android build** and **Android
emulator** jobs in CI must have passed on that commit. A skipped job doesn't
count. A later push to `main` cancels a run that is still going, so run it again
on the commit you want to release. Check out that commit in the release clone
first: the script stops if it is not the one in the commit.

```sh
scripts/release-android-beta.sh check --revision SHA
scripts/release-android-beta.sh build --revision SHA --dry-run
scripts/release-android-beta.sh build --revision SHA
```

`check` needs no keys. It exports the commit to an empty folder, runs the JVM
tests and lint, and builds an unsigned bundle. `build` does the same, signs
the bundle and keeps it. Neither contacts Google Play. A dry run signs too,
but doesn't look at CI, takes no number and deletes the bundle.

Both read the finished bundle and stop unless it has:

- application ID `no.ogard.rista`, the version from `Cargo.toml` and the
  build number
- target SDK 36
- no debug or test-only flag
- no permissions at all
- for `build`, the expected upload key and no unsigned entries

The receipt holds the commit, version, build number, signer and SHA-256.

Write what testers should try in a text file of at most 500 characters. Then,
with approval for each step:

```sh
scripts/release-android-beta.sh upload 101 --notes-file notes.txt
scripts/release-android-beta.sh distribute 101
```

Without `--confirm` each command shows the build and the exact text to add,
and sends nothing. `upload` leaves a draft on the internal track and testers
get nothing. `distribute` gives them that draft.

Every change on Google Play is checked four ways:

1. The bundle must have the SHA-256 in the receipt, before it is sent and as
   Google Play reports it afterwards.
2. All other tracks must be the same in the edit as before it. An upload must
   also leave the build testers have now in place.
3. If Google is reviewing another change, the command stops instead of
   cancelling that review.
4. After the commit all tracks are read again and compared.

`scripts/release-android-beta.sh status` lists every track and changes nothing.

### First upload in Play Console

The API works only after [one bundle has been uploaded in Play Console](https://developers.google.com/android-publisher/edits).

1. Run `build` and open `~/.rista-release/android/NUMBER/`.
2. Compare the file with the receipt using `shasum -a 256`.
3. In **Internal testing** create a release, upload the bundle and add the
   notes. Check the version, build number and target SDK that Console shows.
4. Under **App integrity** compare the upload certificate with the
   fingerprint in `release.env`.
5. After a separate approval, start the rollout to internal testers.
6. Copy the opt-in link when Console shows it. Before Google has reviewed the
   app, testers see a temporary name.

Use the commands for later builds. If Google Play refuses `distribute`
because the app is still a draft, start the rollout in Console.

## Approvals

Each row needs its own yes from the owner. Approval for one build or step
doesn't cover the next.

| Step | Effect | Ask with |
| --- | --- | --- |
| `build` | Uses the upload key. Nothing leaves the Mac. | Commit, version |
| `upload` | Google receives the bundle. Testers get nothing. | Build number, SHA-256, notes |
| `distribute` | Internal testers can install and update. | Build number, `status` |
| `halt` | New installs stop. | Build number, reason |
| Adding testers | They can install the current build. | Names |
| Closed, open or production track | Outside this guide. | A new decision |

## Data safety and privacy

Apps that are only on the internal track [don't need the Data safety form](https://support.google.com/googleplay/android-developer/answer/10787469).
Every other track needs it, and a privacy policy. The answers below follow
from the code at version 0.8.0. The owner submits them.

| Question | Answer | Basis |
| --- | --- | --- |
| Data collected | None | The app has no network permission, network code or SDK. |
| Data shared | None | Text and files leave only when the user saves to a provider, shares or opens an attachment in another app. Google doesn't count transfers the user starts and expects. |
| Encryption in transit, deletion requests | Not applicable | Nothing is collected. |
| Account or sign-in | None | |
| Ads, advertising ID, analytics | None | |
| Permissions, foreground services | None | The release script refuses a bundle with any permission. |
| Target audience, content rating | Owner answers | Notes are written by the user and not published by the app. |

A policy for the app doesn't exist yet. It should say that:

- drafts, history, settings, staged attachments and copies of opened notes
  stay in the app's own storage until the user clears app data or uninstalls
- these are left out of Android backup and transfer to a new phone
- a folder from another provider follows that provider's terms
- Google Play gives the developer install counts and crash reports under
  Google's own terms

## Store assets

Internal testing can start without a finished listing. A listing needs
[these files](https://support.google.com/googleplay/android-developer/answer/9866151):

| Asset | Requirement | Status |
| --- | --- | --- |
| Icon | PNG, 512 × 512, at most 1 MB | Export from `assets/icon.png`. The launcher icon uses the same R. |
| Feature graphic | PNG or JPEG without alpha, 1024 × 500 | Missing |
| Phone screenshots | 2 to 8, PNG or JPEG without alpha, 1080 × 1920 recommended | Recapture. The WebP files in `public/` are 900 × 1800. |
| Tablet screenshots | 4 or more recommended | Missing |
| Name | 30 characters | Rísta |
| Short and full description | 80 and 4,000 characters | Missing |
| Contact email and policy address | | Missing |

Take screenshots from Coast Journal, not from a private vault.

## Tester notes

Send this with the opt-in link, and adjust it to the build:

> Rísta edits Markdown files in a folder on your phone or tablet. There is no
> account and no sync. Each device keeps its own vault.
>
> Use a copy of your notes, not the only one. You need Android 8.0 or later.
> If you have a test copy that didn't come from Google Play, save your drafts
> and uninstall it first. Uninstalling deletes drafts and history.
>
> Please try writing in airplane mode, sharing a link or picture to Rísta, the
> Quick capture widget, the shortcuts on the icon, and reopening after a
> restart. Try large text and TalkBack if you use them.
>
> Wait for "Draft on device" before you close the app. Press Save to write to
> the folder. Drafts don't move with you to a new phone.
>
> Tell us the device, Android version, build number and where the folder is.
> Don't send private notes.

Known limits to include: notes up to 2 MiB, attachments up to 8 MiB, and
cloud folders not checked.

## What to record

Physical phone and tablet checks wait for a build from Google Play. Use a
disposable copy of Coast Journal and the
[Android walkthrough](../android/README.md#build-and-verify).

For each device note the model, Android version, build number, commit, folder
location, date and result. Then:

- [ ] Install from the opt-in link. Compare the version and build number with
  the receipt.
- [ ] Leave an unsaved draft, a saved note, a chosen folder and the widget in
  place. Update to the next build without uninstalling. Check that all four
  are still there and that the draft can be saved.
- [ ] Repeat the capture, sharing, TalkBack and interrupted save checks from
  the walkthrough.
- [ ] Copy the vault back to a desktop and compare it with the original using
  `git diff --no-index`.

The update check needs two builds, so two uploads and two distributions.
Never run the connected tests on a tester's device. They create drafts, and a
debug build can't replace one from Google Play.

## When something goes wrong

Exit status 1 from `upload`, `distribute` or `halt` means nothing changed on
Google Play. Status 2 means the command was wrong or not confirmed. Status 3
means the answer was lost or the check afterwards failed: run `status` and
read the internal track before anything else.

| Problem | What to do |
| --- | --- |
| "This Edit has been deleted", or the edit expired | Someone changed the app in Console meanwhile, or another edit was opened. Run the same command again with the same bundle. |
| Changes are in review | Wait for the review, then run the command again. |
| The build number is used | Put a higher number in `build-number` and build again. A failed upload can use up a number. |
| A draft is already on the track | Distribute it, or discard it in Console. |
| Wrong upload key | Compare the fingerprint in the receipt with **App integrity**. Fix the setting, or ask Google for an upload key reset. |
| 401 or 403 | Check the service account's rights for Rísta in Console. |
| 404 | The app or its first bundle is missing. Follow the first upload steps. |
| Another track differs | Nothing is committed. Look in Console for what else changed. |

### Stop a bad build

```sh
scripts/release-android-beta.sh halt 101
```

New installs and updates to that build stop, and Google Play serves the
earlier build again. Installed copies stay on the devices. Google Play
[can't halt the only build a track has had](https://developers.google.com/android-publisher/tracks).
In that case choose **Pause track** on the internal testing page in Console.

Ask testers to save their drafts. Don't tell them to uninstall, because that
deletes drafts and history.

### Ship a corrected build

Fix or revert on `main` and send a new build with the next number. Android
doesn't install a lower number over a higher one. Keep the drafts database at
schema version 1: the app can't open one with another version. When the build
is distributed, check the update on your own device first.

## Public rollout

Nothing here publishes Rísta to everyone. The commands refuse any track
except internal testing. Closed testing, open testing and production need the
Data safety form, a privacy policy, a finished listing and a separate decision
by the owner. A personal developer account made after 13 November 2023 also
has to [run a closed test first](https://support.google.com/googleplay/android-developer/answer/14151465).
