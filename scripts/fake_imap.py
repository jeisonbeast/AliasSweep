#!/usr/bin/env python3
"""A tiny in-memory IMAP server for AliasSweep's end-to-end test.

Speaks just enough IMAP (plain socket, any login accepted) for sync and
delete: CAPABILITY, LOGIN, LIST, SELECT, UID SEARCH/FETCH/MOVE, LOGOUT.
Usage: fake_imap.py [port]
"""
import re
import socketserver
import sys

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

    def handle(self):
        self.send("* OK fake IMAP ready\r\n")
        box = None
        for raw in self.rfile:
            line = raw.decode().strip()
            if not line:
                continue
            tag, _, rest = line.partition(" ")
            cmd = rest.upper()
            if cmd.startswith("CAPABILITY"):
                self.send("* CAPABILITY IMAP4rev1 MOVE UIDPLUS SPECIAL-USE\r\n")
            elif cmd.startswith("LOGIN"):
                pass
            elif cmd.startswith("LIST"):
                self.send('* LIST (\\HasNoChildren) "/" "INBOX"\r\n')
                self.send('* LIST (\\HasNoChildren \\Trash) "/" "Trash"\r\n')
                self.send('* LIST (\\HasNoChildren \\Archive) "/" "Archive"\r\n')
                # Listed, but the server refuses to open it (seen with some bridges).
                self.send('* LIST (\\HasNoChildren) "/" "Ghost"\r\n')
            elif cmd.startswith("SELECT"):
                box = rest.split(" ", 1)[1].strip('"')
                if box not in BOXES:
                    self.send(f"{tag} NO no such mailbox\r\n")
                    continue
                self.send(f"* {len(BOXES[box])} EXISTS\r\n* 0 RECENT\r\n* OK [UIDVALIDITY 7] ok\r\n")
            elif cmd.startswith("UID SEARCH"):
                self.send("* SEARCH " + " ".join(map(str, sorted(BOXES[box]))) + "\r\n")
            elif cmd.startswith("UID FETCH"):
                spec = rest.split(" ")[2]
                for n, uid in enumerate(expand(spec, list(BOXES[box])), 1):
                    body = BOXES[box][uid]
                    self.send(f"* {n} FETCH (UID {uid} FLAGS (\\Seen) BODY[HEADER] {{{len(body)}}}\r\n")
                    self.send(body)
                    self.send(")\r\n")
            elif cmd.startswith("UID MOVE"):
                m = re.match(r"UID MOVE (\S+) (.+)", rest, re.I)
                dest = m.group(2).strip('"')
                for uid in expand(m.group(1), list(BOXES[box])):
                    BOXES[dest][NEXT.setdefault(dest, 1000)] = BOXES[box].pop(uid)
                    NEXT[dest] += 1
            elif cmd.startswith("LOGOUT"):
                self.send(f"* BYE\r\n{tag} OK done\r\n")
                return
            self.send(f"{tag} OK done\r\n")

if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 11143
    socketserver.ThreadingTCPServer.allow_reuse_address = True
    with socketserver.ThreadingTCPServer(("127.0.0.1", port), Handler) as srv:
        srv.serve_forever()
