# Agent instructions

Rust + GPUI rebuild of nanoMIDIPlayer for Windows, Linux and macOS.

- [BUILD.md](BUILD.md): building, code structure, platforms, releases.
- [DESIGN.md](DESIGN.md): design language, tokens, components, icons. Read it before changing the UI.
- `README.md` is only for users: what the app does. No build or code details there.
- Everything in the app and the docs is in English, in plain words.

## Building: never on a PC, always on GitHub
- Never run `cargo build`, `cargo check`, `cargo clippy`, `cargo test` or `cargo run` on the user's PCs. GitHub Actions does it.
- Every push to `main` starts `.github/workflows/check.yml`: it compiles the app and runs the unit tests on Windows. Changes to `.md` files only do not start it.
- To get an `.exe` to try out: `gh workflow run check.yml`, and when it is done `gh run download <run id> -n nanoMIDIPlayer-test`.
- Test only the minimum. One run per change is enough.
- Linux and macOS are only built for a release (`.github/workflows/release.yml`, see [BUILD.md](BUILD.md#releases)).
- `rust-lld` is configured as the linker in `.cargo/config.toml`. Don't remove it.

## Working on two PCs
- Work directly on `main`, without other branches.
- Pull before you start, push when you are done, so both PCs have the same state.
- PC0373 is the normal place for this project. It is small (4 threads, 8 GB of memory), so heavy work goes to PC0372.
