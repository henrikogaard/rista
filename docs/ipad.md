# Rísta on iPad · Rísta på iPad

The [iOS app](iphone.md) uses the same folders, Markdown, draft storage,
search, tasks, Inbox, attachments, Share extension, widget and Shortcuts on
iPadOS 17 or later. Keep a local copy available for offline work. The app
requires no account. A Files provider may have its own requirements.

## Write beside a source

Open two notes in the sidebar and choose **Split editor**. You can also
touch and hold a note or a tab and choose **Open beside**. Select a tab
or tap inside a pane to make it active. A subtle fill and medium-weight title
mark the selected tab. A dot indicates a local draft. The **Workspace** menu
includes **Show notes** and **Close tab**. Closing a tab keeps its draft in
**Recover drafts**.

Reopening a split hides the sidebar to make room for both notes. When
space is tight, only the selected pane is visible. Use the tabs to
switch. Widen the window to return to both panes. Larger Dynamic Type
sizes need more room. Use **Note tools** for Write, Tasks, Links and Attach
file. **Inspector** shows the current draft’s outline, tasks and links.
Choose a heading or task to jump to its position in the Markdown.

Drag one note, tab or saved outline heading to the destination pane’s header.
**Insert link** also lists vault files and accepts an optional exact heading.
Both methods insert after the selection or at the cursor. Duplicate names
use a path. Heading links require a unique saved heading beginning with
one to six `#` characters. Existing files stay in place.

Drop a file from Files or pick **Insert link → Choose file in Files…**.
A standalone note is copied beside the editor’s file. Other files go to
`attachments/`. Identical contents at the destination are reused. Different
contents get a numbered name. The copy remains if you discard your edit.
To avoid redirecting references, single-note import declines Markdown with
`[`, `<` or a leading `---`, including task lists and frontmatter. Open the
original folder instead. Dragging between different vaults is unsupported.

**Open in new window** opens the saved file. Each window keeps its own
draft. Saving checks the original bytes and file identity. If another window
saved first, use **Compare** and **Save a copy** to keep both versions.
Resuming another window’s draft creates a separate local copy.

## Skriv med kildene ved siden av

Åpne to notater i sidepanelet og velg **Del skriveflaten**. Du kan også
holde inne et notat eller en fane og velge **Åpne ved siden av**. Aktiv fane
har dempet bakgrunn og litt kraftigere tekst. En prikk viser et lokalt
utkast. Når du åpner en delt skriveflate igjen, skjules sidepanelet for
å gi plass til begge notatene. I et smalt vindu kan du bytte mellom
fanene. Utvid vinduet for å se begge rutene igjen. Velg
**Notatverktøy** for å skrive, se oppgaver, følge lenker eller legge ved en fil.
Åpne **Inspektør** og velg en overskrift eller oppgave for å hoppe til den.

Dra et notat, en fane eller en lagret overskrift til tittellinjen i den andre
ruten. Du kan også bruke **Sett inn lenke** og skrive inn en entydig overskrift.
Lenken settes inn ved markøren eller etter den markerte teksten. Filer i
hvelvet blir liggende på samme sted. Enkeltstående notater fra Filer kopieres
til mappen du skriver i. Andre filer kopieres til `attachments/`. Åpne hele
kildemappen hvis Markdown-filen inneholder `[`, `<` eller starter med `---`.
Da beholder lenker og metadata riktig sammenheng.

**Åpne i nytt vindu** viser den lagrede filen. Hvert vindu har sitt eget
utkast. Hvis noen har lagret en annen versjon, velger du **Sammenlign** og
**Lagre en kopi** for å beholde begge. Du finner lokale utkast under
**Gjenopprett utkast** selv om du lukker fanen.

## Keyboard · Tastatur

| Action | Handling | Shortcut |
| --- | --- | --- |
| Show notes | Vis notater | ⌥⌘B |
| Previous or next tab | Forrige eller neste fane | ⇧⌘[ / ⇧⌘] |
| Focus editor or other pane | Fokus på skriveflaten eller den andre ruten | ⌥⌘E / ⌥⌘P |
| Split or collapse | Del eller slå sammen | `⇧⌘\` |
| Inspector | Inspektør | ⌃⌘I |
| Insert link | Sett inn lenke | ⌥⌘L |
| Open in new window | Åpne i nytt vindu | ⇧⌘N |
| Save or close tab | Lagre eller lukk fane | ⌘S / ⌘W |

## Repeatable research session

Use the [build and test commands](iphone.md#build-and-verify) with an isolated
iPad simulator and a disposable copy of [Coast Journal](fixtures/Coast%20Journal).
Keep the original for comparison. Record the revision, device, OS, Xcode,
locale, text size, appearance, window size, input method and result bundle.

1. In Files choose the copy. Search for `halyards`. Open **The last ferry**
   and **Sound map**. Clear the search. Split the editor. In **Sound map**
   switch to Tasks. In **The last ferry** append `🎧`, select `granite` and
   leave the draft unsaved. Rotate, narrow the window to compact, switch
   apps, resume and expand. Check the selection, draft, tab order and Tasks
   pane. Tap **Inspector → Back at the studio** and check the insertion point.
2. Create `Research.md`. Put the cursor at the end. Drag the **Sound map**
   tab to the **Research** header. Expect `[[Sound map]]`. Use **Insert link**, enter
   `Across the sound` and choose `Logbook/The last ferry.md`. Expect
   `[[The last ferry#Across the sound]]`. Follow the link from Links. Verify
   the heading. Create `A/Jetty.md` and `B/Jetty.md`. Linking the latter
   from **Research** must produce `[[B/Jetty]]`. Save and reopen.
3. Drop a plain external `Sample.md` twice, then change its text and drop
   it again. Expect `Sample.md` and `Sample 1.md`. Repeat with a PNG called
   `Map #2.png` and check the encoded destination. An external note containing
   `[map](./Map.md)` must fail without copying. Replace the destination note
   in a disposable note during a drag. Confirm no stale link is inserted.
4. Open the saved **Research** note in a second window. Append `One` in the
   first and `Two` in the second. Suspend and resume. Save the first, then
   the second. Expect a conflict, with both versions visible in Compare.
   In the second window, leave the conflict open beside **Sound map**.
   Add an unsaved word in **Sound map** and select it. With **Sound map**
   still active, choose **Save a copy** in **Research**. Confirm the copy
   appears in that same pane with `Two`, the original ends in `One`, and
   **Sound map** keeps its selection, unsaved word and active tab. Repeat
   with the panes reversed.
   Make a fresh edit in the first window. Check the second window cannot
   discard that active draft.
5. Compare the returned sample with the original on desktop using
   `git diff --no-index -- "original/Coast Journal" "returned/Coast Journal"`.
   Check the expected additions and unchanged original bytes, including
   `[take]: Sound%20map.md`, YAML and line endings. Follow all new links.
   Repeat the [shared capture and preferences checks](iphone.md) on iPad
   and smoke-test opening and saving a note on iPhone.
6. Repeat in English and Bokmål, in both appearances, at standard and
   accessibility sizes. Check touch, pointer hover, Tab and Shift-Tab with
   Full Keyboard Access, the shortcuts above and VoiceOver labels and focus.
   On the same device compare one pane with two while opening Inspector.
   The [tablet tests](../ios/Tests/TabletTests.swift) attach outline and full
   inspector parsing times for 50 and 500 sections. Measure interaction
   latency separately.
7. Leave a split open with an unsaved draft in each pane, Inspector showing and
   a second window on another note. Restart the iPad. Expect both windows, the
   pane order, tabs, selection and drafts, and the Files folder without a new
   choice. Repeat the same state across two [TestFlight builds](testflight.md)
   without removing the app.
8. Repeat the [preview and Safari checks](iphone.md#build-and-verify) in steps 7
   and 8 on iPad, with Safari beside Rísta for the second one.

### Evidence and limits

On 13 December 2026, Xcode 27.2 on Apple Silicon macOS 27.0.1 built
`4aa50ff`. All 15 vault tests and nine tablet tests passed on an
11-inch iPad Air (M4) simulator running iOS 27.2. Recovery tests checked
both pane orders, the selected tab, the other pane’s selection, and a
copy that finished after its source pane closed.

An earlier test harness based on `98f113f` opened two sample notes and
invoked **Save a copy** in the inactive pane. In both appearances, the
recovered file opened on the left and **Sound map** kept its unsaved
edit and active tab on the right. Both copies matched the expected bytes
and neither original file changed. This exercise used a scripted save.
The manual walkthrough above also tests conflict detection.

The physical research session above still requires an iPad with a hardware
keyboard, touch, pointer and VoiceOver. Check compact multitasking, interaction
latency and the desktop round trip there. Signed Share, widget and Shortcuts
checks require provisioning and a compatible device.
