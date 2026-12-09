---
name: hatchhome
description: Use the local HatchHome Zigbee controller to list devices and groups, control their power, brightness, or color, and manage device pairing when requested.
---

# HatchHome

Use `hatchhome-cli -h` for command syntax or `hatchhome-cli --skill` to print this skill. The skill is available without a running controller.

## Find devices and groups

- Run `hatchhome-cli devices` to read the JSON inventory. `devices` lists IEEE addresses, reported names, models, and capabilities. Each `groups` entry maps a saved group name to one member's IEEE address.
- For an individual device, match the user's target to the inventory and use its IEEE address in `set`. Names can match multiple devices. For a requested group, use the exact group name and check each member's capabilities by IEEE address.
- Run `hatchhome-cli status` to check the coordinator. If the CLI cannot connect, check `systemctl --user status hatchhome.service`. For a controller configured with a different socket, use `hatchhome-cli --socket PATH devices` or set `HATCHHOME_SOCKET`.

## Control devices

Use `hatchhome-cli set TARGET` with one or more of `--power on|off`, `--brightness 1..100`, and `--color red|green|blue|white`. Quote group names containing spaces. Send only the controls requested and reported as supported by the device or by every member of the group. An on/off relay usually supports only `--power`.

Check the `results` array for per-device acknowledgments and errors, including when the CLI exits nonzero. A group command or a command with multiple controls can partially succeed. The inventory provides capabilities. Live power, brightness, and color readings are unavailable through the CLI.

## Pair a device

When asked to pair, use `hatchhome-cli pair 120` to open a two-minute joining window. The duration accepts 0–254 seconds and defaults to 120. Have the user put the device in pairing mode, then run `hatchhome-cli devices` to look for it. Use `hatchhome-cli pair 0` to close the window early.
