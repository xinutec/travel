#!/usr/bin/env bash
# Generate the frontend TS interfaces from the Rust types via ts-rs, so the
# backend↔frontend wire shapes are consistent by construction, not transcribed.
#
#   nix develop --command scripts/gen-types.sh            # regenerate + install
#   nix develop --command scripts/gen-types.sh --check    # report drift, write nothing
#
# The second form is what the gate's generated-types row runs, so the cargo
# invocation below is stated once and both paths use it.
#
# All this file holds is the part that is this repository's: where the bindings
# live and how to make cargo emit them. The rest — generate into a scratch
# directory and install only on success, refuse a generation that emitted
# nothing, copy the types and not whatever else landed beside them, compare by
# content rather than by asking git — is dev-lint#gen-types, shared with the
# four other repositories that had each grown their own version of it.
#
# `.cargo/config.toml` pins TS_RS_EXPORT_DIR to the committed output directory
# so a plain `cargo test` writes somewhere sensible. gen-types sets that
# variable in the environment, and cargo's `[env]` yields to an environment that
# already has it — which is what lets the scratch-directory generation work at
# all. If that pin ever grows `force = true`, this stops being safe.
set -euo pipefail
cd "$(dirname "$0")/.."

# Pinned to dev-lint's committed HEAD, like every gate row that reaches for a
# dev-lint tool: a path flake builds the NEIGHBOUR'S WORKING TREE, so a session
# mid-edit next door fails this row, and the row names this repository. The
# reasoning is written out once, at `withTestDb` in dev-lint/gate/schema.dhall.
exec nix run "git+file:../dev-lint?ref=HEAD#gen-types" -- "$@" \
  --out frontend/src/app/generated \
  -- cargo test export_bindings
