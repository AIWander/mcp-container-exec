#!/usr/bin/env bash
# build-image.sh — Build the aiwander/sandbox:latest Docker image.
# Run from the repo root: bash scripts/build-image.sh
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(dirname "$SCRIPT_DIR")"

echo "Building aiwander/sandbox:latest from ${REPO_ROOT}/docker ..."
docker build -t aiwander/sandbox:latest "${REPO_ROOT}/docker"

echo ""
echo "Image built:"
docker images aiwander/sandbox
echo ""
echo "Done. Run 'bash scripts/setup-network.sh' next (requires sudo for iptables)."
