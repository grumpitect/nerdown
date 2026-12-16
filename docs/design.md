# Nerdown UI/UX design spec

Scope: egui/eframe 0.38 desktop window over `engine::run` (src/engine.rs) and `parse_urls` (src/urls.rs).
Engine states used as-is: Queued, Downloading, Paused, Done, Failed(String). There is no Canceled state:
cancel removes the row.

## 1. Window

- Title "Nerdown". Default size 900 x 560, minimum 640 x 400. Size and position saved (eframe persistence).
- Layout, top to bottom:
  1. Toolbar (height 40): left "+ Add downloads"; right "Pause all", "Resume all", "Clear finished", then the settings icon.
  2. Download list (scroll area, fills the rest). Newest row at the top.
  3. Status bar (height 24): "3 downloading, 2 queued, 1 paused · 8.4 MB/s total". Empty list shows nothing here.
- One row can be selected (click, or Up/Down keys). Selection only drives keyboard shortcuts.

## 2. Add downloads dialog

Modal `egui::Modal`, width 560. Contents top to bottom:
- Heading "Add downloads".
- Multi-line text box, 6 rows tall, monospace 13, hint text "Paste or type links, one per line or separated by spaces".
- Status line under the box (small, 12).
- Row: "Paste from clipboard" button (left). Right: "Cancel", then primary button "Add N downloads".
- Folder line: "Saving to: ~/Downloads" (read only, changed in Settings).

Clipboard reading:
- When the dialog opens (and `read_clipboard_on_add` is on), read the clipboard once with arboard and run
  `parse_urls` on the whole text. Only if it returns links are they placed into the box. Otherwise the box stays
  empty and the clipboard text is never shown or inserted.
- "Paste from clipboard" does the same read on demand. It appends links to what is in the box, on new lines,
  skipping links already in the box.
- Partly valid clipboard text (links mixed with other words) counts as no links: `parse_urls` rejects the whole
  text, and nothing is inserted. No partial extraction.
- Status line cases (exact words in section 10, group "clipboard status"):
  - links found: "3 links found in clipboard" (singular "1 link found in clipboard")
  - nothing usable (empty, plain text, or mixed text): "Clipboard has no links"
  - read error: "Could not read the clipboard"

Editing and confirming:
- The box is a normal editable text field. Typing or Cmd+V into it is the owner's own action and is allowed.
- On every change, the box text is checked with `parse_urls` (same rule as the clipboard).
  - Valid: the primary button reads "Add 3 downloads" ("Add 1 download") and is enabled.
  - Empty: button reads "Add downloads", disabled.
  - Invalid: button disabled; error line in red: "Some text is not a link. Use only http or https links, separated by spaces or new lines."
    (Naming the bad token would need a new helper in urls.rs; optional builder work.)
- Duplicates: `parse_urls` already drops repeats inside the box. Links already in the download list (same URL,
  any state) are skipped on Add; if any were skipped, the main status bar shows for 5 s
  "2 links were already in your list and were skipped". If all were duplicates, the dialog stays open and shows
  "All these links are already in your list."
- Add creates one Queued row per new link in the current download folder, closes the dialog, and the queue starts
  up to the concurrency limit. File name: Content-Disposition, else URL, made unique with `unique_path`.
- Cancel or Esc closes without changes.

## 3. Download row

Height 56, padding 8 x 12, 1 px separator. Two lines plus actions on the right.
- Line 1: file name (body 14, strong, truncated in the middle with a tooltip of the full name), then state label.
- Line 2: progress bar (height 6, full width of the text column), then small text (monospace 12):
  "12.4 MB of 1.2 GB · 3.1 MB/s · 6 min left".
  - Size unknown: indeterminate bar (animated only while Downloading), text "12.4 MB · 3.1 MB/s".
  - Units decimal (kB, MB, GB, 1000 based), one decimal place. Speed smoothed over the last 3 s.
  - ETA: "45 s left", "6 min left", "1 h 12 min left"; hidden when speed is 0 or size unknown.
- State label and line 2 per state:
  - Queued: "Queued", bar grey, text "Waiting for a free slot".
  - Downloading: "Downloading", accent bar, full text.
  - Paused: "Paused", amber bar, "12.4 MB of 1.2 GB".
  - Done: "Done", green full bar, "1.2 GB".
  - Failed: "Failed", red bar at the reached fraction, the error text from Failed(String) (one line, tooltip for full).
- Actions (icon buttons 24 x 24, gap 4, only those listed are shown):
  - Queued: Pause, Cancel
  - Downloading: Pause, Cancel
  - Paused: Resume, Cancel
  - Failed: Retry, Cancel, Remove
  - Done: Open file, Show in folder, Remove
- Jobs (one each):
  - Pause: stop the worker, keep `name.part`, state Paused.
  - Resume: state Queued, continues from `name.part` with Range and If-Range when a slot is free.
  - Retry: the same job as Resume, shown on failed rows (same icon, label "Retry").
  - Cancel: asks first (popup), then stops the worker, deletes `name.part`, removes the row.
  - Remove: removes the row from the list only; the file on disk is kept. Done and Failed rows only.
    On a failed row, Remove keeps `name.part` too (only Cancel deletes it).
  - Open file: opens the finished file with the default app (`open` crate).
  - Show in folder: reveals the file in Finder or the file manager.
- Double-click a Done row: Open file. Right-click menu shows the same actions as words, same order.
- Cancel confirm popup: "Cancel this download?" / "The partly downloaded file will be deleted." Buttons
  "Delete partial file" (red) and "Keep" (default, Esc).

## 4. Empty state

Centered in the list area: icon-free heading "No downloads yet" (18), line "Copy a link, then press Cmd+N."
and a primary button "+ Add downloads" (same control as the toolbar one, same job).

## 5. Failures, resume and restart

- Network or server errors: the engine retries itself 3 times (after 5 s, 15 s, 45 s) before Failed. While
  waiting the row shows state "Downloading" and text "Connection lost. Trying again in 12 s (2 of 3)".
- Retry and Resume always continue from the bytes in `name.part`.
- Server ignores Range, or If-Range shows the file changed: the download restarts from 0 and the row shows for
  the rest of that attempt "Server could not resume. Started again from the beginning."
- App restart: the list is saved on every state change and on quit. On launch, rows that were Downloading or
  Queued become Queued and start again if `resume_on_start` is on (default), else Paused. Paused, Failed and Done
  rows keep their state. A row whose `name.part` is missing on launch restarts from 0 with the same note as above.
- Missing final file on a Done row: Open file and Show in folder show error "File not found. It may have been moved or deleted."

## 6. Global actions (toolbar, text buttons, no icons)

- "Pause all": pauses every Downloading and Queued row. Disabled when none.
- "Resume all": Paused and Failed rows become Queued. Disabled when none.
- "Clear finished": removes every Done row from the list, files kept. No confirm. Disabled when none.
These are separate jobs from the row actions (they act on many rows), so they get no icons and are not twins.

## 7. Settings dialog

Modal, width 480, opened by the settings icon or Cmd+,. Changes apply at once and save.
- Download folder: path text (read only) and button "Choose folder…" (native picker; needs the `rfd` crate).
  Default: the system Downloads folder (`dirs::download_dir`). New downloads only; existing rows keep their folder.
- "Downloads at the same time": slider 1 to 8, default 3. Lowering it never stops running downloads; it applies
  as they finish.
- "Read links from the clipboard when adding downloads": checkbox, default on.
- "Resume unfinished downloads when Nerdown starts": checkbox, default on.
- "Theme": System, Light, Dark (radio), default System.
- Button "Done" closes.

## 8. Keyboard shortcuts (Ctrl on Windows and Linux)

- Cmd+N: Add downloads. Cmd+,: Settings. Esc: close dialog or popup.
- Cmd+Enter in the Add dialog: Add (when enabled).
- Space: pause or resume the selected row. Cmd+O: open the selected Done file. Cmd+Shift+R: show in folder.
- Backspace or Delete: Remove the selected row (Done or Failed only; never Cancel).
- Cmd+Shift+P: Pause all. Cmd+Shift+U: Resume all.
- Up/Down: move selection. Tab and Shift+Tab move focus through controls.
Shortcuts are listed in each tooltip, for example "Pause (Space)".

## 9. Look

- Theme: egui `Visuals::dark()` and `Visuals::light()`, chosen by the theme setting; System follows the OS.
- Colors (dark / light):
  - accent (Downloading, primary button): #5AA9FF / #1F6FD1
  - paused: #E5B550 / #9A6700
  - done: #5CC98A / #1A7F37
  - failed and errors: #FF7B72 / #CF222E
  - queued bar and secondary text: egui weak text color
- Spacing: base unit 4. item_spacing 8 x 6, window margin 12, button padding 8 x 4, dialog margin 16.
- Type: heading 18, body 14, small 12, monospace 13 for links and 12 for numbers (stops jitter as they change).
- Corners 4. Progress bar 6 high, rounded. No animation except the indeterminate bar.

## 10. Accessibility

- eframe AccessKit on (default feature). Every icon button's accessible name equals its tooltip words.
- State is never shown by color alone: the state label is always text.
- Contrast at least 4.5:1 for text in both themes (colors above chosen for that; builder checks).
- Visible focus ring on all controls, full keyboard use, Enter activates the focused button.
- Respect egui zoom (Cmd+= and Cmd+-), layout must not clip at 150 percent.
- Errors are text in the row or dialog, never only a sound or color.

## 11. Exact words

Group "toolbar": "+ Add downloads" | "Pause all" | "Resume all" | "Clear finished" | settings tooltip "Settings (Cmd+,)"
| tooltips "Add downloads (Cmd+N)", "Pause every active download (Cmd+Shift+P)",
"Resume every paused or failed download (Cmd+Shift+U)", "Remove finished downloads from the list. Files stay on disk."

Group "add dialog": "Add downloads" | "Paste or type links, one per line or separated by spaces" | "Paste from clipboard"
| tooltip "Add links from the clipboard" | "Cancel" | "Add downloads" | "Add 1 download" | "Add {n} downloads"
| "Saving to: {folder}" | "Some text is not a link. Use only http or https links, separated by spaces or new lines."
| "All these links are already in your list."

Group "clipboard status": "1 link found in clipboard" | "{n} links found in clipboard" | "Clipboard has no links"
| "Could not read the clipboard"

Group "row state": "Queued" | "Downloading" | "Paused" | "Done" | "Failed" | "Waiting for a free slot"
| "{done} of {total} · {speed} · {eta}" | "{n} s left" | "{n} min left" | "{h} h {m} min left"
| "Connection lost. Trying again in {n} s ({k} of 5)" | "Server could not resume. Started again from the beginning."

Group "row actions" (tooltips, also accessible names): "Pause (Space)" | "Resume (Space)" | "Retry from where it stopped"
| "Cancel and delete the partial file" | "Remove from list. The file stays on disk." | "Open file (Cmd+O)"
| "Show in folder (Cmd+Shift+R)". Right-click menu words: "Pause", "Resume", "Retry", "Cancel", "Remove from list",
"Open file", "Show in folder".

Group "cancel confirm": "Cancel this download?" | "The partly downloaded file will be deleted." | "Delete partial file" | "Keep"

Group "messages": "{n} links were already in your list and were skipped" | "1 link was already in your list and was skipped"
| "File not found. It may have been moved or deleted." | "Could not open the folder." | "Could not create the download folder."
| "Not enough disk space." | "The server refused the download (HTTP {code})."

Group "empty state": "No downloads yet" | "Copy a link, then press Cmd+N."

Group "status bar": "{a} downloading, {q} queued, {p} paused · {speed} total"

Group "settings": "Settings" | "Download folder" | "Choose folder…" | "Downloads at the same time"
| "Read links from the clipboard when adding downloads" | "Resume unfinished downloads when Nerdown starts"
| "Theme" | "System" | "Light" | "Dark" | "Done"

## Map notes

Map run first (read only): `map find download` found features engine, store, ui (0 items), urls; `map deps engine::run`
shows sends GET download url, state-writes and state-clears on part file; `map symbols` found no icons. So every
screen, control, words type and icon below is new. The coordinator adds them; this spec made no map writes.

Screens (kind screen, feature ui): main window | Add downloads dialog | Settings dialog | Cancel confirm popup.

Controls (kind control, one press each, sits-on screen):
- add downloads button: opens Add downloads dialog (main window toolbar and empty state; twin pair)
- paste from clipboard button: reads clipboard, appends valid links to the box (Add dialog)
- add confirm button: creates Queued rows (state-writes downloads list) (Add dialog)
- add cancel button: closes Add dialog, no change
- row pause: stops worker, keeps part file, state Paused
- row resume: state Queued, continues from part file
- row retry: same-job and twin of row resume (Failed rows only)
- row cancel: opens Cancel confirm popup
- cancel confirm delete: stops worker, state-clears part file, removes row
- cancel confirm keep: closes popup
- row remove: removes Done or Failed row from list, keeps files
- row open file: opens finished file
- row show in folder: reveals finished file
- pause all: pauses all Downloading and Queued rows (not a twin of row pause)
- resume all: queues all Paused and Failed rows (not a twin of row resume)
- clear finished: removes all Done rows
- settings button: opens Settings dialog
- choose folder button: writes download_dir
- concurrency slider: writes max_concurrent
- clipboard on add checkbox: writes read_clipboard_on_add
- resume on start checkbox: writes resume_on_start
- theme choice: writes theme
- settings done button: closes Settings dialog

Saved keys (kind key, feature store):
- downloads list: JSON of Item records in the app data dir; written on each state change and quit
- download_dir: path, default system Downloads
- max_concurrent: 1 to 8, default 3
- read_clipboard_on_add: bool, default true; guards the clipboard read on dialog open
- resume_on_start: bool, default true
- theme: system, light or dark, default system
- window size and position: eframe persistence
- part file: already in map (engine)

Words types (kind words, words-shown-on as listed): toolbar words (main window) | add dialog words (Add dialog)
| clipboard status words (Add dialog) | row state words (main window) | row action words (main window)
| cancel confirm words (Cancel confirm popup) | messages words (main window, Add dialog) | empty state words
(main window) | status bar words (main window) | settings words (Settings dialog).

Icons (kind symbol, drawn-on main window; builder confirms each glyph renders in egui default fonts, else uses
the text label from the right-click menu words):
- "+" : add downloads (toolbar and empty state, twins)
- "⏸" : pause one download
- "▶" : resume one download from the part file (row resume and row retry, same job)
- "✖" : cancel one download and delete its part file
- "🗑" : remove one row from the list, files kept
- "📄" : open the finished file
- "📂" : show the finished file in its folder
- "⚙" : open Settings
Global actions have no icons, so no icon has two jobs.

Rule to record (kind rule, feature urls): clipboard text is used only when `parse_urls` accepts the whole text;
otherwise nothing is inserted. Guards: paste from clipboard button and the clipboard read on dialog open.

## Build notes: where the first build differs from this spec

- Row actions are text buttons ("Pause", "Resume", "Retry", "Cancel", "Remove", "Open", "Show in folder"), not icons,
  because egui's default fonts do not carry the emoji glyphs. Tooltips match section 11.
- No right-click menu yet. Long names are not middle-truncated yet. Speed is the engine's 0.5 s window, not smoothed over 3 s.
- Not built: dark and light accent checks against 4.5:1, window position saving beyond eframe defaults, "Not enough disk space" message.
- The part file is named `name.ID.part`, so it is unique per download.
- Engine retries network failures 3 times (5, 15, 45 s). A stalled connection fails after 30 s without data.

## Restart recovery, retry, startup, Chrome hand-off (added 2026-12-14)

Decisions:
- Crash safety: the list is saved at once when a download is added, changes state or learns its name or validators (not only
  once a second). state.json is synced before the rename and is private to the user (0600) because it can hold cookies. The
  part file is synced every 5 s and when the body ends. After a kill, the part file length is the truth and the next start
  asks the server for `Range: bytes=N-` with If-Range. Checked by killing the real app mid-download and comparing the bytes.
- Retry: a network failure is retried 5 times inside one run (5, 15, 45, 120, 300 s). After that the row is Failed with a Retry
  button, and Retry resumes from the part file. On the next start, a row that failed for a network reason is queued again
  once; a row the server refused (404, 403) stays Failed until the user retries it.
- Startup: about 170 ms to the first frame on a warm start, measured with `NERDOWN_TIMING=1` on a release build. Almost all of
  it is inside the window toolkit and macOS before our code runs (wgpu and the glow renderer measured the same warm; glow kept
  for its simpler start). Nothing slow runs before the first frame: no clipboard read, no network, a small json load.
  Accessibility and system fonts stay on (VoiceOver, and non-Latin file names).
- Chrome hand-off: a Chrome extension (fixed id, see extension/manifest.json) watches downloads. For a web link it asks the
  helper `nerdown-host` through native messaging; only after the helper says ok does it cancel Chrome's own download. If the
  app or helper is missing, Chrome downloads the file itself. The extension forwards the link, referrer, cookies for that
  link and the user agent, so downloads behind a login work. blob:, data:, file: links and downloads started by another
  extension are left to Chrome. A download started by a POST cannot be repeated by the app and will show as Failed.
- The helper never opens a window. It writes a job file into the inbox folder, and if the single-instance lock is free it
  starts the app through macOS `open` (not as a child, so it outlives Chrome's helper). The app holds the lock from its first
  line and reads the inbox at start and four times a second. A second copy of the app exits at once.
- Cookies are kept only while the download is unfinished and are dropped when it is Done.
- Install: `scripts/install.sh` builds and installs ~/Applications/Nerdown.app and writes the Chrome helper manifest. Once,
  by hand: chrome://extensions, Developer mode, Load unpacked, pick the chrome-extension folder inside the app. `--uninstall`
  removes both. `NERDOWN_HOME` points the app and helper at another data folder (tests).

Not done: a toolbar toggle exists (click the extension icon to turn hand-off off) but there is no minimum file size filter;
Firefox, Safari and other Chromium browsers are not registered (only Google Chrome).

## QA fixes (2026-12-14)

- Row layout: each row has one fixed width and height, a text column of fixed width and a right aligned button column. A long
  name is cut with "..." (full name and link in the hover tip). Never lay a click area over a row: it swallows the clicks of
  the buttons in it (this was the "cannot pause or cancel" bug). Row selection reads the pointer instead.
- Background work: the inbox, the scheduler and saving run on a 200 ms thread, not in the draw loop, because macOS stops
  drawing a window that is hidden behind others.
- Retry: a lost connection puts the row back to Queued with a retry time (status "Retrying"), so it does not hold one of the
  download slots while it waits. 5xx, 429 and 408 count as temporary. A manual Resume or Retry starts the count over.
- A resume without ETag or Last-Modified is checked by the total size: a different total starts the file again.
- File names: cut by UTF-16 units (macOS counts those), extension kept. Failures show plain words, raw text in the hover tip.
- Secondary text uses its own grey (over 4.5:1 in both themes). The status bar counts failed rows and says "N finished" when
  nothing is active. The Add dialog ignores a click on its backdrop (Escape or Cancel closes it). Show in folder selects the file.
- Known limits: Arabic and other joined scripts show without letter joining (egui has no shaping). Keyboard shortcuts on a
  selected row were not exercised by the UI driver (it cannot move the pointer), the code path is small.

## Option A v3, phase 1 slice A (2026-12-15)

The window follows docs/mockups/option-a-spec.md (sections 2 to 15, 18, 19). Where this build differs, on purpose:
- Settings is still a modal with a Done button. The spec's own window needs a native viewport that has not been checked on
  macOS yet; the spec allows the modal as the fallback.
- The window code lives in the library (`nerdown::app`) so tests can run it. `App::with` takes an explicit state path and an
  `Env` (clipboard, open, reveal, folder picker, worker and inbox switches). `Env::test` is empty and inert, so no test reads
  the real clipboard or opens a file.
- What a row says is in `view.rs` (pure, unit tested). Layout is in `app.rs` (`Grid`), one set of x positions per list width.
- Tests: `tests/ui.rs` runs the whole window with egui_kittest and finds controls by accessible name (`Pause NAME`,
  `Cancel NAME`, `More actions for NAME`, one summary label per row). Test fonts lack symbols such as the command sign, so the
  harness allows missing glyphs; the real app draws them from system fonts (checked by screenshot).
- Painted text has no accessibility node of its own, so rows, the status bar and dialogs add nodes by hand (`name_node`).

## Phase 1 slice B: menu bar and quitting (2026-12-15)
- Native menu through `muda` (src/menu.rs): Nerdown, File, View, Download, Window. No Edit menu and no key equivalents for
  Space, Backspace or the arrows: a menu key equivalent is swallowed before the text field sees it.
- Cmd+Q and the red close button ask "Quit Nerdown?" when downloads are active; otherwise they quit at once. The spec's
  "close hides the window" is not built: a hidden window cannot be reopened from the Dock until an objc2 reopen hook is
  proven, which is worse than quit-and-resume.
- Checked in an isolated bundle: menu titles appear, Quit asks, Quit saves the list and exits.

## Phase 2: safety (2026-12-15)
- Finished files get `com.apple.quarantine` and `kMDItemWhereFroms` (xattr), so Gatekeeper treats them like browser downloads.
- Names lose invisible tricks (bidi overrides, zero width space, BOM); Persian ZWNJ and ZWJ stay. Installers and apps get a grey tag.
- Disk space: below the file size plus 64 MB the download pauses (not fails) and the row says how much to free.
- Keep-awake uses `caffeinate -i -w <our pid>` while something downloads (setting, default on); status bar shows it.
- Notifications need the installed bundle (no-op in `cargo run`); rows already done at launch stay quiet. Dock badge = active count.

## Phase 3: speed and recovery (2026-12-15)
- Multi connection: when the server sends `Accept-Ranges: bytes` and the file is at least 512 KB, the file is cut into pieces
  (at least 256 KB, about 4 per connection). Up to N connections (Settings, 1 to 16, default 8) take pieces and write at their own
  offset of one preallocated `.part` file. Each piece's position is saved with the item (`segments`), so a crash or `kill -9`
  resumes every piece where it stopped. A saved position is never ahead of the bytes in the file after a process kill
  (the OS keeps written pages); after power loss the file is synced every 5 seconds. A wrong sized part file resets the pieces;
  a server that answers 200 to a range request means the file changed, so the pieces and part file are dropped and it starts over.
- One global speed limit (Settings, MB/s, 0 = none) shared by every connection; the status bar says "Limited to N MB/s". There is
  no per row limit.
- Expired link (401, 403, 410): the row menu offers "New Link…", which keeps the part file and lets the engine revalidate.
- Verify Checksum…: SHA-256, SHA-1 or MD5, chosen from the pasted length; a match is remembered and shown as "Verified" on the row.
- Settings scrolls when the window is short; Done stays visible. A contrast test pins readable text and control edges in both themes.

## Missing files and the Dock progress icon (2026-12-15)
- A finished row whose file is gone says "Missing", offers Redownload (start again) and Remove; checked every 2 s.
- Dock icon: the monogram's bar is a track (x 280, y 740, 464 x 88 on the 1024 grid) with a fill drawn in code. Progress is
  bytes done over bytes total for the batch (everything active since the Dock was last idle), so it never steps back when one
  finishes. Amber while downloading, dim full amber when sizes are unknown, grey when paused or only retrying, red when a
  batch ended with a failure (until the window is focused) and full red for a full disk, green for 3 s when the batch ends,
  an empty track when idle. The bundled icon shows the empty track so it never implies a download.

## Settings, macOS style

Settings stays a modal over the window (a separate OS window was tried and rejected: egui does not expose a second window to screen readers). It is a grouped form in the System Settings manner: small caps captions (Downloads, Speed, Behaviour, Appearance), rounded boxes with rows at least 36 pt tall and hairlines between them, the label on the left and the control on the right. Numbers use a stepper (minus, value, plus, 30 pt buttons), the speed limit and theme use a segmented control, the rest stay checkboxes. Changes apply at once; Done or Esc closes it. The filter field has a drawn magnifier and a soft focus ring. Return in the Cancel and Redownload confirmations takes the safe choice, never the delete. The designer's smaller 22 pt controls, 13 pt type, red-free menus and 300 pt alerts were not adopted: the approved option A grid (30 pt controls, 14 pt type, Cancel last in red) wins.

## Closer to Apple's sizes

Owner call, December 15 2026: move toward macOS sizes. This supersedes the 30 pt control, 14 pt type and 76 pt row figures in option-a-spec.md. Body and button text 13, secondary text 11, dialog titles 15, row buttons and dialog buttons 24 tall (stepper 22), toolbar buttons, filter and settings button 28, list rows 64, button padding 14 by 3 (8 in rows so "Redownload" fits 92 wide). The segmented control is 24 tall. The font is still egui's default, and dialogs are still modals rather than real sheets (egui cannot make sheets).

## Redownload, finished (December 15 2026)

A Missing row carries Redownload and Remove, laid out exactly like every other row (primary column, secondary column); the Offline row carries Open and Remove. (A one-button version was tried and rejected by the owner.) A redownload whose link has died (401, 403, 410) shows New Link… as its one button instead of Retry. A file saved under another name because the name was taken says "Saved as name (1).ext" on its row (a persisted `renamed` flag set by the engine when it finishes). Download > Redownload Missing Files: one missing file starts at once, several ask first, none says "No files are missing." Row menu items fill with the selection colour on hover.

## Alignment pass (December 15 2026)

Found by a read-only audit and fixed: the single Redownload button uses the same 92 wide primary column as Pause and Resume; the "..." buttons are three drawn dots (the font's ellipsis sits on the baseline); the filter, New Link and Verify fields centre their text; the window buttons are moved onto the toolbar's centre line (platform::center_window_buttons, grows the title bar strip to 52); New Link and Verify buttons are right aligned with the primary last, in the accent colour with no ring; the Add box has no dead band and its status line keeps its place; the speed limit control stays pinned right when its number appears; stepper numbers have a fixed cell; Settings captions align with the row labels. Known and left: the narrow-row symbols (x and the arrow) still come from fonts that sit slightly off the line, the clear-filter x sits outside the field, dialog spacings differ by a few points, and dialog buttons have no minimum width.

## Alignment pass, leftovers (December 15 2026)

A lone button on a row (Redownload, Open on an offline drive) lays out exactly like every other primary button: same column, width and height as Pause and Resume (owner call, after centring it was tried and rejected). Narrow-row icons (x, arrow) and the clear-filter x are drawn lines, and the x sits inside the field. Dialog titles are followed by a 16 pt gap and button rows by 20 pt in every dialog; push buttons are at least 80 wide (interact_size.x); "Saving to:" and its link are 4 apart.

## Renamed to Nerdown (2026-12-15)

The app was called nerdload. The owner chose Nerdown (nerd + download, like Nerdative) so it matches the other Nerd apps.
Display text says "Nerdown"; ids, paths and the crate use lowercase `nerdown`. Bundle id `dev.nerdown.app`, Chrome helper
`dev.nerdown.host` (the extension id is unchanged because its manifest carries a fixed key), env vars `NERDOWN_*`, data folder
`~/Library/Application Support/nerdown`. On first start the old `nerdload` data folder is moved over if the new one is absent
(`store::migrate_old_name`), and `scripts/install.sh` removes the old bundle and old helper manifest. macOS treats the new
bundle id as a new app, so notification permission is asked again and a Dock pin must be re-added.

## Icon strip rows (2026-12-15)

The owner chose direction A from docs/mockups/row-buttons-a.html (b and c are kept as the alternatives).

- Every row action is a 28 point icon button in one of three slots, 6 points apart, ending 20 points from the right edge:
  primary (bordered square), secondary (borderless) and More. The slots are the same on every row and at every width, so
  there is no narrow icon variant any more. Row text buttons are gone.
- Glyphs are drawn by `src/icons.rs` on a 16 point grid after SF Symbols: pause.fill, play.fill, arrow.clockwise,
  arrow.up.forward.app (Open), arrow.down.circle (Redownload), link.badge.plus (New Link), xmark.circle (Cancel), trash
  (Delete), magnifyingglass.circle (Show in Finder), minus.circle (Remove), ellipsis. Tooltips carry the words, and
  Redownload and New Link start with their name so a lone glyph names itself.
- Hover fills bg3, press fills line, keyboard focus draws a 2 point accent ring at half strength, Cancel and Delete turn
  red on a soft red fill under the pointer or focus, disabled icons dim to 40 percent.
- Status is the dot alone (filled for running states, a ring for queued, colour per state). Its word shows as a hover tip
  and stays in the row's accessible summary, so colour is never the only carrier for a screen reader.
- Toolbar: Add Downloads is a 32 by 28 accent button with a plus, Pause All and Resume All are bordered icon buttons
  (pause.circle, play.circle), Clear stays a word as in Safari's Downloads, and Settings is the gear (gearshape) that
  macOS itself uses instead of the old sliders glyph. The toolbar no longer collapses into a menu at 640: it fits.
- The empty state keeps its text button "Add Downloads…".

## Extension icon (2026-12-15)

The Chrome extension uses the app's monogram icon: `extension/icons/icon-16|32|48|128.png`, scaled from `assets/icon-256.png`,
listed under `icons` and `action.default_icon` in the manifest. Re-scale them if the app icon changes.

## Dock bounce and the download bubble (2026-12-15)

- Every download the Chrome extension hands over bounces the Dock icon once (`platform::bounce_dock`, an informational
  attention request that macOS ignores while the app is active). It is queued to the main thread and never waited for,
  because the inbox is read on the pump thread while the app lock is held. Downloads added in the window do not bounce.
- Chrome opens its download bubble the moment a download starts, before the extension can cancel it, and a cancelled
  and erased download left an empty bubble under the toolbar button until the user clicked away. While the extension is
  on it now switches Chrome's download pop-up off (`downloads.ui` permission, `chrome.downloads.setUiOptions`). A
  download that the app does not take (app missing, a blob or data link) turns the pop-up back on until that download
  ends and shows a "Kept in Chrome" notification, so it never goes unseen.

## One download, not two (2026-12-15)

A small file (a 350 KB PDF) finished in Chrome before the app had answered, so cancelling did nothing and the same file
was saved by Chrome and again by Nerdown as "name (1).ext". The extension now pauses Chrome's own copy the moment it is
created, asks the app, and on success cancels it, deletes the file if it already finished, and erases the entry. If the
app does not take the link, the download is resumed and stays in Chrome.

## Spacing pass on dialogs (2026-12-16)

Text boxes get 10 points of side room (the add box also 10 above and below), so text never touches an edge. Every push
button is at least 80 wide (egui only applied the minimum height, so Cancel was 66), stepper buttons are 36 wide, and
segmented options at least 56. The add dialog's link box is 156 high so its bottom border is no longer cut off.
