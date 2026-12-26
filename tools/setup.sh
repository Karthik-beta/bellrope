#!/bin/sh
# Prepares a machine for work on Bellrope. Run it with: mise run setup
set -eu

# Rust needs a C linker, and Node.js needs libatomic. mise provides neither.
if [ "$(uname -s)" = Linux ] && command -v apt-get >/dev/null; then
  missing=$(for package in gcc libc6-dev libatomic1; do dpkg -s "$package" >/dev/null 2>&1 || printf '%s ' "$package"; done)
  if [ -n "$missing" ]; then
    sudo=$([ "$(id -u)" = 0 ] || echo sudo)
    $sudo apt-get update -qq
    # $missing is meant to split into words.
    $sudo apt-get install -y -qq --no-install-recommends $missing
  fi
fi

mise install --locked
if [ -e package.json ]; then mise exec -- pnpm install --frozen-lockfile; fi
if [ -e .git ]; then git config core.hooksPath tools/hooks; fi
echo "Setup finished. Next: mise run check:fast"
