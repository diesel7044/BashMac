# Verification

Run on macOS in a clean checkout:

```sh
cargo metadata --format-version 1 --no-deps --offline
cargo test --locked --offline
cargo build --locked --offline --release
tmp/target/release/bashmac verify -- sh ./tests/examples/inventory.sh
tmp/target/release/bashmac run -- sh ./tests/examples/inventory.sh
```

Automated native tests compare translations with the actual Apple executables, verify a scoped Spotlight search and an unindexed filesystem walk, exercise quoted arguments, nested scripts, pipelines and exit codes, and check that an invalid late line prevents earlier actions. The negative suite covers unknown flags/commands, ambiguous shell grammar, recursion/deletion requests, symlink targets, and absence of an explicit Trash root. Tests also check that a missing purgeable-aware measurement is not presented as zero or as a raw free-block substitute.

The normal suite does not put files in your Trash. To separately exercise the **real native Trash** on one generated fixture:

```sh
cargo test --locked --offline --test contract real_native_trash_on_one_disposable_file -- --ignored --nocapture
```

This test creates an independent hard-link insurance copy of its own fixture. When readable by the calling process, it verifies the exact known Trash entry's bytes and restores it. It does not enumerate or empty the Trash. An unavailable native Trash action is an error, not a reason to permanently delete anything.

The app itself (switch, delete, SSH, agents) has its own checks: see
[How it works](HOW-IT-WORKS.md#build-and-check).

After an installation: `bash tests/live-check.sh` and
`/usr/bin/python3 -I tests/santa-live.py`. Both only look; the "forbidden" lines of the second
print help or a version if a rule ever fails.

The Intel half on an Apple silicon Mac: `lipo -thin x86_64` the program in a copy of the app, sign
the copy ad hoc and give it to the two checks of the whole app; macOS runs it under Rosetta.
