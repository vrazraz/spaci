# Spaci

**Interactive sunburst visualizer for Windows disk space.** Written in Rust
with `egui` + `glow`. Single portable `.exe` (~4 MB), zero install.

Scan a drive or folder and see exactly what's eating your space — every segment
is clickable, zoomable, and removable.

## Highlights

- **Sunburst diagram** up to 10 nested rings, progressively thinning by 5% per
  level. Auto-colored via path hashing, free disk space rendered as a separate
  segment at root level.
- **Fast scanner** via parallel `FindFirstFileW` with `rayon`. Files smaller
  than 4 KB are aggregated per-directory on scan to save memory.
- **Flat arena storage** — interned names, `FsTree` with 16-byte file entries
  and 32-byte dir entries. Typical working set ~80 MB for 2 M-entry disks.
- **Search (Ctrl+F)** with DFS over the interned tree, ASCII-fast case-insensitive
  substring matching.
- **Filters** by file category (video / audio / image / document / code /
  archive / executable / other) and minimum size. Non-matching files dim
  instead of disappearing.
- **Context menu** (right click): open in Explorer, copy path, move to Recycle
  Bin (incremental tree update — no full rescan).
- **Drag & drop** any folder onto the window to scan it.
- **Themes**: light / dark / system.
- **i18n**: Russian and English (auto-detected).

## Build

```bash
cargo build --release
```

Binary: `target/release/spaci.exe`.

Optional heap profiling:

```bash
cargo build --release --features dhat-profile
./target/release/spaci.exe   # writes dhat-heap.json on exit
```

Open the output in [dhat viewer](https://nnethercote.github.io/dh_view/dh_view.html).

## Run

Just double-click `spaci.exe`. No installation. No registry writes. Configuration
is ephemeral (session-only for now; persistence is on the roadmap).

### Admin rights

For full access to protected system paths (`Program Files`, `Windows`, etc.),
run as administrator. The scanner silently skips inaccessible entries otherwise.

## Tests

```bash
cargo test
```

39 unit + integration tests cover the flat tree, name arena, filters, search
matcher, and a real temp-directory scan.

## Project layout

```
src/
├── main.rs            # entry point, mimalloc allocator, dhat gate
├── disks.rs           # Windows fixed-drive enumeration
├── i18n.rs            # RU/EN strings, size & count formatters
├── ops/file_ops.rs    # open-in-Explorer, move-to-trash
├── scan/
│   ├── names.rs       # string interner (NameArena)
│   ├── tree.rs        # FsTree / FlatDir / FlatFile / NodePath
│   └── walker.rs      # FindFirstFileW + rayon + flatten
├── theme.rs           # palette and theme mode
└── ui/
    ├── app.rs         # SpaciApp (toolbar, panels, state)
    └── sunburst.rs    # mesh-baked sunburst with hit-testing
```

## Roadmap

See [prd.md](prd.md) for the full spec. Major items still pending:

- NTFS MFT reader (10–100× scan speedup on NTFS).
- Admin privilege prompt with restart.
- Settings persistence (theme, last scan, window size).
- Code-signing for SmartScreen (see [docs/signing.md](docs/signing.md)).
- Module split of `app.rs` into `toolbar`, `breadcrumbs`, `disks_panel`, etc.

## License

[MIT](LICENSE).
