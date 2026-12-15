<p align="center"><img src="docs/nerdown-icon.png" width="128" alt="Nerdown icon"></p>

# Nerdown

**A fast, resumable download manager for your Mac, with Chrome hand-off.**

Nerdown is a small, free, open-source macOS app written in Rust. Paste links (or let Chrome hand them over), and it
downloads them in several connections at once, keeps going after a crash or a restart, and tells you plainly when a
file has gone missing so you can download it again with one click.

<p align="center"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/window-dark.png">
  <img src="docs/window-light.png" width="700" alt="Nerdown's window with a download running, a missing file, a paused and a failed download">
</picture></p>

## Features

- **Resumes anything.** Pause, quit, crash or lose power: partial downloads continue from where they stopped, from
  the pieces saved on disk. Failed downloads can be retried, and a dead link can be replaced with a fresh one.
- **Several connections per download** (1 to 16, 8 by default), with one speed limit shared by everything.
- **Starts fast.** The window is up almost at once, even with a long list.
- **Chrome hand-off.** With the small extension installed, downloads Chrome starts are sent to Nerdown, even when
  the app is closed (it starts itself), with the browser's cookies and referrer so signed-in links work. Each one bounces the Dock icon once, so you see it
  arrived.
- **Clipboard links, carefully.** The Add dialog fills itself from the clipboard only when the whole text is http or
  https links separated by spaces or line breaks. Anything else is ignored.
- **Missing files are noticed.** If a finished file is deleted, moved, or its drive is unplugged, the row says so
  and offers **Redownload**, and Download > Redownload Missing Files handles several at once.
- **Checksums.** Paste a SHA-256, SHA-1 or MD5 value to verify a finished file. A redownloaded file is checked again
  automatically.
- **Careful with your Mac.** Files get the macOS quarantine flag and a "where from" record. Installers (`.dmg`,
  `.pkg`) carry a small tag. It pauses instead of failing when the disk is full, and can keep the Mac awake while
  downloading.
- **Dock progress.** The Dock icon fills with real progress, turns amber, grey or red when something needs you, and
  green when everything is done. A badge counts what is active, and a notification tells you when downloads finish.
- **Light and dark**, following the system or set by you. Keyboard friendly and readable by screen readers.

## Install

You need a Mac and [Rust](https://rustup.rs).

```sh
git clone https://github.com/grumpitect/nerdown.git
cd nerdown
scripts/install.sh
```

That builds a release, puts **Nerdown.app** in `~/Applications`, and registers the Chrome helper. Open the app from
there.

To send Chrome downloads to it, once:

1. Open `chrome://extensions` and turn on **Developer mode**.
2. Click **Load unpacked** and pick `~/Applications/Nerdown.app/Contents/Resources/chrome-extension`.

To remove everything the installer added (your downloads and list stay): `scripts/install.sh --uninstall`.

To run it without installing: `cargo run --release`.

## Use

- **Add:** the blue **+** button or ⌘N. Paste links, one per line.
- **Pause or resume** a row with its icon button, or select it and press Space. The pause and play buttons in the
  toolbar act on the rows the filter is showing. Hover any icon for its name; hover a row's coloured dot for its status.
- **More:** the **…** button or a right click gives Copy Link, Copy File Path, New Link…, Verify Checksum… and
  Remove from List.
- **Filter:** ⌘F. It also understands words like `missing` and `failed`.
- **Settings:** ⌘, for the download folder, downloads at once, connections, the speed limit, notifications, keeping
  the Mac awake, and the theme.

| Key | Does |
|---|---|
| ⌘N | Add downloads |
| ⌘F | Filter |
| ⌘, | Settings |
| Space | Pause or resume the selected row |
| ⌘O | Open the finished file |
| ⇧⌘R | Show in Finder |
| ⌫ | Remove the selected finished or failed row |

Your list and settings live in `~/Library/Application Support/nerdown`. Quitting asks first when something is
downloading, and pauses it so it resumes next time.

## How it works

- `src/engine.rs` is the download worker: pieces of the file are fetched in parallel with range requests and written
  in place into one part file, and the piece map is saved so a crash loses nothing.
- `src/app.rs` and `src/view.rs` are the window (egui, with the macOS menu bar through `muda`); `view.rs` decides
  what each row says and offers, and is tested on its own.
- `src/store.rs` saves settings and the list. `src/urls.rs` parses links and names files.
- `src/inbox.rs`, `src/bin/nerdown-host.rs` and `extension/` are the Chrome hand-off: the extension talks to a
  native helper, which queues a job in a folder the app reads (and starts the app if it is closed).
- `src/platform.rs`, `src/dock.rs`, `src/safety.rs` and `src/verify.rs` are the Mac details: notifications, the
  Dock icon and badge, quarantine flags, and checksums.
- `docs/design.md` explains the design decisions, and `docs/map.db` is a feature map of the code (see
  `CLAUDE.md`).

## Develop

```sh
cargo run          # run the app
cargo test         # about 80 tests: unit, engine against a local range server, and the window driven by kittest
```

The engine tests download from a small local server, including a real `kill -9` in the middle of a download. The
window tests drive the real interface and check what each control does, in both themes.

## License

[MIT](LICENSE)
