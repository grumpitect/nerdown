# Nerdown

Rust desktop download manager (egui/eframe 0.38, reqwest blocking). Resumable downloads, clipboard links only when
the whole clipboard text is http(s) URLs separated by whitespace. Design: docs/design.md.

## Layout
- src/urls.rs: URL parsing and file names. src/engine.rs: resumable download worker. src/store.rs: saved settings and list.
- src/app.rs, src/main.rs: the window. src/icons.rs: the painter-drawn icon set (after SF Symbols). tests/resume.rs: engine tests against a local range server.
- src/inbox.rs, src/bin/nerdown-host.rs, extension/, scripts/install.sh: Chrome hand-off (inbox folder, single-instance lock,
  native messaging helper, extension). tests/handoff.rs drives the helper. Installed app: ~/Applications/Nerdown.app.
- Run: `cargo run`. Test: `cargo test`.

## Feature map
The map is docs/map.db, read and written only with `python3 ~/.claude/skills/feature-map/scripts/map.py` (the
feature-map skill explains it; define `map()` as a shell function and `export MAP_WHO=claude`).
Before changing anything, and before answering how something works, run `map deps <thing>` (or `find`).
Read decisions first. Update the map in the same piece of work when anything is added, changed, renamed or removed;
every write needs --why and MAP_WHO or --who. A side effect found late becomes a link with --late. Run
`map check` before reporting done. One map editor at a time.

## Git
Repo started 2026-12-15 on branch main. docs/map.db has a text diff (`.gitattributes` plus `git config diff.featuremap.textconv`,
set once per clone: `python3 ~/.claude/skills/feature-map/scripts/map.py dump --file`). Commit the map with the code it describes.

## Writing
No em dashes or en dashes in any text or code.
