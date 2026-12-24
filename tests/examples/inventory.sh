#!/bin/sh
# A safe static example. Run from the repository root.
uname --kernel-name
stat -c '%s %n' Cargo.toml
find ./src -type f -name '*.rs' | wc --lines
