"""A notification server on the session bus that writes each Notify call
as a JSON line to argv[1] and never invokes an action (nobody clicks)."""

import asyncio
import json
import sys

from dbus_next.aio import MessageBus
from dbus_next.service import ServiceInterface, method

LOG = sys.argv[1]


class Notifications(ServiceInterface):
    def __init__(self):
        super().__init__("org.freedesktop.Notifications")
        self.n = 0

    @method()
    def Notify(self, app: "s", replaces: "u", icon: "s", summary: "s", body: "s",
               actions: "as", hints: "a{sv}", timeout: "i") -> "u":
        self.n += 1
        with open(LOG, "a") as f:
            f.write(json.dumps({"app": app, "summary": summary, "actions": actions}) + "\n")
        return self.n

    @method()
    def CloseNotification(self, id: "u"):
        pass

    @method()
    def GetCapabilities(self) -> "as":
        return ["actions", "body"]

    @method()
    def GetServerInformation(self) -> "ssss":
        return ["vm-test", "spectra", "1", "1.2"]


async def main():
    bus = await MessageBus().connect()
    bus.export("/org/freedesktop/Notifications", Notifications())
    await bus.request_name("org.freedesktop.Notifications")
    await asyncio.Future()


asyncio.run(main())
