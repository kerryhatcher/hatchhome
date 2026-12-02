#!/usr/bin/env -S uv run --script
# /// script
# dependencies = ["zigpy-znp"]
# ///
"""Run a coordinator and announce devices joining it. Ctrl-C to stop."""
import asyncio
import os

from zigpy_znp.zigbee.application import ControllerApplication


class Events:
    def device_joined(self, device):
        print(f"Joined: {device.ieee} (network address {device.nwk})", flush=True)

    def device_initialized(self, device):
        print(f"Ready: {device.ieee} manufacturer={device.manufacturer!r} model={device.model!r}", flush=True)


async def main():
    port = os.environ.get("ZIGBEE_DEVICE")
    if not port:
        raise SystemExit("Set ZIGBEE_DEVICE to the coordinator's serial path.")
    app = await ControllerApplication.new({"device": {"path": port}, "database_path": "zigbee.db"}, start_radio=False)
    app.add_listener(Events())
    try:
        await app.startup(auto_form=True)
        print(f"Coordinator running on channel {app.state.network_info.channel}.", flush=True)
        while True:
            await app.permit(120)
            print("Pairing open for 120 seconds; waiting for devices...", flush=True)
            await asyncio.sleep(110)
    finally:
        try:
            await app.permit(0)
        except Exception:
            pass
        await app.shutdown()


if __name__ == "__main__":
    try:
        asyncio.run(main())
    except KeyboardInterrupt:
        print("Stopped.")
