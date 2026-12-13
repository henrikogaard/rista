# Desktop Capture on macOS

Use **Rísta → Desktop Capture…** in the packaged app. A small window opens
with an empty draft. The editor can stay in the background, show another
vault or quit. The helper never starts at login.

## Choose how to open it

- **Off** is the default. Saving or cancelling closes the helper.
- **Menu bar only** keeps the pencil icon available until you quit the
  helper. Choose **Desktop Capture…** there to start another draft.
- For a system-wide shortcut, choose **⌃⌥⌘I**, **⌃⌥⌘N** or **⌃⌥⌘C**.
  If macOS refuses a shortcut, your previous choice stays active. Choose
  another key or use the menu bar. These are physical keys on a US keyboard.
  No Accessibility or Input Monitoring permission is required.
- **Quit Desktop Capture** in the menu bar releases the shortcut. Open the
  helper and choose a shortcut again for the next session.
- In an app with the macOS Share menu, select one item and choose
  **Share → Rísta → Continue in Rísta…**. If Rísta is missing, check which
  sharing extensions are enabled in System Settings. Apps vary in the types
  of selections they offer. You can always paste explicitly or use **Attach…**.

Opening the helper never reads the clipboard. The Share extension uses a
separate, single-use named pasteboard for the selected item. Only a random
identifier travels in the handoff URL. Links are text, and Rísta does not
fetch them. Capture works offline.

## Check the destination, then save

The window shows the full destination path. It starts with the last vault in
Rísta and remembers your choice while the helper runs. Use **Vault…** to
choose a folder. macOS may ask for permission to access that folder or an
attachment. Each new draft defaults to a new Markdown note in that vault’s
`Inbox/`. **Note…** appends a paragraph to an existing Markdown file in the
selected vault. **Inbox** switches back to a new note.

Type or edit the text and optionally attach one PNG, JPEG, GIF or PDF up to
2 MiB. The file is copied into the configured attachments folder on save.
Images use relative Markdown embeds and PDFs use relative links. The resulting
note must fit within 2 MiB. The combined transfer, including JSON and the
base64-encoded file, must fit within 4 MiB.

Press **⌘ Return** to save or **Escape** to cancel and return to the source
app. Return alone starts a new line. Empty drafts cannot be saved. If a
folder is unavailable or the chosen note has unsaved edits or a conflict,
the draft stays in the window. Choose another destination or resolve the
problem and try again. If the editor cannot confirm a write, check the
destination before retrying. Drafts live in memory until saved or cancelled.

The in-app **Quick capture** command (⌘⇧I by default) and
[`rista inbox`](cli.md) also work without the helper. Bare Rust builds,
Linux and Windows do not include the macOS helper or Share extension.
