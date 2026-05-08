#!/usr/bin/env bash
# setup-network.sh — Create the aiwander-sandbox Docker bridge and apply
# egress iptables rules. Idempotent.
set -uo pipefail

NETWORK="aiwander-sandbox"
SUBNET="172.30.0.0/24"

echo "=== aiwander-sandbox network setup ==="

if ! docker network inspect "$NETWORK" >/dev/null 2>&1; then
  echo "  Creating Docker bridge network ${NETWORK} (${SUBNET}) ..."
  docker network create --driver bridge --subnet "$SUBNET" "$NETWORK"
else
  echo "  Network ${NETWORK} already exists."
fi

BRIDGE_IF=$(docker network inspect "$NETWORK" -f '{{(index .Options "com.docker.network.bridge.name")}}' 2>/dev/null)
if [ -z "$BRIDGE_IF" ]; then
  BRIDGE_IF="br-$(docker network inspect "$NETWORK" -f '{{.Id}}' | cut -c1-12)"
fi
echo "  Bridge interface: ${BRIDGE_IF}"

EXISTING=$(iptables -S DOCKER-USER 2>/dev/null | grep "aiwander-sandbox" || true)
if [ -n "$EXISTING" ]; then
  echo "  Flushing existing aiwander rules..."
  echo "$EXISTING" | while read -r RULE; do
    DEL_RULE="${RULE/-A/-D}"
    eval "iptables ${DEL_RULE}" 2>/dev/null || true
  done
fi

for RANGE in 10.0.0.0/8 172.16.0.0/12 192.168.0.0/16 169.254.0.0/16 127.0.0.0/8; do
  iptables -I DOCKER-USER -i "$BRIDGE_IF" -d "$RANGE" -j DROP \
    -m comment --comment "aiwander-sandbox"
done

iptables -A DOCKER-USER -i "$BRIDGE_IF" -m state --state ESTABLISHED,RELATED -j ACCEPT \
  -m comment --comment "aiwander-sandbox"

echo "  Egress to private ranges BLOCKED."
echo "  Public HTTPS/HTTP/DNS ALLOWED."
echo "=== Done ==="
