#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "$0")"
device=${ZIGBEE_DEVICE:?Set ZIGBEE_DEVICE to the coordinator serial path.}

if [[ ! -e "$device" ]]; then
  printf 'Zigbee adapter not found: %s\nSet ZIGBEE_DEVICE to its serial path.\n' "$device" >&2
  exit 1
fi
if ! command -v uv >/dev/null; then
  printf 'Install uv to run this scanner.\n' >&2
  exit 1
fi

printf 'Scanning for nearby Zigbee network beacons on %s.\n' "$device" >&2
printf 'Only responding coordinators and routers are visible; end devices generally do not advertise.\n' >&2
exec uv run --no-project --with zigpy-znp python -m zigpy_znp.tools.network_scan -n 1 "$@" "$device"
