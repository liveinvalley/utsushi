#!/usr/bin/env python3
"""Check 1 of the P5 tests: guacd, the part of Guacamole that speaks VNC, logs in.

login.py <guacd host:port> <vnc host> <vnc port> <password file>

First with a wrong password, then with the right one, then three more sessions at
once. Each session types the time once, as rfb-measure's client does, so that the
content on the screen can say that the input of all four arrived.
"""
import socket
import sys
import threading
import time

guacd, host, port, password_file = sys.argv[1:5]
password = open(password_file).read().strip()


class Session:
    def __init__(self, secret):
        name, number = guacd.split(":")
        self.s = socket.create_connection((name, int(number)), timeout=60)
        self.buffer, self.syncs, self.error = "", 0, None
        self.send("select", "vnc")
        names = self.receive()
        assert names[0] == "args", names
        given = {"hostname": host, "port": port, "password": secret,
                 "encodings": "tight zrle copyrect raw"}
        self.send("size", "1920", "1080", "96")
        self.send("audio")
        self.send("video")
        self.send("image", "image/png", "image/jpeg", "image/webp")
        # The version comes first in the list and is answered with itself.
        self.send("connect", *(n if n.startswith("VERSION") else given.get(n, "") for n in names[1:]))

    def send(self, *elements):
        self.s.sendall((",".join(f"{len(e)}.{e}" for e in elements) + ";").encode())

    def receive(self):
        """One instruction. The lengths count characters, not bytes."""
        elements, at = [], 0
        while True:
            dot = self.buffer.find(".", at)
            end = dot + 1 + int(self.buffer[at:dot]) if dot > 0 else -1
            if dot < 0 or end >= len(self.buffer):
                data = self.s.recv(1 << 16)
                if not data:
                    raise ConnectionError("guacd closed the connection")
                # Everything but names is base64, so no character is cut in two.
                self.buffer += data.decode("utf-8", "replace")
                continue
            elements.append(self.buffer[dot + 1:end])
            at = end + 1
            if self.buffer[end] == ";":
                self.buffer = self.buffer[at:]
                return elements

    def watch(self, seconds, first=False):
        """Answers what guacd sends. first: returns with the first whole picture."""
        until = time.monotonic() + seconds
        try:
            while time.monotonic() < until:
                instruction = self.receive()
                if instruction[0] == "sync":
                    # The browser has drawn everything up to here.
                    self.send("sync", instruction[1])
                    self.syncs += 1
                    if first:
                        return
                elif instruction[0] == "error":
                    self.error = instruction[1:]
                    return
        except (ConnectionError, socket.timeout) as e:
            self.error = [str(e)]

    def type_time(self):
        """A click into the middle, then a space and four digits of milliseconds."""
        for mask in "0", "1", "0":
            self.send("mouse", "960", "540", mask)
        time.sleep(0.3)
        ms = int(time.time() * 1000)
        for key in [0x20] + [0x30 + ms // by % 10 for by in (1000, 100, 10, 1)]:
            self.send("key", str(key), "1")
            self.send("key", str(key), "0")

    def close(self):
        try:
            self.send("disconnect")
        except OSError:
            pass
        self.s.close()


wrong = Session("wrong")
wrong.watch(20, first=True)
print("wrong password: " + (f"refused ({' '.join(wrong.error)})" if wrong.error else "NOT refused"))
wrong.close()

start = time.monotonic()
sessions = [Session(password)]
sessions[0].watch(60, first=True)
print(f"right password after the wrong one: seconds until the picture={time.monotonic() - start:.1f}"
      + (f" error={sessions[0].error}" if sessions[0].error else ""))

sessions += [Session(password) for _ in range(3)]
threads = [threading.Thread(target=s.watch, args=(12,)) for s in sessions]
for t in threads:
    t.start()
time.sleep(5)
for s in sessions:
    s.type_time()
    time.sleep(0.5)
for t in threads:
    t.join()
good = sum(1 for s in sessions if s.syncs > 1 and not s.error)
print(f"sessions at once with pictures: {good} of {len(sessions)}")
for s in sessions:
    if s.error:
        print(f"  error: {s.error}")
    s.close()
