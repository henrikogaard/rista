# Rísta website assets

Use **Rísta** in visible copy and `Rista.app` for the macOS bundle name.
[Download for Apple Silicon](https://github.com/henrikogaard/rista/releases/latest)
is the public release link. Linux and Windows are experimental builds.
The mobile projects are development previews. Rísta works offline with
ordinary files. A folder provider can sync files independently of Rísta.

## Choose an image

These are lossless WebP files at the original capture sizes. They have no
added frames, captions or device mockups. Keep the window proportions and
use the light or dark image appropriate for the surrounding page. The two
desktop widths show different density settings. Reserve space using the
dimensions for the chosen source.

| Scene | Image and dimensions in pixels | Suggested alt text |
| --- | --- | --- |
| Main image | [Light](screenshots/live-light.webp) 2360 × 1642 · [Dark](screenshots/live-dark.webp) 2560 × 1642 | The last ferry in Live, with a lighthouse cover, linked places and a recording checklist. |
| Markdown | [Light](screenshots/split-light.webp) 2360 × 1642 · [Dark](screenshots/split-dark.webp) 2560 × 1642 | The same note in Markdown and rendered form side by side. |
| Navigation | [Dark](screenshots/inspector-dark.webp) 2560 × 1642 | The inspector shows the note’s properties, outline and four backlinks. |
| Folder pages | [Dark](screenshots/gallery-dark.webp) 2560 × 1600 | The Logbook gallery with The last ferry and Sound map pinned above three other notes. |
| Search | [Dark](screenshots/search-dark.webp) 2440 × 1642 | Two results for “halyards” with the matching sentence from The last ferry in context. |
| Graph | [Light](screenshots/graph-light.webp) 2440 × 1642 | A graph connects The last ferry to the places and recordings it mentions. |

## Mobile previews

These captures illustrate the projects in development. They do not show a
store release or live synchronization between devices.

| Scene | Light | Dark | Suggested alt text |
| --- | --- | --- | --- |
| iPhone · 1260 × 2736 | [Light](screenshots/iphone-light.webp) | [Dark](screenshots/iphone-dark.webp) | The last ferry in the iPhone editor with Write, Tasks and Links controls. |
| iPad · 1640 × 2360 | [Light](screenshots/ipad-light.webp) | [Dark](screenshots/ipad-dark.webp) | The ferry draft and a task from Sound map in adjacent iPad panes. |
| Android · 900 × 1800 | [Light](screenshots/android-light.webp) | [Dark](screenshots/android-dark.webp) | The Android editor showing Markdown, frontmatter and the Logbook folder. |

<p>
  <img src="screenshots/iphone-light.webp" width="138" alt="The last ferry on iPhone" />
  <img src="screenshots/ipad-dark.webp" width="208" alt="Two notes side by side on iPad" />
  <img src="screenshots/android-light.webp" width="150" alt="Markdown and properties on Android" />
</p>

## Artwork and examples

- [App icon](icon.svg) · [PNG](icon.png) · [Dark tile](logos/rista-icon-dark.svg)
- [Ink mark for light backgrounds](logos/rista-mark.svg) · [Paper mark for dark backgrounds](logos/rista-mark-light.svg)
- [Lighthouse illustration](../docs/fixtures/Coast%20Journal/Logbook/coast.svg) · [The last ferry](../docs/fixtures/Coast%20Journal/Logbook/The%20last%20ferry.md) · [Sound map](../docs/fixtures/Coast%20Journal/Logbook/Sound%20map.md)
- [Brand guidelines](../DESIGN.md) · [CSS tokens](../design/tokens.css) · [License](../LICENSE)

Use the files directly from a pinned checkout. Keep hero text and links in
HTML so visitors can select and translate them. Let the page render the
chosen image at its natural aspect ratio.

## Capture record

The [Coast Journal walkthrough](../docs/rendered-checks.md) uses synthetic
content. The desktop images come from macOS 27 development builds during
the 0.5.0 work. Light Live and Split are from
the [#468](https://github.com/henrikogaard/rista/pull/468) pass. Dark Live,
Split, Inspector, Search and the light graph are from the
[#471](https://github.com/henrikogaard/rista/pull/471) workspace.
The Gallery image comes from [#474](https://github.com/henrikogaard/rista/pull/474).
The gallery test also used folders A and B to distinguish duplicate names.
The iOS simulator and Android emulator images come from
[#463](https://github.com/henrikogaard/rista/pull/463).
