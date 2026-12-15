# nerdload Option A "Quiet list", version 3: build spec for egui

Mockup: `docs/mockups/option-a.html` (screens with phase labels, Dark or Light, 900 x 560 or 640 x 400; the hash `#main,dark,640`
opens a view directly). Earlier versions: `option-a-v1.html`, `option-a-v2.html`.

This spec replaces these parts of `docs/design.md`: section 1 (window layout), 2 (no "Paste from clipboard" button, pre-fill on open),
3 (row layout, actions, words), 6 (global actions), 7 (Settings is its own window), 8 (keyboard), 9 (look), 11 (words, where they
differ). Engine behaviour in design.md stays as it is.

Feature map note for the builder (no map writes were made by this spec): remove "paste from clipboard button" and "settings done
button"; add controls "row more button", "toolbar more button", "status bar limit text" (opens Settings), "saving to link" (opens
Settings), the menu bar items in section 3, "quit confirm" and "delete failed download"; the clipboard rule's guard is the read on
dialog open only. Remove any per-row speed limit control.

All sizes are egui points. Button labels use title case (macOS style), body text sentence case.

## 1. Build phases

| Phase | Contents | Mockup screens |
|---|---|---|
| 1 | The grid list, merged toolbar, menu bar, window life cycle (section 4), Add dialog, row "…" and context menu, status bar, filter, cancel and quit confirms, empty state, Settings window (Phase 1 rows only), accessibility labels and the egui_kittest table. Only features the engine has today; nothing from phase 2 or 3 is shown. | "Main list, P1 only" and every P1 tab |
| 2 | Safety: quarantine flag on finished files, file name cleanup and the "installer" / "app" tags, keep-awake (IOPMAssertion) and its status bar item, disk space check and the "Not enough disk space" pause, finish notification, Dock badge. | "Notification and Dock", P2 rows in Settings |
| 3 | Power: New link for expired links, checksum verify and chips, one global speed limit (Settings, status bar text, the "Limited" note), multi-connection downloads with the "8x" chip and the segment view on the selected row. | "New link", "Verify checksum", P3 rows in Settings |

"Main list, all phases" shows the finished design.

## 2. Window, chrome and sizes

| Part | Size |
|---|---|
| Window | default 900 x 560, minimum 640 x 400 points times the egui zoom factor (set the viewport minimum again when zoom changes, so the layout never goes below its 640 stage; this keeps design.md's "no clipping at 150 percent") |
| Title bar | merged into the toolbar: `ViewportBuilder::with_fullsize_content_view(true)`, `with_title_shown(false)`, `with_titlebar_shown(false)` (egui-winit turns that into winit's transparent title bar). The traffic lights then sit in the top 28 points; to centre them in the 52 point bar, attach an empty NSToolbar with the unified style through objc2 (eframe and winit have no setting for the button position). The window title "nerdload" stays set for the Window menu and VoiceOver. Saves 28 points. |
| Toolbar | 52 tall, 20 side padding, the first control starts at x = 78 (room for the traffic lights). Empty toolbar space drags the window (`ViewportCommand::StartDrag` on drag start). 1 px `hair` line below. |
| List | fills the rest. `ScrollArea::vertical().show_rows(ui, 76.0, rows, ...)`: every row is exactly 76 (75 plus a 1 px hairline), so 500 and more rows stay cheap. Floating scroll bar 6 wide, 5 from the right edge. |
| Status bar | 34 tall, 20 side padding, 1 px `hair` line above. Every item has a hit height of 28. |
| Rows visible | 900 x 560: 474 list points, 6 full rows. 640 x 400: 314, 4 full rows. |

Repaint: `ctx.request_repaint_after(250 ms)` only while a row is Downloading, Retrying (countdown) or a checksum is running; otherwise
repaint only on input and engine events.

## 3. Menu bar (native, not egui)

Built with NSMenu (for example the `muda` crate's `init_for_nsapp`), routed to the same jobs as the buttons. Shortcut glyphs are
shown by macOS.

- **nerdload**: About nerdload; Settings… ⌘,; separator; Hide nerdload ⌘H; Hide Others ⌥⌘H; Show All; separator; Quit nerdload ⌘Q.
- **File**: Add Downloads… ⌘N; separator; Close Window ⌘W.
- **Edit**: Cut ⌘X, Copy ⌘C, Paste ⌘V, Select All ⌘A (needed so text fields get the standard commands).
- **View**: Filter ⌘F.
- **Download** (acts on the selected row; items that do not apply are disabled): Pause or Resume (title follows the row) Space;
  Show in Finder ⇧⌘R; separator; Pause All ⇧⌘P; Resume All ⇧⌘U.
- **Window**: Minimize ⌘M, Zoom, nerdload (brings the main window back).
- **Help**: nerdload Help (opens the project page).

## 4. Window life cycle

- ⌘W or the red button closes the window; downloads continue and the app stays in the Dock. (eframe: on close request send
  `ViewportCommand::CancelClose` and `ViewportCommand::Visible(false)`.)
- Clicking the Dock icon reopens the window (needs `applicationShouldHandleReopen` through objc2, winit does not expose it).
- ⌘Q with active downloads asks first: modal "Quit nerdload?", "{n} downloads will pause and resume next time." (n = Downloading, Retrying and Queued rows; "1 download will pause…" for one), buttons "Quit"
  and "Keep Downloading" (default, Esc). With nothing active it quits at once. Quit saves the list; active rows become Queued.
- Clicking the body of a finish notification brings the window forward and selects that row. The notification's "Show" button is
  Show in Finder.

## 5. Type (egui default fonts)

egui's default proportional font and default monospace, regular only. "Strong" in egui is a brighter colour, not bold: names use the
`text` colour, secondary text the `weak` colour. Monospace is used for digits only (sizes, speeds, ETA numbers, percents, counts) and
for the checksum. The system font fallback already loaded for non-Latin names stays.

| Use | Size |
|---|---|
| File names, body text, dialog text, menu items, Settings labels | 14 |
| Buttons | 13.5 |
| Status word in a row | 13, in the state colour |
| Secondary text: detail line, status bar, hints, dialog status lines | 12.5 |
| Digits | 12.5 monospace (13 in the checksum field) |
| Link box in the Add dialog | 13.5 proportional |
| Dialog heading | 18; empty state heading 20 |
| Tags and chips | 11.5 |

Line heights: name line 20, detail line 17, status bar 18, link box 20.

## 6. Spacing

Base unit 4. 6: icon to label inside one button, bar to text. 8: dot to status word, before a tag or chip (parts of one item).
12: the minimum gap between any two controls (buttons, slots, toolbar and status bar items, dialog buttons); row column gaps below
680. 16: row column gaps at 680 and wider, label to control in Settings, button side padding. 20: window side padding. 24: dialog
padding.

## 7. Row grid

Columns are computed once per frame from the list width W and shared by every row. Left columns are placed from the left, the size
column and slots from the right, the name takes the rest.

| Column | Wide (860 and up) | 640 stage | Content |
|---|---|---|---|
| Status | x 20, 104 wide | x 20, 104 wide | 8 point dot (filled, or a 2 point ring for Queued and Retrying), 8 gap, status word |
| gap | 16 | 12 | |
| Name | x 140, width W - 610 | x 136, width W - 350 | name line, bar, detail line |
| gap | 16 | 0 | |
| Size | 148 wide, right edge W - 306, right aligned | folded into the detail line | |
| gap | 16 | 12 | |
| Primary slot | x W - 290, 92 wide | x W - 202, 92 wide | the only bordered button in a row |
| gap | 12 | 12 | |
| Secondary slot | 124 wide, right edge W - 62 | 36 wide icon, right edge W - 62 | quiet button, right aligned in the slot |
| gap | 12 | 12 | |
| More | x W - 50, 30 wide | x W - 50 | quiet "…" icon button |

Measured in the mockup (its window has a 1 point border, so W = 898 and 638): status 20, name 140, size right edge 592, primary 608,
secondary right edge 836, more 848; at 640: 20, 136, primary 436, secondary right edge 576, more 588. Name column 288 wide in both.

Name column inside the 75 point row (centred block): name line 20 (name, then tag and "8x" chip with 8 gaps); 7 gap; bar 4 tall,
radius 2 (6 tall segments on the selected multi-connection row); 6 gap; detail line 17. Done rows have no bar: name line, 4 gap,
detail line.

Size column: line 1 "3.4 / 5.8 GB" (the unit is written once when both share it; TB above 1000 GB), line 2 the speed while
Downloading, else the percent. Queued and Done: one line, the total. Unknown size: "12.4 MB" and the speed under it.

Middle cut: measure the name galley against what is left on the name line; if it does not fit, keep the last 14 characters (this
keeps any multi-dot extension of 14 or fewer, such as ".osm.pbf" or ".tar.xz") and cut from the middle with the ellipsis character
"…". Cache the result by (name, available width). Tooltip: full name and link.

Row backgrounds: `bg`; hover `hover`; selected `sel` plus a 3 x 75 accent bar at x 0; while its context menu is open, a 2 point
accent outline inset.

### Buttons in a row

- Primary slot: bordered button (`btn` fill, `bline` border, `text` label), 92 x 30, radius 7, left aligned in the slot.
- Secondary slot and "…": quiet. At rest no fill and no border, label in `weak`. Hover and keyboard focus: `bg3` fill, label in
  `text`. On the selected row they get a 1 point `bline` border, so the row's actions read as one group. Always visible.
- Cancel and Delete… are 92 wide at the right of the 124 slot, so Cancel is never the widest or most prominent button. Show in
  Finder uses the full 124.
- "Does not match" rows: the primary is "Show in Finder" (bordered). The secondary slot is empty in this state, so the primary may
  span the primary gap and secondary columns (start at the primary x, width = label galley + 32, about 112; 140 available at 640).
  Open moves into "…". The primary left x stays the same as every other row.

### Narrow window, in this order

Measured natural widths in the mockup: toolbar with all buttons 880 (893 while filtering, with the filter field at 160); status bar
733 with full counts, 835 with "3 of 12 shown · ". Better still, measure at run time and collapse when the natural width does not fit,
in this order:

1. Below 900, or while filtering: the filter field shrinks from 200 to 160.
2. Below 860: Pause All, Resume All and Clear Finished move into one quiet "…" button (accessible name "More toolbar actions");
   the status bar shows short counts ("6 active, 2 paused, 1 failed") and the keep-awake item shows its sun only; the size column
   folds into the start of the detail line.
3. Below 720: the secondary slot becomes a 36 point icon (x for Cancel, bin for Delete…, folder for Show in Finder), right edge
   unchanged.
4. Below 680: row column gaps 16 to 12.

Never collapsed: the status word, the primary button and label, the "…" button.

## 8. States, slots and detail lines

Every state below is complete; nothing else is ever shown. "·" separates parts. Notes on Downloading rows are drawn in the order
ETA · limit note · connection note · parts note, and cut from the end when the line does not fit: parts first, then connection, then
limit. The ETA is never cut.

| State | Status word (dot) | Primary | Secondary | Detail line, wide | Detail line, 640 |
|---|---|---|---|---|---|
| Downloading, size known | Downloading (filled, accent) | Pause | Cancel | "15 min left", then notes: "Limited" (P3, only while the global limit is on), "Server allows one connection" (P3), "5 of 8 parts done" (P3) | "3.4 / 5.8 GB · 2.6 MB/s · 15 min left", then the same notes |
| Downloading, size unknown | Downloading (filled, accent) | Pause | Cancel | "Size unknown"; static striped track, no ETA | "12.4 MB · 0.7 MB/s · Size unknown" |
| Retrying | Retrying (ring, accent) | Pause | Cancel | "Connection lost. Trying again in 12 s (2 of 5)" | "Connection lost. Retry in 12 s (2 of 5)" |
| Queued | Queued (ring, weak) | Pause | Cancel | "Waiting for a free slot" | same |
| Paused | Paused (filled, paused) | Resume | Cancel | "3.4 of 5.8 GB" | same |
| Paused, disk full (P2) | Paused | Resume | Cancel | "Not enough disk space. Free 1.2 GB to resume." in `paused` | "Disk full. Free 1.2 GB, then Resume." |
| Failed, other causes | Failed (filled, fail) | Retry | Delete… | the message for its cause in `fail` (table below), raw error in the tooltip | the 640 message from the table |
| Failed, link refused (HTTP 401, 403, 410) | Failed | New Link (P3; Retry in P1) | Delete… | "The server refused the link. It may have expired." in `fail`, tooltip "HTTP 403" | "Link refused. It may have expired." |
| Done | Done (filled, done) | Open | Show in Finder | "Today 14:02 · ~/Downloads", then the chip "Verified" (P3) if checked | "132.4 MB · Today 14:02" |
| Done, checksum does not match (P3) | Done | Show in Finder (spans the empty secondary) | (none) | "Today 13:47 · ~/Downloads" and the chip "Does not match" | "74.9 MB · Today 13:47" and the chip |

Failure messages (wide / 640; the HTTP code or OS error goes in the tooltip):

| Cause | Wide | 640 |
|---|---|---|
| Retries used up (connection lost 5 times) | "Connection lost. Retry when you are back online." | "Connection lost. Retry later." |
| Stalled 30 s without data | "The server stopped sending data." | "Server stopped sending." |
| HTTP 404 | "The file is no longer on the server." | "File not on the server." |
| HTTP 401, 403, 410 | "The server refused the link. It may have expired." | "Link refused. It may have expired." |
| HTTP 429 after retries | "The server is busy. Try again later." | "Server busy. Try later." |
| HTTP 5xx after retries | "The server had a problem. Try again later." | "Server problem. Try later." |
| Other HTTP 4xx | "The server refused the download (HTTP 4xx)." | "Server refused (HTTP 4xx)." |
| Name lookup or TLS failure | "Could not reach the server." | "Server not reachable." |
| Disk write error | "Could not write the file. Check the disk." | "Could not write the file." |
| Folder missing and cannot be created | "Could not create the download folder." | "Could not create the folder." |
| File changed on the server, restart failed | "The file changed on the server. Retry starts over." | "File changed. Retry starts over." |

Retrying's countdown updates once a second (the 250 ms repaint). Resume on a disk-full row checks free space first and keeps the
message if it is still short. Delete… asks first (section 12) then deletes the partial file and removes the row.

Tags (P2): "installer" for .dmg and .pkg, "app" for .app and .command, neutral (`bg3` fill, `weak` text), tooltip "Installs or runs
software. Check where it came from before opening."

## 9. Row "…" menu and context menu

Opened by the row's "…" button (anchored, right edges aligned, 4 below) or by a secondary click anywhere on the hovered row rect (at
the pointer). Never lay a click sense over the row (design.md QA: it swallowed the Pause and Cancel clicks). Instead read the pointer:
if `ui.rect_contains_pointer(row_rect)` and `ctx.input(|i| i.pointer.secondary_clicked())` and no row button was hovered, open the
menu at the pointer position (an `egui::Popup` or `Area` anchored there). 250 wide, padding 6, items 30 tall, 14 text, shortcut glyphs
at the right. Items that do not apply are hidden, not disabled. Order:

1. The primary action of the state (Pause, Resume, Retry, New Link…, Open).
2. Show in Finder ⇧⌘R (every row; before Done it reveals the partial file), unless it is already the primary.
3. Copy Link, Copy File Path.
4. Done rows: Verify Checksum… (P3); "Does not match" rows also show Open here.
5. Separator.
6. Remove from List ⌫ (Done and Failed rows).
7. Cancel… (active and paused rows) or Delete… (Failed rows): destructive last.

No per-row speed limit anywhere.

## 10. Toolbar and status bar

Toolbar, left to right with 12 gaps after the 78 point inset: "+ Add Downloads…" (primary), filter field (200 x 30, `bg2`, search
glyph, "Filter" and "⌘F"; active: accent border and `accentSoft` ring, the query, and a clear button with a 24 x 24 hit area),
flexible space, Pause All, Resume All, Clear Finished, Settings (quiet 30 x 30 gear). While a filter is on, the global buttons act on
the rows shown and read "Pause Shown", "Resume Shown"; Clear Finished clears the finished rows shown. Each is disabled when it has
nothing to act on. On the empty list the filter field and the global buttons are disabled.

Status bar: left the counts, "4 downloading, 1 retrying, 1 queued, 2 paused, 1 failed" (zeros left out; "12 finished" when nothing is
active; while filtering it starts "3 of 12 shown · "). Right, with 1 x 16 separators: the keep-awake item (P2, only while it is holding
the Mac awake: sun glyph and "Keeping Mac awake", tooltip "nerdload is keeping your Mac awake while it downloads. Turn this off in
Settings."), "Limited to 5 MB/s" (P3, only while the limit is on; accent text, hover fill, opens Settings), then the total speed
(digits in monospace, `text`). The counts update as soon as a download finishes. Empty list: blank.

## 11. Add Downloads dialog

Modal (`egui::Modal`, role Dialog, named "Add Downloads"), 560 wide, radius 12, padding 22 / 24 / 22. A click on the backdrop does
nothing.
- Heading "Add Downloads".
- Link box: 6 rows (144 tall), one link per line, no wrapping: long links scroll sideways (horizontal scroll bar). Focused on open,
  caret at the end. Placeholder: "Paste or type links, one per line. You can also drop .webloc or .txt files."
- Status line under the box, 12.5, with a glyph.
- Footer: "Saving to: ~/Downloads", where the folder is a link that opens Settings; then "Cancel" and the primary "Add 3 Downloads".

On open (only when "Fill in links from the clipboard when adding" is on): read the clipboard once with arboard and run `parse_urls` on
the whole text. Verified on this Mac: the read shows no system prompt.
- Only valid http or https links: put them in the box, one per line; status "3 links found in clipboard" (`done`, check glyph;
  "1 link found in clipboard"); primary "Add 3 Downloads" (accessible name "Add 3 downloads").
- Links mixed with other text: box empty; status "Nothing filled in: the clipboard has more than links." (`weak`, info glyph).
- Empty clipboard, or text with no links: box empty; status "Clipboard has no links".
- Read error: "Could not read the clipboard".
- Fallback if a future macOS shows a paste prompt for programmatic reads: do not read on open; the box opens empty and the user
  pastes with ⌘V (the same parse runs on the text).

Editing: the user can paste or type at any moment; on every change the box is parsed. Valid: primary counts the links. Empty:
"Add Downloads", disabled. Invalid: disabled, and the status line names the first bad word in `fail` with a warning glyph:
'"see" is not a link. Use only http or https links.' Once edited, the status line describes the box, not the clipboard.
Drops: winit only delivers files, so links cannot be dragged in; dropped .webloc files (read the URL key) and .txt files (parse the
text) are added to the box. ⌘↩ adds; Esc or Cancel closes.

## 12. Confirms

- Cancel (active or queued row): "Cancel this download?", "The partly downloaded file will be deleted.", then name and progress
  ("ubuntu-24.04.iso, 3.4 GB of 5.8 GB"). Buttons "Delete Partial File" (danger: `failSoft` fill, `fail` border, `failInk` text) and
  "Keep Downloading" (primary, default, Esc). On a paused row the keep button reads "Keep".
- Delete… on a Failed row: "Delete this download?", "The partial file will be deleted and the row removed.", buttons "Delete Partial
  File" and "Keep".
- Quit: section 4.

All 440 wide, role Dialog named by the heading.

## 13. Settings window

Its own window: `ctx.show_viewport_immediate` with title "Settings", 520 wide, not resizable, opened by ⌘, the app menu or the gear.
No Done button: every change applies and saves at once; ⌘W or Esc closes it. If the viewport is ever unavailable
(`ViewportClass::EmbeddedWindow`), fall back to an `egui::Modal` with a "Done" button. Padding 20 / 24 / 24, rows at least 34 tall, 10 gaps,
label column 190, 16 gap:
- Download folder (P1): path field and "Choose…".
- Downloads at once (P1): slider 1 to 8, default 3.
- Connections each (P3): slider 1 to 16, default 8; note "1 to 16, default 8. Uses 1 when the server does not allow ranges."
- Speed limit (P3): segmented "Off" / "Limit to", number field, "MB/s". This is the only speed limit in the app.
- Checkboxes: "Fill in links from the clipboard when adding" (P1), "Resume unfinished downloads at start" (P1), "Notify me when a
  download finishes" (P2), "Keep the Mac awake while downloading" (P2).
- Theme (P1): System, Light, Dark.

## 14. New Link (P3) and Verify Checksum (P3)

New Link: a small modal anchored to the failed row (right edge on the row's "…" right edge, 6 below the New Link button, moved up to
stay inside the window), 440 wide (420 at 640), padding 14 x 16, 10 gaps: "Paste a new link to continue from 62%", the link field
(focused, filled from the clipboard if it holds exactly one link), "The new link must give the same file (1.1 GB). nerdload checks the
size first.", buttons "Close" and "Continue". The row keeps its fixed height (no inline panel), so `show_rows` stays valid.

Verify Checksum: modal 480 wide, from the row menu of a Done row. "Firefox 133.0.dmg, 132.4 MB", a wrapping monospace field
(example: a real 64 character SHA-256, d568752cacbe95f085fd17f33626b358198c8f49bcaa68e51aaddf8a7f478d2b), "SHA-256 detected." (or
MD5, SHA-1), then while hashing "Checking… 42%" with a 4 point bar, buttons "Cancel" and "Verify" (disabled while checking). The
result is the row's chip.

## 15. Empty state and filter

Empty list, centred: "No downloads yet" (20), "Copy a link, then press ⌘N." (14, weak), primary "+ Add Downloads…" 36 tall. Filter
field and global buttons disabled, status bar blank.

Filter with no match: centred "No downloads match "zip"." and a "Clear Filter" button; status bar "0 of 12 shown · …". Highlight of
the match in names: `accentSoft` tint only, no outline.

## 16. Notification and Dock (P2, macOS)

- Notification (UNUserNotificationCenter): title "Download finished", body "ubuntu-24.04.iso, 5.8 GB", action "Show" (Show in Finder).
  Clicking the body: section 4.
- Dock: the monogram icon unchanged; the badge (NSDockTile) is the number of active downloads, none when zero. nerdload draws no
  progress into the icon.

## 17. RTL names

egui neither reorders nor joins right to left text. Persian and Arabic names show their letters unjoined, and without help also in
reversed order. Plan: reorder each name with the `unicode-bidi` crate before layout (correct order), and accept the missing joining.
The mockup's Persian row is drawn that way (letters forced apart) and says so under the window.

## 18. Keyboard and focus

| Keys | Action |
|---|---|
| ⌘N | Add Downloads |
| ⌘F | Focus the filter; Esc clears it |
| ⌘, | Settings window |
| ⌘↩ | Add (in the Add dialog, when enabled) |
| Esc | Close the dialog, menu or anchored modal; clear the filter |
| Up, Down | Move the selection (when the list has focus) |
| Space | Pause or resume the selected row |
| ⌘O | Open the selected Done file |
| ⇧⌘R | Show in Finder |
| ⌫ | Remove the selected Done or Failed row (never Cancel) |
| ⇧F10 or the context menu key | Open the selected row's menu |
| ⇧⌘P, ⇧⌘U | Pause All, Resume All |
| ⌘W, ⌘Q | Close window, quit (section 4) |

Focus order: toolbar controls, then the list as ONE tab stop (like a macOS table: it shows a 2 point accent focus ring and Up and Down
move the selection), then Tab enters only the selected row's buttons (primary, secondary, "…"), then the next Tab leaves for the
status bar items. Shift+Tab reverses. Enter activates the focused button. Focus inside a row keeps that row selected.

Hover and focus: row hover `hover` fill; button hover `bg3`; pressed `line`; keyboard focus a 2 point accent ring 2 points outside
the control. Tooltips after 0.5 s carry the shortcut glyphs.

Motion: only a 120 ms fade when a dialog, menu or modal opens. Progress jumps. No backdrop or frosted blur and no gradients; the only
soft edge is egui's built-in window `Shadow` (offset 0,6, blur 16, black at 0.45 dark, 0.16 light). The unknown-size stripes are
static (drawn as short line segments).

## 19. Accessibility build rules

- In egui 0.38 `WidgetType` is `egui::Role` (accesskit's Role), so every role below is set through `WidgetInfo` or, for nodes that
  are not widgets (list, row summary, dialogs), with `ctx.accesskit_node_builder(id, |node| { node.set_role(..); node.set_label(..) })`.
- Every row exposes one summary node, role ListItem, created before its buttons so it sits under them (a `Sense::hover()` response
  allocated first, or `accesskit_node_builder` with the row id; never a click sense):
  "ubuntu-24.04.iso, Downloading, 58 percent, 15 min left" (unknown size: "…, Downloading, size unknown"; Done: "…, Done").
- All painted text (names, detail lines, size column, status bar) is also exposed as labels; nothing is only painted.
- Progress bars: role ProgressIndicator with the value 0 to 100 (none for unknown size).
- The list: role List, named "Downloads". Dialogs and the Settings window: role Dialog named by their heading.
- Accessible names are unique per row; shortcut text appears only in tooltips, never in the names.
- Countdown and timing texts change every second, so tests assert them with a regex
  (`Connection lost\. (Trying again|Retry) in \d+ s \(\d of 5\)`).

Controls for egui_kittest (role, accessible name):

| Control | Role | Accessible name |
|---|---|---|
| Toolbar add | Button | Add Downloads… |
| Filter field | SearchInput | Filter |
| Filter clear | Button | Clear filter |
| Pause All / Pause Shown | Button | Pause All / Pause Shown |
| Resume All / Resume Shown | Button | Resume All / Resume Shown |
| Clear Finished | Button | Clear Finished |
| Toolbar "…" (narrow) | Button | More toolbar actions |
| Settings gear | Button | Settings |
| Downloads list | List | Downloads |
| Row summary | ListItem | NAME, STATE, N percent, ETA |
| Row progress | ProgressIndicator | NAME progress |
| Row Pause / Resume / Retry | Button | Pause NAME / Resume NAME / Retry NAME |
| Row New Link | Button | New link for NAME |
| Row Open | Button | Open NAME |
| Row Cancel (also icon at 640) | Button | Cancel NAME |
| Row Delete… (also icon at 640) | Button | Delete NAME |
| Row Show in Finder (also icon at 640) | Button | Show NAME in Finder |
| Row "…" | Button | More actions for NAME |
| Row menu items | MenuItem | Pause, Show in Finder, Copy Link, Copy File Path, Verify Checksum…, Remove from List, Cancel…, Delete… |
| Status bar limit | Link | Limited to 5 MB/s |
| Status bar keep awake | Label | Keeping Mac awake |
| Add dialog | Dialog | Add Downloads |
| Link box | MultilineTextInput | Links |
| Saving to link | Link | Saving to ~/Downloads, change in Settings |
| Add confirm | Button | Add 3 downloads (Add 1 download, Add downloads) |
| Add cancel | Button | Cancel |
| Cancel confirm | Dialog | Cancel this download? |
| Delete partial file | Button | Delete Partial File |
| Keep | Button | Keep Downloading / Keep |
| Quit confirm | Dialog | Quit nerdload? |
| Quit / Keep downloading | Button | Quit / Keep Downloading |
| Settings window | Dialog | Settings |
| Choose folder | Button | Choose… |
| Sliders | Slider | Downloads at once / Connections each |
| Speed limit | RadioGroup and SpinButton | Speed limit / Limit in MB/s |
| Checkboxes | CheckBox | their full label text |
| Theme | RadioGroup | Theme |
| New Link modal | Dialog | New link for NAME |
| New Link field, Close, Continue | TextInput, Button, Button | New link, Close, Continue |
| Verify dialog | Dialog | Verify Checksum |
| Checksum field, Cancel, Verify | TextInput, Button, Button | Checksum, Cancel, Verify |
| Empty state add | Button | Add Downloads… |
| Clear Filter (no match) | Button | Clear Filter |

## 20. Colour tokens

Dark keeps the original spec colours; light uses the darker state colours. Button edges that carry the shape use `bline`.

| Token | Dark | Light | Use |
|---|---|---|---|
| bg | #1E1E20 | #FFFFFF | window, rows, dialogs |
| bg2 | #252528 | #F5F5F7 | menus, filter and path fields |
| bg3 | #323236 | #E6E6EB | hover fill, tags, disabled primary |
| btn | #2A2A2E | #F5F5F7 | bordered button fill |
| bline | #7C7C84 | #888892 | bordered button, field, checkbox, radio edges; quiet buttons on the selected row |
| line | #3A3A3F | #D6D6DC | dialog borders, separators |
| hair | #2E2E32 | #E9E9ED | row hairlines, toolbar and status bar edges |
| text | #ECECEF | #1D1D1F | names, main text |
| weak | #A6A6AE | #575761 | secondary text, quiet buttons, queued, tags |
| accent | #5AA9FF | #1A63C2 | Downloading, Retrying, primary buttons, focus, links |
| onaccent | #08182B | #FFFFFF | text on accent |
| paused | #E5B550 | #875A00 | Paused, disk full message |
| done | #5CC98A | #17773A | Done, clipboard found line |
| fail | #FF7B72 | #C4202B | Failed, errors |
| doneSoft / doneInk | #1D3727 / #74D89F | #E7F5EC / #0F5E28 | "Verified" chip |
| failSoft / failInk | #3F2422 / #FF9189 | #FDEDEC / #A01A24 | "Does not match" chip, danger button |
| accentSoft | #1D3249 | #E8F1FC | focus halo, filter match tint |
| sel | #233244 | #EDF3FC | selected row |
| hover | #26262A | #F6F6F8 | hovered row |
| track | #3A3A40 | #E1E1E7 | progress track |
| stripe | #55555C | #B9B9C1 | unknown size stripes |
| field | #161618 | #FFFFFF | text fields |

### Contrast (WCAG 2, computed with a script)

Text (needs 4.5:1); all pass.

| Text on background | Dark | Light |
|---|---|---|
| text on bg / sel / hover / bg2 | 14.12 / 11.05 / 12.79 / 12.96 | 16.83 / 15.09 / 15.59 / 15.46 |
| weak on bg / sel / hover / bg2 | 6.88 / 5.39 / 6.24 / 6.32 | 7.14 / 6.40 / 6.62 / 6.56 |
| accent on bg / sel / hover / bg2 | 6.78 / 5.31 / 6.14 / 6.23 | 5.82 / 5.22 / 5.39 / 5.35 |
| paused on bg / sel / hover / bg2 | 8.76 / 6.86 / 7.94 / 8.05 | 6.01 / 5.39 / 5.57 / 5.52 |
| done on bg / sel / hover / bg2 | 8.07 / 6.32 / 7.31 / 7.41 | 5.62 / 5.04 / 5.21 / 5.16 |
| fail on bg / sel / hover / bg2 | 6.60 / 5.17 / 5.98 / 6.06 | 5.85 / 5.25 / 5.42 / 5.37 |
| text on btn / bg3 / field | 12.12 / 10.83 / 15.33 | 15.46 / 13.53 / 16.83 |
| weak on btn / bg3 (tags, quiet hover) / field | 5.91 / 5.28 / 7.48 | 6.56 / 5.74 / 7.14 |
| onaccent on accent | 7.27 | 5.82 |
| doneInk on doneSoft | 7.41 | 7.04 |
| failInk on failSoft | 6.50 | 6.93 |
| text on accentSoft (filter tint) | 11.10 | 14.76 |

Non-text (needs 3:1); all pass.

| Edge or mark on background | Dark | Light |
|---|---|---|
| bline on bg / sel / hover / btn | 4.02 / 3.15 / 3.64 / 3.45 | 3.51 / 3.15 / 3.25 / 3.22 |
| accent (focus ring, fill) on bg / sel / track | 6.78 / 5.31 / 4.60 | 5.82 / 5.22 / 4.47 |
| state dots on sel (weak, paused, done, fail) | 5.39, 6.86, 6.32, 5.17 | 6.40, 5.39, 5.04, 5.25 |

The progress track itself is decorative (the fill against it passes).

## 21. What the mockup checks

A script over 16 screens, both themes and both sizes (64 views) measures, per row, the left x of the status dot, the name column, the
primary button and the "…" button, and the right edge of the size column and of the secondary button. Each has exactly one value in
every view (numbers in section 7). No button, status word, size line, menu item, Settings label, toolbar or status bar item overflows;
no dialog, menu, anchored modal, toolbar or status bar item leaves the window. 900 x 560 shows 6 full rows, 640 x 400 shows 4.

Not checked by the mockup: label widths in egui's real default fonts (slot widths and breakpoints must come from measured galleys at
run time), the Dock reopen and notification click paths, and VoiceOver output.
