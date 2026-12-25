# Should Rísta offer encrypted sync?

**Recommendation · Defer a managed service.** Keep local folders as the default
and prioritise [recovery in externally synced folders](https://github.com/henrikogaard/rista/issues/407).
A service could give writers one place to see which edits reached each device
and recover conflicting versions across providers. We have yet to show that
this benefit warrants operating a service or asking writers to manage another
recovery key.

This is a design review for [#409](https://github.com/henrikogaard/rista/issues/409).
Rísta currently opens ordinary folders. It does not operate a sync service.
In every option, a local vault must open, edit and save offline without a Rísta
account, subscription or network check.

## What a writer can do today

Use a fully downloaded folder and keep a separate backup. For example, Finder
shows [iCloud Drive download status](https://support.apple.com/en-gb/guide/mac-help/mchlc994344b/mac)
and offers **Keep Downloaded**. Check attachments as well as notes before
going offline. A provider may copy hidden files too, including older versions in
[`.rista/history` and trash](ARCHITECTURE.md#persistence-boundaries).

The desktop [save guard](ARCHITECTURE.md#save-and-conflict-behavior) compares
the file with the last bytes Rísta saw. It can stop a save after an external
edit or deletion. A provider can still replace the file after that check, or
discard a remote version before Rísta sees it. When in doubt, save the draft
under a fresh name and preserve the other copy before comparing them.
First saves of untitled notes require hard links. Check the destination
supports them or save locally first.

## Three ways to connect a second device

| Choice | Joining and recovery | What the storage operator can learn |
| --- | --- | --- |
| Ordinary folder managed by the writer | Connect the provider on the second device, download the folder and open it. Recovery follows the provider’s account and backup rules. | Assume readable names and contents unless the provider documents stronger protection. For example, [iCloud Drive](https://support.apple.com/en-us/102651) uses provider-held keys by default. Advanced Data Protection adds end-to-end encryption, with some metadata still recoverable by Apple. |
| Client-side encryption on storage the writer chooses | Install a compatible client, connect storage and unlock the encrypted folder locally. Rísta needs access to the decrypted view. Keep independent recovery material or a readable backup. | A client that encrypts names and contents can still expose counts, sizes and timing. [Cryptomator documents these limits](https://docs.cryptomator.org/security/security-target/). This is an example, with compatibility unverified. |
| Optional Rísta service, proposed | Opt in per vault. An existing trusted device approves the new device, or the writer provides a recovery key. A service login alone must never unlock notes. | Require encrypted contents, paths, link targets and revisions. Budget for visible account and device associations, network addresses, transfer times, object sizes, usage and any billing records. |

All three leave readable data on an unlocked editing device. Disconnecting a
lost device cannot recall downloaded notes. Revoke its access, protect the
remaining copies and, if keys were exposed, replace them for future writes.
A shared password alone cannot revoke one client. With no trusted device,
recovery material or readable backup, encrypted data may be permanently lost.

## Walkthrough with one vault

Start with `Trip.md` linking to `Photos/Ålesund.jpg`. Two devices edit the
note offline. One renames the image and updates its link. Reconnect in either
order and interrupt the attachment transfer. This walkthrough reviews the
desktop design at `ae8c778`. Since then a shared folder has been tried with
[Syncthing between two Macs](external-file-recovery.md#syncthing). Other live
provider and device checks remain open.

| Event | Ordinary folder | Client-side encryption | Proposed service |
| --- | --- | --- | --- |
| Both edits arrive | Keep both local versions where available. Look for a provider conflict copy or earlier revision if one edit vanished. | Unlock both versions through the client. An encrypted conflict copy may be unusable without matching directory metadata. | Retain both revisions and their common starting point. Show the difference and let the writer keep both or choose a result. Replaying a delivery must not create extra copies. |
| The photo is missing | Check download and rename status before repairing the link. A placeholder is insufficient evidence of deletion. | Restore the complete encrypted directory before resolving names in the unlocked view. | Keep the previous photo available while the renamed file is pending. Confirm the replacement bytes and link before retiring the old revision. |
| A device is lost before reconnecting | Recover the last delivered version from another device or backup. | Recover the encrypted folder and unlock it independently of the lost device. | Revoke the device and enrol a replacement. Report the last confirmed revision. No option can retrieve an edit that existed only on the lost device. |
| The writer leaves | Copy the downloaded tree outside the provider folder. | Copy the unlocked tree while the client and keys remain available. | Offer a complete local copy before cancellation, with a list of pending or missing files. Keep existing local files readable after cancellation or outage. |

For every exit, open the copy offline in another editor. Compare relative paths,
Markdown bytes including frontmatter, attachment bytes and link destinations.
Preserve other vault files such as Canvas and Bases. Account for history and
trash separately so private revisions are never silently included in a shared
export. Resolve missing items before disconnecting the last complete copy.

## What would change the recommendation?

- **Device coverage.** Qualify access, offline availability, rename and restore
  on each provider and OS pair. On Android, [folder grants and available operations](https://developer.android.com/training/data-storage/shared/documents-files)
  depend on the provider and access can lapse after a move. An encrypted client
  adds another compatibility requirement. A managed service would need maintained
  clients for macOS, iPhone, iPad, Android and any supported desktop ports.
- **Accessibility.** Test the provider’s picker and recovery flow, plus any
  unlock step. For a service, prove that pairing, recovery and conflict review
  work with a keyboard and screen reader, large text, explicit status labels
  and an alternative to scanning a QR code.
- **Operating cost.** External storage leaves fees and quota management with the
  writer. Encryption adds client maintenance and recovery support. Before
  proposing a service, estimate attachment storage, retained revisions,
  transfers, backups, support and incident response per active vault.
  Decide who funds ongoing operation and an orderly shutdown.
- **Privacy and recovery.** Resolve who holds keys, how revocation and rotation
  work, where data resides, what metadata is retained, how deletion reaches
  backups and what an independent review would cover.

Revisit only if the same walkthrough repeatedly loses recoverable work or
excludes users across otherwise qualified providers, and a service would
address the observed cause. Any prototype needs a separate decision.
