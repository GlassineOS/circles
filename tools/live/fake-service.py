#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""A fake of Circles' service for trying the app (tools/live/run.sh): the lines of docs/service.md
on the socket, with made-up people. It answers what the app does the way the real one would, and a
script can set any state through a named pipe.

  fake-service.py SOCKET [CONTROL]

Lines for CONTROL:
  home empty|full|hidden            the list
  stage looking|nobody|asking|show|tap|confirm|null|closed
  stage failed pictures|time|network|same
  full                              the next doodle-send is answered with "full"
Without a script: "Add someone" finds Lena and Jonas asks; picking one shows the pictures,
accepting one shows the grid, seven taps lead to the choice."""
import base64
import json
import os
import socket
import sys
import threading

DOODLE = "org.glassine.Doodle"
PICTURES = [34, 35, 14, 25, 41, 61, 34]
GRID = [34, 35, 14, 25, 41, 61, 63, 44, 38, 43, 52, 11, 37, 0, 29, 53]


def link(i, name, **more):
    return dict({"id": i, "name": name, "shown": name, "ring": "friend", "active": True, "here": False,
                 "new": False, "caps": {DOODLE: True}, "waiting": 0}, **more)


def home(which):
    s = {"v": 1, "me": {"name": "Clara", "hidden": which == "hidden", "new_keys": False},
         "links": [], "add": None, "doodles": [], "outbox": []}
    if which == "full":
        s["links"] = [link("a1", "Lena", here=True, waiting=1), link("b2", "Jonas", ring="me", new=True),
                      link("c3", "Mira", active=False)]
        s["doodles"] = [{"id": "d%d" % i, "link": "a1" if i != 2 else "b2", "secs": 90 + i * 4000, "seen": i > 0}
                        for i in range(4)]
        s["outbox"] = [{"id": "o1", "link": "a1", "cap": DOODLE, "secs": 30, "state": "waiting"},
                       {"id": "o2", "link": "b2", "cap": DOODLE, "secs": 300, "state": "delivered"}]
    return s


def doodle(seed):
    """a face, 1024 x 1024 grey, 4 bits a pixel"""
    rows = bytearray(b"\xff" * (512 * 1024))

    def dot(x, y, r):
        for py in range(max(0, y - r), min(1024, y + r)):
            for px in range(max(0, x - r), min(1024, x + r)):
                if (px - x) ** 2 + (py - y) ** 2 < r * r:
                    i = py * 512 + px // 2
                    rows[i] &= 0x0F if px % 2 == 0 else 0xF0

    import math
    for a in range(0, 360, 2):
        dot(int(512 + 360 * math.cos(math.radians(a))), int(512 + 360 * math.sin(math.radians(a))), 12)
    dot(390, 400, 40)
    dot(634, 400 + seed * 12, 40)
    for a in range(20, 161, 3):
        dot(int(512 + 200 * math.cos(math.radians(a))), int(540 + 200 * math.sin(math.radians(a))), 14)
    return base64.b64encode(bytes(rows)).decode()


class Fake:
    def __init__(self):
        self.state = home("full")
        self.client = None
        self.lock = threading.RLock()
        self.full = False
        self.sent = 0

    def line(self, obj):
        with self.lock:
            if self.client:
                try:
                    self.client.sendall((json.dumps(obj) + "\n").encode())
                except OSError:
                    self.client = None

    def push(self):
        self.line({"state": self.state})

    def stage(self, what, why="pictures"):
        people = {"found": [{"id": "f1", "name": "Lena"}], "asks": [{"id": "q1", "name": "Jonas"}]}
        add = {
            "looking": dict({"stage": "looking", "name": "Clara", "secs": 0}, **people),
            "nobody": {"stage": "looking", "name": "Clara", "secs": 25, "found": [], "asks": []},
            "asking": {"stage": "asking", "name": "Lena"},
            "show": {"stage": "show", "name": "Lena", "pictures": PICTURES},
            "tap": {"stage": "tap", "name": "Lena", "grid": GRID},
            "confirm": {"stage": "confirm", "name": "Lena"},
            "failed": {"stage": "failed", "why": why},
        }.get(what)
        self.state["add"] = add
        self.push()

    def control(self, words):
        with self.lock:
            if words[0] == "home":
                self.state = home(words[1])
                self.push()
            elif words[0] == "stage":
                self.stage(*words[1:])
            elif words[0] == "full":
                self.full = True

    def command(self, c):
        do, n = c.get("do"), c.get("n")
        shown = {k: (v if k != "data" else "%d characters" % len(v)) for k, v in c.items()}
        print(json.dumps(shown), flush=True)
        s = self.state
        links = {x["id"]: x for x in s["links"]}
        if do == "doodle-get":
            known = [d["id"] for d in s["doodles"]]
            if c.get("id") in known:
                self.line({"doodle": n, "data": doodle(known.index(c["id"]))})
            else:
                self.line({"error": n, "why": "unknown"})
            return
        if do == "doodle-send":
            if self.full or len(base64.b64decode(c["data"])) != 524288:
                self.full = False
                self.line({"error": n, "why": "full"})
                return
            self.line({"ok": n})
            for i in c["links"]:
                self.sent += 1
                s["outbox"].insert(0, {"id": "s%d" % self.sent, "link": i, "cap": DOODLE, "secs": 0,
                                       "state": "waiting"})
                links[i]["waiting"] += 1
            self.push()
            return
        self.line({"ok": n})
        if do == "name":
            s["me"]["name"] = c["name"]
        elif do == "hide":
            s["me"]["hidden"] = c["on"]
        elif do == "add-open" or do == "add-again":
            self.stage("looking")
        elif do == "add-close":
            s["add"] = None
        elif do == "add-pick":
            self.stage("show")
        elif do == "add-accept":
            self.stage("tap")
        elif do == "add-decline":
            if s["add"]:
                s["add"]["asks"] = []
        elif do == "add-tap":
            self.stage("confirm" if c["taps"] == PICTURES else "failed")
        elif do == "add-missing":
            self.stage("failed")
        elif do == "add-confirm":
            s["add"] = None
            s["links"].append(link("e5", "Lena", active=False, ring=c["ring"]))
        elif do == "link-name":
            links[c["link"]]["shown"] = c["name"] or links[c["link"]]["name"]
        elif do == "link-cap":
            links[c["link"]]["caps"][c["cap"]] = c["on"]
        elif do == "link-remove":
            s["links"] = [x for x in s["links"] if x["id"] != c["link"]]
            s["outbox"] = [x for x in s["outbox"] if x["link"] != c["link"]]
        elif do == "doodle-seen":
            for d in s["doodles"]:
                d["seen"] = d["seen"] or d["id"] == c["id"]
        elif do == "doodle-delete":
            s["doodles"] = [d for d in s["doodles"] if d["id"] != c["id"]]
        elif do == "outbox-withdraw":
            s["outbox"] = [x for x in s["outbox"] if x["id"] != c["id"]]
        elif do == "outbox-clear":
            s["outbox"] = [x for x in s["outbox"] if x["state"] == "waiting"]
        self.push()


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    path = sys.argv[1]
    fake = Fake()
    os.makedirs(os.path.dirname(path), mode=0o700, exist_ok=True)
    if os.path.exists(path):
        os.unlink(path)
    server = socket.socket(socket.AF_UNIX)
    server.bind(path)
    server.listen()
    if len(sys.argv) > 2:
        os.mkfifo(sys.argv[2])

        def control():
            while True:
                with open(sys.argv[2]) as f:
                    for line in f:
                        if line.split():
                            fake.control(line.split())

        threading.Thread(target=control, daemon=True).start()
    while True:
        client, _ = server.accept()
        with fake.lock:
            fake.client = client
            fake.push()
        try:
            for line in client.makefile("r", encoding="utf-8"):
                with fake.lock:
                    fake.command(json.loads(line))
        except OSError:
            pass
        with fake.lock:
            fake.client = None
            fake.state["add"] = None


main()
