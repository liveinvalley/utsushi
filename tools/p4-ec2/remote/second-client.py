#!/usr/bin/env python3
"""The second client of check 6 (docs/p4/input-test-procedure.md), without a person.

second-client.py button <host> <region> <vnc secret>
    Listener "plain". Moves to a point near the top left of the screen, holds the
    left button for 40 s without moving, and lets go.
second-client.py cut <host> <region> <vnc secret>
    Listener "exclusive". Holds the left Shift key, types X, and is cut off from the
    network 2 s later, with no packet that says so. Needs root.
"""
import datetime
import socket
import struct
import subprocess
import sys
import time

from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

PLAIN, EXCLUSIVE = 5903, 5902
POINT = (60, 150)
SHIFT_L = 0xFFE1


def say(text):
    print(datetime.datetime.now(datetime.timezone.utc).strftime("%H:%M:%S.%f")[:-3] + "Z", text, flush=True)


class Client:
    def __init__(self, host, port, password):
        self.s = socket.create_connection((host, port), 15)
        self.read(12)
        self.s.sendall(b"RFB 003.008\n")
        assert 2 in self.read(self.read(1)[0]), "no VNC authentication"
        self.s.sendall(b"\x02")
        # VNC takes the bits of each byte of the key in reverse order.
        key = bytes(int(f"{b:08b}"[::-1], 2) for b in password.encode()[:8].ljust(8, b"\0"))
        des = Cipher(algorithms.TripleDES(key * 3), modes.ECB()).encryptor()
        self.s.sendall(des.update(self.read(16)))
        assert self.read(4) == bytes(4), "password refused"
        self.s.sendall(b"\x01")
        self.read(20)
        self.read(struct.unpack(">I", self.read(4))[0])

    def read(self, n):
        data = b""
        while len(data) < n:
            part = self.s.recv(n - len(data))
            assert part, "connection closed"
            data += part
        return data

    def key(self, keysym, down):
        self.s.sendall(struct.pack(">BBxxI", 4, down, keysym))

    def pointer(self, buttons):
        self.s.sendall(struct.pack(">BBHH", 5, buttons, *POINT))


def button(host, password):
    c = Client(host, PLAIN, password)
    c.pointer(0)
    time.sleep(0.2)
    c.pointer(1)
    say(f"button down at {POINT}")
    time.sleep(40)
    c.pointer(0)
    say("button up")
    time.sleep(1)


def cut(host, password):
    rules = [
        ["OUTPUT", "-p", "tcp", "-d", host, "--dport", str(EXCLUSIVE), "-j", "DROP"],
        ["INPUT", "-p", "tcp", "-s", host, "--sport", str(EXCLUSIVE), "-j", "DROP"],
    ]
    c = Client(host, EXCLUSIVE, password)
    c.key(SHIFT_L, 1)
    time.sleep(0.2)
    c.key(ord("X"), 1)
    c.key(ord("X"), 0)
    say("Shift is down, X typed")
    time.sleep(2)
    done = []
    try:
        for rule in rules:
            subprocess.run(["iptables", "-I", *rule], check=True)
            done.append(rule)
        say("cut off")
        time.sleep(45)
    finally:
        for rule in done:
            subprocess.run(["iptables", "-D", *rule], check=True)
        say("connected to the network again")


mode, host, region, secret = sys.argv[1:]
password = subprocess.run(
    ["aws", "secretsmanager", "get-secret-value", "--region", region, "--secret-id", secret,
     "--query", "SecretString", "--output", "text"],
    check=True, capture_output=True, text=True,
).stdout.strip()
{"button": button, "cut": cut}[mode](host, password)
