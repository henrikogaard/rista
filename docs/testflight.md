# iPhone and iPad beta through TestFlight

This is the procedure for an internal beta of the [iPhone](iphone.md) and
[iPad](ipad.md) app. It does not record that a build has shipped. Keep the
results for each build in [#478](https://github.com/henrikogaard/rista/issues/478).

## What the beta covers

The beta is local only. Each device keeps its own vault. Rísta makes no promise
that two devices can share one, and there is no Rísta account or sync. The
[Android test](play-testing.md) has the same scope.

| Subject | In this beta |
| --- | --- |
| Folders | A local vault under On My iPhone or On My iPad, or a folder chosen in Files |
| Files providers | A provider folder can be opened. No provider has been confirmed on physical devices yet. |
| Offline | The app has no network code. Files from a provider must already be on the device. |
| Stays on the device | Drafts, pending captures, open tabs, review status and reading preferences |
| Edited in two places | The draft is kept. **Compare**, **Save a copy** and **Discard draft and reload file** are described under [Recover an edit](iphone.md#recover-an-edit). |
| Removing the app | Can remove drafts, pending captures and local vaults |

## Set up once

Only the account owner can do or approve these steps.

1. In App Store Connect, accept pending agreements and create the app record
   for `no.ogard.rista.mobile`. Confirm the name, language and SKU. Check that no
   build with a higher number already exists there.
2. Approve three App IDs and one App Group.

   | Target | App ID | App Group `group.no.ogard.rista.mobile` |
   | --- | --- | --- |
   | App | `no.ogard.rista.mobile` | Yes |
   | Share extension | `no.ogard.rista.mobile.share` | Yes |
   | Widget | `no.ogard.rista.mobile.widget` | No |

   Issue #478 asks for a shared App Group for the app, the Share extension and
   the widget. The widget only opens the app through `rista-mobile://capture` and
   reads no shared data, so it has no App Group. Don't add an unused one.
3. Create an internal group under **TestFlight → Internal Testing** and leave
   **Enable automatic distribution** off. Internal testers are App Store Connect
   users with access to the app, up to 100.
4. Choose the App Store Connect API key. The script uses it to sign and to
   upload. Automatic distribution signing may need a key with the Admin role.
   Such a key can reach more than this app.
5. On the release Mac, make a separate clone for releases and the settings
   folder below.

```sh
mkdir -p -m 700 ~/.rista-release
(umask 077; touch ~/.rista-release/release.env)
```

`release.env` holds plain `NAME=value` lines and can also hold the
[Android settings](play-testing.md#the-release-mac). Point to the existing key and
keychain with full paths. Don't copy either into the folder, and don't put a
password in the file.

| Name | Value |
| --- | --- |
| `ASC_KEY_ID` | The key ID in App Store Connect |
| `ASC_ISSUER_ID` | The issuer ID in App Store Connect |
| `ASC_KEY_PATH` | The existing `.p8` file |
| `APPLE_TEAM_ID` | The team that owns the App IDs |
| `SIGNING_KEYCHAIN` | Optional. The keychain with the signing identity, when the login keychain is locked |
| `SIGNING_KEYCHAIN_PASSWORD_FILE` | Needed with `SIGNING_KEYCHAIN`. A file with only the password, readable by you alone |

The scripts add these files to `~/.rista-release`. The first two are shared with
Android releases.

| File | Holds |
| --- | --- |
| `build-number` | The last number taken. The first is 100. |
| `release.lock` | The process ID of a running release |
| `ios/checked-SHA` | When `check` passed for that commit |
| `ios/NUMBER/` | The IPA, the archive with symbols, and `manifest.json` |

There is no GitHub job for signing. The keys stay on one Mac, away from pull
requests and Actions logs.

## Deliver a build

Run [the release script](../scripts/release-ios-beta.sh) on the release Mac, from the
release clone. Use the full SHA of a commit on `origin/main`. Check out that commit
in the clone first: the script stops if it is not the one in the commit. It builds
a clean export, so local changes never reach a build. Each approval covers one step
for one build.

| Step | Command | Approval |
| --- | --- | --- |
| 1. Check | `scripts/release-ios-beta.sh check --revision SHA` | None. Apple is not contacted. |
| 2. Rehearse | `scripts/release-ios-beta.sh build --revision SHA --dry-run` | Before the first signed run |
| 3. Sign | `scripts/release-ios-beta.sh build --revision SHA` | Yes |
| 4. Upload | `scripts/release-ios-beta.sh upload --build NUMBER --confirm "VERSION (NUMBER) SHA"` | Yes |
| 5. Distribute | In App Store Connect, by the account owner | Yes |

1. **Check** runs [the static checks](../scripts/test-ios-release.sh), the XCTest
   suite on an iPhone and an iPad simulator, and an unsigned Release archive.
2. **Rehearse** signs and inspects an IPA, then deletes it and takes no build
   number. It uploads nothing, but signing can still register App IDs, profiles
   and certificates with Apple.
3. **Sign** needs a passed check of the same commit. It takes the next number,
   which is never reused, also when the build fails. The version comes from
   `Cargo.toml`. The IPA is kept only if the app, Share extension and widget have the
   expected IDs, version, build, team and App Group, and none is signed for
   development. The manifest records the commit and the SHA-256 of the IPA.
4. **Upload** compares the IPA with that SHA-256, inspects it again, asks Apple to
   validate it and uploads it. Type the confirmation from the manifest after
   approval. It is refused for any other version, number or commit.
5. **Distribute** after Apple has processed the build. Open the internal group,
   choose **Add Builds**, enter the tester notes and choose **Add**. The
   script has no command for this.

A processed build is available to testers for 90 days. Upload a newer one in
time, so that nobody is locked out with an unsaved draft.

## Tester notes

> Use a copy of a vault, not your only one. Rísta edits Markdown in a folder on
> your device or one you choose in Files. Each device has its own vault. There is
> no Rísta account or sync. Drafts, pending captures and reading settings stay on
> the device.
>
> Please try editing in airplane mode, sharing a link from Safari, the widget,
> Shortcuts and reopening after a restart. On iPad, also try split view and two
> windows.
>
> Save your drafts before a build expires. Don't delete the app to fix a problem.
> That can remove drafts and local vaults. Report your device, iOS version, build
> number and where the folder is stored. Don't send private notes. TestFlight
> shares your feedback and crash reports with the developer.

> Bruk en kopi av et hvelv, ikke det eneste du har. Rísta redigerer Markdown i en
> mappe på enheten eller en du velger i Filer. Hver enhet har sitt eget hvelv.
> Det finnes ingen Rísta-konto eller synkronisering. Utkast, hurtignotater som
> venter og leseinnstillinger blir på enheten.
>
> Prøv å redigere i flymodus, dele en lenke fra Safari, bruke widgeten og
> snarveiene og åpne appen etter en omstart. På iPad kan du også prøve delt
> visning og to vinduer.
>
> Lagre utkastene før en versjon utløper. Ikke slett appen for å løse et problem.
> Da kan utkast og lokale hvelv forsvinne. Oppgi enhet, iOS-versjon, byggnummer
> og hvor mappen ligger. Ikke send private notater. TestFlight deler
> tilbakemeldinger og krasjrapporter med utvikleren.

Known limits: notes up to 2 MiB, attachments up to 32 MiB, and no desktop
templates or daily folder rules. Share accepts one link or one text selection.

## Privacy and compliance answers

The account owner makes the declarations. These answers come from the source at
version 0.8.0. The static checks look for the listed APIs by name and fail when
one appears. They don't replace reading the code before a release.

| Question | Answer |
| --- | --- |
| Data collected by the app | None. There is no networking code, analytics or third-party SDK. |
| Tracking | No |
| APIs that need a stated reason | None used. See [the privacy manifest](../ios/App/PrivacyInfo.xcprivacy). |
| Encryption | None in app code. `ITSAppUsesNonExemptEncryption` is false. |
| Photos | Rísta never reads the library. It can add an image when a tester saves one from a preview. |
| Sign-in for review | Not needed |
| Data leaving the app | Only when the user shares, exports or saves to a provider folder |
| Device backup | Nothing is excluded, so drafts and local vaults can be part of the user's own backup |

## Evidence to record

For every build, add to #478:

- the manifest, who approved the upload and the distribution, and when
- Apple's processing result with any warning, and the compliance state
- the group and the tester notes

For every device test, add the device, OS build, TestFlight build, Files provider
and result to [#404](https://github.com/henrikogaard/rista/issues/404) for iPhone and
[#405](https://github.com/henrikogaard/rista/issues/405) for iPad. Follow the walkthroughs
in [iphone.md](iphone.md#build-and-verify) and
[ipad.md](ipad.md#repeatable-research-session). The update test needs two builds and
so two uploads, each with its own approval.

## Keep saved state readable

An update must open the drafts, captures and open notes of the previous build.
`ios/Tests/Fixtures/0.7.0` holds that state as version 0.7.0 writes it. The
[saved-state tests](../ios/Tests/SavedStateTests.swift) open every folder there and
fail when a saved type changes. Make new fields optional or give them a decoder
that accepts their absence. Then write a folder for the new version with the
destination and derived data from the
[test command](iphone.md#build-and-verify). Never change an older folder.

```sh
TEST_RUNNER_RISTA_FIXTURES="$PWD/ios/Tests/Fixtures/X.Y.Z" \
  xcodebuild -project ios/Rista.xcodeproj -scheme Rista \
  -destination "platform=iOS Simulator,id=$UDID" -derivedDataPath "$run/DerivedData" \
  -only-testing:RistaTests/SavedStateTests/testSavedTypesMatchTheNewestFixtures test
```

That run writes the files and still fails, because it compares them with the
newest folder it was built with. Run the tests again to include the new folder.

If a workspace still can't be read, the app keeps the old file beside the new one
and says so. Drafts stay under **Recover drafts**.

## When something fails

| Problem | What to do |
| --- | --- |
| `check` or signing fails | Fix it on `main` and start again with the new SHA. A number already taken stays unused. |
| Apple's validation refuses the IPA | Nothing was uploaded. Keep the folder and the message, fix it and build a new number. |
| The upload stopped or its result is unclear | Look in App Store Connect first. If the build is there, rename `upload-started` in its folder to `uploaded`. If it is still missing after a few hours, delete `upload-started` and ask for a new approval. |
| Processing fails | Save Apple's message in #478, fix it and build a new number. |
| `release.lock` is left behind | Confirm that no release is running, then delete the file. |
| Testers can't open a vault after an update | Ask them to choose the folder again and to leave the app installed. Drafts are under **Recover drafts**. |

## Withdraw a build

Withdrawing needs its own approval.

1. Remove the build from the internal group.
2. To stop all new installs, choose **TestFlight → iOS → the build → Expire Build**
   in App Store Connect. This needs the Account Holder, Admin or App Manager role.
   Apple doesn't say what happens to installed copies or whether it can be undone.
   Treat it as permanent.
3. If drafts may be at risk, send a corrected build with a higher number first and
   ask testers to save or copy their drafts. Never advise them to remove the app.

Don't send testers back to an older build. It may not read what a newer one has
saved. Correct the problem on `main` and send a new number.

## Public release

App Store submission and external testing are separate decisions. They need new
approvals, Apple's review and their own store material. The script signs for
internal testing only, so a beta build can't be promoted. A public release starts
with a new build.
