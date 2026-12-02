#!/usr/bin/env -S uv run --script
# /// script
# dependencies = ["zigpy-znp"]
# ///
import argparse
import asyncio
import os

import zigpy.types as t
from zigpy_znp.zigbee.application import ControllerApplication


async def main():
    parser = argparse.ArgumentParser(description="Set colors on paired Zigbee bulbs.")
    parser.add_argument("--device", default=os.environ.get("ZIGBEE_DEVICE"))
    parser.add_argument("assignments", nargs="+", metavar="IEEE=COLOR")
    args = parser.parse_args()
    if not args.device:
        parser.error("Pass --device or set ZIGBEE_DEVICE to the coordinator's serial path.")

    colors = {"red": (0.701, 0.299), "blue": (0.136, 0.040), "green": (0.172, 0.747)}
    targets = []
    for assignment in args.assignments:
        address, _, name = assignment.partition("=")
        if name not in colors:
            parser.error("Each assignment must use IEEE=red, IEEE=blue, or IEEE=green.")
        try:
            ieee = t.EUI64.convert(address)
        except (TypeError, ValueError):
            parser.error(f"Invalid IEEE address: {address}")
        targets.append((ieee, name, colors[name]))

    port = args.device
    app = await ControllerApplication.new({"device": {"path": port}, "database_path": "zigbee.db"}, start_radio=False)
    try:
        await app.startup()
        for address, name, (x, y) in targets:
            device = app.get_device(ieee=address)
            endpoint = next(ep for number, ep in device.endpoints.items() if number != 0 and 0x0300 in ep.in_clusters and 0x0006 in ep.in_clusters)
            on = await endpoint.in_clusters[0x0006].on()
            result = await endpoint.in_clusters[0x0300].move_to_color(int(x * 65535), int(y * 65535), 5)
            print(f"{name}: {address} on={on} color={result}", flush=True)
    finally:
        await app.shutdown()


if __name__ == "__main__":
    asyncio.run(main())
