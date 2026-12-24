# Keyboard and VoiceOver

## Writing and navigating on macOS

Use the default shortcuts below with an open vault. On a Mac configured to
use the top row for system controls, hold Fn when pressing F6.

| Goal | Keys |
| --- | --- |
| Restore a section or panel | ⌘K → Arrange panels → Return opens **Settings → Panels**. Tab to **Show sidebar** or **Show inspector** and press Space. Tab to the switch of the hidden item and press Space to show it. The move and size buttons also work without dragging. |
| Reach the files | F6 reveals the sidebar and focuses the tree. Up and Down move between entries. Right expands a folder and Left collapses it. Return opens the selected note or folder page. Escape goes back to the editor. |
| Write and save | ⌘2 selects Source. Type Markdown and press ⌘S. ⌘1 switches to Live. |
| Find a note | ⌘⇧F opens project search. Type a query, use the arrows and press Return to open a result. Escape dismisses the search and restores focus. |
| Work in two panes | Press ⌘K and choose **Split pane right** or **Del felt til høyre**. Press ⌘⌥← or ⌘⌥→ to move between panes. |
| Change appearance | Press ⌘, type `appearance` and press Return. ← and → move between Dark, Light and System. Space selects a choice. Escape closes the [Settings](settings.md) window and returns the keyboard to the note. |
| Change workspace density | Press ⌘, type `density` and press Return. ← and → move between Compact, Comfortable and Spacious. Space applies the choice. |
| Go between Settings and the note | Use the macOS shortcut for the next window, and Settings stays open. ⌘, brings it back with the search field ready. Tab goes around inside Settings and never leaves it. |
| Restore developer tools | Press ⌘, type `toolbar` and press Return. Space toggles **Show developer tools**. Tab reaches Reset, the move buttons and each visibility switch. |

The selected tab has a filled background. In a split, the focused pane
has the stronger fill and a heavier tab title. The close button stays
visible there, except on pinned tabs. Other close buttons appear on
pointer hover or keyboard focus. Search and the file tree show selection
with a filled row and a heavier title. Focused fields use a single outline
that follows all four edges, even inside a scrolling dialog.
A tab's accessible name includes its unsaved, pinned or preview state.
Icon buttons and tab close targets reserve at least 24 × 24 logical pixels.

## Default Graphite contrast

The Rust test `workspace_contrast_for_labels_focus_and_graphite_selection`
computes relative luminance from the sRGB theme tokens. Each ratio below
uses the lighter luminance plus 0.05 divided by the darker luminance plus
0.05. The first two rows show the lowest ratio across the canvas, group
box, sidebar, popover, muted and accent surfaces.

| Pair | Night | Day |
| --- | ---: | ---: |
| Muted text on chrome | 4.55∶1 | 5.19∶1 |
| Focus ring on chrome | 5.97∶1 | 5.52∶1 |
| Hint on editor background | 6.47∶1 | 6.07∶1 |
| Selection on editor background | 3.07∶1 | 3.13∶1 |
| Editor foreground on selection | 4.64∶1 | 5.38∶1 |

These measurements cover the specified opaque token pairs. Syntax colors,
translucent overlays, other palettes and custom themes can differ.

## macOS verification

On 13 December 2026, the arm64 debug build ran on macOS 27.0 (26A425)
with an isolated profile and a three-note test vault. The notes included
YAML, headings and an unchecked task. The baseline was `c9c762a`.

- **Keyboard only.** An initial development build opened Field notes via
  F6, Down and Return. It saved a marker, found “winter” on line 8,
  dismissed search, changed Dark to Light, split right and opened Journal
  on the left. Switching back and saving changed only Field notes. Repeats
  on `3ab71f9` and `2e96480` confirmed the editor accepted letters at the
  original caret after dismissing search and Settings. The saved suffix
  was `xyz`.
- **VoiceOver.** On `f5260ac`, macOS reported VoiceOver enabled during
  the same journey. Control-Option-Right moved the VoiceOver cursor and
  the caption panel showed “Forward, button”. Control-Option-Space
  dismissed Settings. Reopening it and selecting Light with Tab and
  Space persisted the choice. The two editor values matched the files
  on disk. Field notes gained the suffix `vocp` and Journal still contained
  only `Another note`. VoiceOver was off before and after the test.

### Accessibility tree checks

The following observations come from the macOS accessibility tree on
`f5260ac`. The English window was 1280 × 801. The Norwegian window was
775 × 620 with note size 22 and interface size 14. Settings was inside the
workspace in that build. The window it has now has not been checked this way.

| Surface | Observed roles, values and actions |
| --- | --- |
| Files | Pressing **Expand Folder** exposed **Open Child** and changed the action to **Collapse Folder**. **Open folder Folder** was a separate action. |
| Tabs and modes | **Field notes** was a selected `AXRadioButton` in **Open notes**. **Source mode** was an `AXCheckBox` with value 1. In Live, **Direkteforhåndsvisning** had value 1 and **Kildemodus** had value 0. |
| Editor and search | **Markdown-kilde · Field notes.md** exposed the Markdown text through `AXTextArea`. **Find in project** was a heading and an `AXTextField` with value `winter`. The result included the file, line and matching text. |
| Live and properties | **Rediger linje 8** exposed the paragraph. **Oppgave på linje 12** was unchecked and **done** was checked. Pressing **Rediger egenskaper** revealed the **Egenskaper** heading, **Lukk**, **Fjern status** and **Verdi for status** with value `Ready`. |
| Settings | **Lukk innstillinger** was a button. **Skrifttype i kildevisning**, **Tekststørrelse i notater** and **Størrelse på grensesnitt** were pop-up buttons with values SF Mono, 22 and 14. |
| Target size | The measured frames for closing a tab, switching modes, editing properties, toggling a task and closing Settings were each 24 × 24. The folder disclosure row measured 242 × 25. |

The test sampled VoiceOver captions, keyboard actions, AX values and file
contents. It did not assess speech quality, every palette, every dialog,
or the Linux and Windows accessibility backends. The three standard macOS
window buttons use system subroles and had no text label in the snapshot.

### Render checks

On `2e96480` with VoiceOver off, the dark search field and the light
appearance choice had visible focus rings. Searching for `win` showed
“1 result” in English and “1 treff” in Norwegian. In the 785 × 624 window,
the Norwegian calendar exposed “desember 2026” and the status bar showed
the line, column and word count in Norwegian. The enlarged labels fit
alongside their controls. The light picture is from 23 December 2026. It
has the same size and choices, and shows Settings in its own window.

![Graphite Night, English project search with the query focused and a single matching line](screenshots/accessibility-dark.png)

![Graphite Day, Norwegian Settings with Lys focused, note size 22 and interface size 14](screenshots/accessibility-light.png)
