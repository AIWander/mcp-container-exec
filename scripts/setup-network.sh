#!/usr/bin/env bash
# setup-network.sh — Create the aiwander-sandbox Docker bridge and apply
# egress iptables rules that block access to private/link-local ranges while
# allowing public HTTPS, HTTP, and DNS.
#
# Requires: root / sudo (for iptables).
# Run once per host, or after Docker daemon restart.
set -euo pipefail

NETWORK="aiwander-sandbox"
SUBNET="172.30.0.0/24"

echo "=== aiwander-sandbox network setup ==="

# 1. Create bridge if it doesn't exist
if ! docker network inspect "$NETWORK" >/dev/null 2>&1; then
  echo "  Creating Docker bridge network ${NETWORK} (${SUBNET}) ..."
  docker network create --driver bridge --subnet "$SUBNET" "$NETWORK"
else
  echo "  Network ${NETWORK} already exists."
fi

# 2. Discover bridge interface name
BRIDGE_IF=$(docker network inspect "$NETWORK" -f '{{(index .Options "com.docker.network.bridge.name")}}' 2>/dev/null || true)
if [ -z "$BRIDGE_IF" ]; then
  BRIDGE_IF="br-$(docker network inspect "$NETWORK" -f '{{.Id}}' | cut -c1-12)"
fi
echo "  Bridge interface: ${BRIDGE_IF}"

# 3. Flush any existing sandbox rules (idempotent re-run)
# We tag our rules with a comment so we can identify and replace them.
iptables -S DOCKER-USER 2>/dev/null | grep "aiwander-sandbox" | while read -r RULE; do
  # Convert -A to -D for deletion
  DEL_RULE="${RULE/-A/-D}"
  eval "iptables ${DEL_RULE}" 2>/dev/null || true
done

# 4. Block private / link-local / loopback ranges from sandbox containers
for RANGE in 10.0.0.0/8 172.16.0.0/12 192.168.0.0/16 169.254.0.0/16 127.0.0.0/8; do
  iptables -I DOCKER-USER -i "$BRIDGE_IF" -d "$RANGE" -j DROP \
    -m comment --comment "aiwander-sandbox"
done

# 5. Allow established connections (so outbound HTTPS/DNS responses get through)
iptables -A DOCKER-USER -i "$BRIDGE_IF" -m state --state ESTABLISHED,RELATED -j ACCEPT \
  -m comment --comment "aiwander-sandbox"

echo "  Egress to private ranges BLOCKED."
echo "  Public HTTPS/HTTP/DNS ALLOWED."
echo "=== Done ==="
