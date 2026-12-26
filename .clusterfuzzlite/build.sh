#!/bin/bash -eu
cargo fuzz build --release
cp fuzz/target/x86_64-unknown-linux-gnu/release/events "$OUT/"
