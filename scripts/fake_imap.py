#!/usr/bin/env python3
"""A tiny in-memory IMAP server for AliasSweep's end-to-end test.

Speaks just enough IMAP (plain socket, any login accepted) for sync and
delete: CAPABILITY, LOGIN, LIST, SELECT, UID SEARCH/FETCH/MOVE, LOGOUT.
Usage: fake_imap.py [port] [cert.pem key.pem [implicit]]
With a certificate it offers STARTTLS; add "implicit" to speak TLS from the first byte.
"""
import os
import re
import socketserver
import sys
import threading
import time

def msg(i, sender, original, alias, extra=""):
    return (
        f'From: "{sender}" <ra+{i}@sl.example.org>\r\n'
        f"To: {alias}\r\nSubject: Message {i}\r\n"
        f"Date: Tue, 01 Dec 2026 10:{i % 60:02d}:00 +0000\r\nMessage-ID: <{i}@test>\r\n"
        f"X-SimpleLogin-Type: Forward\r\nX-SimpleLogin-Envelope-To: {alias}\r\n"
        f"X-SimpleLogin-Original-From: {original}\r\n{extra}\r\n"
    ).encode()

UNSUB = "List-Unsubscribe: <https://sl.example.org/unsub?data=1>\r\n"
BOXES = {"INBOX": {}, "Trash": {}, "Archive": {}}
for i in range(1, 41):
    BOXES["INBOX"][i] = msg(i, "Netflix", "Netflix <info@mailer.netflix.com>", f"netflix{i % 3}@alias.test", UNSUB)
for i in range(41, 61):
    BOXES["INBOX"][i] = msg(i, "Acme", "Acme <news@acme.co.uk>", "acme@alias.test")
for i in range(1, 6):
    BOXES["Archive"][i] = msg(100 + i, "Netflix", "Netflix <info@mailer.netflix.com>", "netflix0@alias.test", UNSUB)
NEXT = {"Trash": 1}
LOCK = threading.Lock()
DROPS = {"left": 2}
BUSY = {"moves": 0}
WEDGE = {"stuck": False, "armed": True}
MOVE_DELAY = float(os.environ.get("FAKE_IMAP_MOVE_DELAY_MS", "0")) / 1000
# FAKE_IMAP_EXTRA=6000 adds that many more messages to the inbox, for timing runs.
for i in range(1000, 1000 + int(os.environ.get("FAKE_IMAP_EXTRA", "0"))):
    BOXES["INBOX"][i] = msg(i, "Bulk", "Bulk <news@bulk.example>", "bulk@alias.test")

def expand(spec, uids):
    out = set()
    top = max(uids) if uids else 0
    for part in spec.split(","):
        a, _, b = part.partition(":")
        lo = top if a == "*" else int(a)
        hi = lo if not b else (top if b == "*" else int(b))
        out.update(u for u in uids if min(lo, hi) <= u <= max(lo, hi))
    return sorted(out)

class Handler(socketserver.StreamRequestHandler):
    def send(self, data):
        self.wfile.write(data if isinstance(data, bytes) else data.encode())

    def secure(self):
        self.request = TLS.wrap_socket(self.request, server_side=True)
        self.rfile = self.request.makefile("rb")
        self.wfile = self.request.makefile("wb", 0)

    def handle(self):
        if TLS and IMPLICIT:
            self.secure()
        self.send("* OK fake IMAP ready\r\n")
        box = None
        user = ""
        while True:
            raw = self.rfile.readline()
            if not raw:
                return
            line = raw.decode().strip()
            if not line:
                continue
            tag, _, rest = line.partition(" ")
            cmd = rest.upper()
            # A test "restarts" the server with this, the way a person restarts a stuck Bridge.
            if cmd.startswith("XREVIVE"):
                WEDGE["stuck"] = False
                self.send(f"{tag} OK revived\r\n")
                continue
            if cmd.startswith("XARM"):
                WEDGE["armed"] = True
                self.send(f"{tag} OK armed\r\n")
                continue
            # The user "wedge" meets a server that locks up on its next move
            # (once each time a test arms it) and then answers nobody, on any
            # connection, until it is restarted.
            if user == "wedge" and cmd.startswith("UID MOVE"):
                if WEDGE["armed"]:
                    WEDGE["armed"] = False
                    WEDGE["stuck"] = True
            if WEDGE["stuck"] and (user == "wedge" or "LOGIN WEDGE" in cmd or 'LOGIN "WEDGE"' in cmd):
                while WEDGE["stuck"]:
                    time.sleep(0.1)
                return  # a restart drops every connection
            if cmd.startswith("STARTTLS") and TLS:
                self.send(f"{tag} OK begin TLS\r\n")
                self.secure()
                continue
            if cmd.startswith("CAPABILITY"):
                self.send("* CAPABILITY IMAP4rev1 MOVE UIDPLUS SPECIAL-USE\r\n")
            elif cmd.startswith("LOGIN"):
                user = rest.split(" ")[1].strip('"')
            elif cmd.startswith("LIST"):
                self.send('* LIST (\\HasNoChildren) "/" "INBOX"\r\n')
                self.send('* LIST (\\HasNoChildren \\Trash) "/" "Trash"\r\n')
                self.send('* LIST (\\HasNoChildren \\Archive) "/" "Archive"\r\n')
                # Listed, but the server refuses to open it (seen with some bridges).
                self.send('* LIST (\\HasNoChildren) "/" "Ghost"\r\n')
            elif cmd.startswith("SELECT") or cmd.startswith("EXAMINE"):
                box = rest.split(" ", 1)[1].strip('"')
                if box not in BOXES:
                    self.send(f"{tag} NO no such mailbox\r\n")
                    continue
                self.send(f"* {len(BOXES[box])} EXISTS\r\n* 0 RECENT\r\n* OK [UIDVALIDITY 7] ok\r\n")
            elif cmd.startswith("UID SEARCH"):
                found = sorted(BOXES[box])
                # "UID SEARCH UID 3:9" asks which of those are still in the folder.
                asked = re.match(r"UID SEARCH UID (\S+)", rest, re.I)
                if asked:
                    found = expand(asked.group(1), found)
                self.send("* SEARCH " + " ".join(map(str, found)) + "\r\n")
            elif cmd.startswith("UID FETCH"):
                spec = rest.split(" ")[2]
                for n, uid in enumerate(expand(spec, list(BOXES[box])), 1):
                    head = BOXES[box][uid]
                    whole = head + f"Hello from the body of message {uid}.\r\nSecond line.\r\n".encode()
                    size = f" RFC822.SIZE {len(whole) + 1000}" if "RFC822.SIZE" in cmd else ""
                    if "BODY.PEEK[]" in cmd:
                        # The whole message, as asked for when one email is opened.
                        self.send(f"* {n} FETCH (UID {uid}{size} BODY[]<0> {{{len(whole)}}}\r\n")
                        self.send(whole)
                        self.send(")\r\n")
                    elif "BODY.PEEK[HEADER" in cmd:
                        part = "HEADER.FIELDS (FROM TO SUBJECT)" if "HEADER.FIELDS" in cmd else "HEADER"
                        self.send(f"* {n} FETCH (UID {uid} FLAGS (\\Seen){size} BODY[{part}] {{{len(head)}}}\r\n")
                        self.send(head)
                        self.send(")\r\n")
                    else:
                        self.send(f"* {n} FETCH (UID {uid}{size})\r\n")
            elif cmd.startswith("UID MOVE"):
                m = re.match(r"UID MOVE (\S+) (.+)", rest, re.I)
                dest = m.group(2).strip('"')
                # The user "flaky" loses the connection on the first two moves: the
                # first time before anything happens, the second time after the move
                # went through but before the answer was sent.
                if user == "flaky" and DROPS["left"] == 2:
                    DROPS["left"] -= 1
                    return
                # The user "busy" gets a taste of an overloaded server: after the
                # first move, the next two are refused with "not now".
                if user == "busy":
                    BUSY["moves"] += 1
                    if BUSY["moves"] in (2, 3):
                        self.send(f"{tag} NO too many requests, try again later\r\n")
                        continue
                moving = expand(m.group(1), list(BOXES[box]))
                # Optional: pretend each message takes a moment, like a slow bridge.
                time.sleep(MOVE_DELAY * len(moving))
                with LOCK:
                    for uid in moving:
                        BOXES[dest][NEXT.setdefault(dest, 1000)] = BOXES[box].pop(uid)
                        NEXT[dest] += 1
                if user == "flaky" and DROPS["left"] == 1:
                    DROPS["left"] -= 1
                    return
            elif cmd.startswith("LOGOUT"):
                self.send(f"* BYE\r\n{tag} OK done\r\n")
                return
            self.send(f"{tag} OK done\r\n")

TLS = None
IMPLICIT = False

if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 11143
    if len(sys.argv) > 3:
        import ssl
        TLS = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        TLS.load_cert_chain(sys.argv[2], sys.argv[3])
        IMPLICIT = len(sys.argv) > 4
    socketserver.ThreadingTCPServer.allow_reuse_address = True
    with socketserver.ThreadingTCPServer(("127.0.0.1", port), Handler) as srv:
        srv.serve_forever()
