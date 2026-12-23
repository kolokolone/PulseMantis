"""Probe the same kernel policy as the disposable Python interpreter."""
import os
import socket
import sys

sys.path.insert(0, "/runtime")
from worker.isolation import restrict

restrict()
for probe in (lambda: open("/data/db/app.sqlite3"), lambda: open("/etc/passwd"),
              lambda: open("/tmp/write", "w"), socket.socket, os.fork):
    try:
        probe()
    except PermissionError:
        continue
    raise AssertionError("isolation failure")
print("PASS denied files, network and fork")
