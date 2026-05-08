#!/usr/bin/env bash
# teardown.sh — Remove sandbox network, workspace volume, and leftover containers.
# Safe to run at any time; does NOT delete the Docker image.
set -euo pipefail

echo "=== mcp-container-exec teardown ==="

# Kill any running sandbox containers
RUNNING=$(docker ps -q --filter "name=mcp-exec-" 2>/dev/null || true)
if [ -n "$RUNNING" ]; then
  echo "  Stopping running sandbox containers ..."
  docker kill $RUNNING 2>/dev/null || true
fi

# Remove stopped sandbox containers (shouldn't exist with --rm, but just in case)
STOPPED=$(docker ps -aq --filter "name=mcp-exec-" 2>/dev/null || true)
if [ -n "$STOPPED" ]; then
  echo "  Removing stopped sandbox containers ..."
  docker rm -f $STOPPED 2>/dev/null || true
fi

# Remove iptables rules (requires root)
if [ "$(id -u)" = "0" ]; then
  iptables -S DOCKER-USER 2>/dev/null | grep "aiwander-sandbox" | while read -r RULE; do
    DEL_RULE="${RULE/-A/-D}"
    eval "iptables ${DEL_RULE}" 2>/dev/null || true
  done
  echo "  iptables rules removed."
fi

# Remove network
if docker network inspect aiwander-sandbox >/dev/null 2>&1; then
  docker network rm aiwander-sandbox
  echo "  Network removed."
fi

# Remove workspace volume
if docker volume inspect aiwander_workspace >/dev/null 2>&1; then
  docker volume rm aiwander_workspace
  echo "  Workspace volume removed."
fi

echo "=== Teardown complete ==="
echo "  Note: The aiwander/sandbox:latest image was NOT removed."
echo "  To remove it: docker rmi aiwander/sandbox:latest"
