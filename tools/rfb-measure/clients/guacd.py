#!/usr/bin/env python3
"""Opens a VNC connection through guacd, as the web application of Guacamole
does, and looks at nothing that comes back.

guacd.py <guacd host:port> <vnc host> <vnc port> <password file> <seconds> [<parameter>=<value>]...
"""
import socket
import sys
import time

guacd, host, port, password, seconds = sys.argv[1:6]
given = dict(a.split("=", 1) for a in sys.argv[6:])
given |= {"hostname": host, "port": port, "password": open(password).read().strip()}
name, number = guacd.split(":")
s = socket.create_connection((name, int(number)))
buffer = ""


def send(*elements):
    s.sendall((",".join(f"{len(e)}.{e}" for e in elements) + ";").encode())


def receive():
    """One instruction. The lengths count characters, not bytes."""
    global buffer
    elements, at = [], 0
    while True:
        dot = buffer.find(".", at)
        end = dot + 1 + int(buffer[at:dot]) if dot > 0 else -1
        if dot < 0 or end >= len(buffer):
            data = s.recv(1 << 16)
            if not data:
                sys.exit("guacd closed the connection")
            # Everything but names is base64, so no character is cut in two.
            buffer += data.decode("utf-8", "replace")
            continue
        elements.append(buffer[dot + 1 : end])
        at = end + 1
        if buffer[end] == ";":
            buffer = buffer[at:]
            return elements


send("select", "vnc")
names = receive()
assert names[0] == "args", names
send("size", "1920", "1080", "96")
send("audio")
send("video")
send("image", "image/png", "image/jpeg", "image/webp")
# The version comes first in the list and is answered with itself.
send("connect", *(n if n.startswith("VERSION") else given.get(n, "") for n in names[1:]))
until, syncs = time.monotonic() + float(seconds), 0
while time.monotonic() < until:
    instruction = receive()
    if instruction[0] == "sync":
        # The browser has drawn everything up to here.
        send("sync", instruction[1])
        syncs += 1
    elif instruction[0] == "error":
        sys.exit(f"error: {instruction}")
print(f"frames that guacd sent: {syncs}")
send("disconnect")
