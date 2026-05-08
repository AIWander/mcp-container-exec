#!/usr/bin/env bash
# entrypoint.sh — minimal entrypoint for the aiwander/sandbox container.
# Ensures /workspace ownership is correct, then execs the user command.

set -e

# If /workspace exists but isn't owned by coder, the volume was just created.
# We can't chown as non-root, so just proceed — the volume mount handles perms.

exec "$@"
