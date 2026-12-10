"""The service's socket from the VM test.

  nc-client resolve <path> mine|theirs|both   prints the done's error, exits 1 on one
"""

import json
import os
import socket
import sys

SOCK = os.path.join(os.environ["XDG_RUNTIME_DIR"], "spectra-nextcloud.sock")


def main():
    if len(sys.argv) != 4 or sys.argv[1] != "resolve":
        raise SystemExit(__doc__)
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.settimeout(30)
    s.connect(SOCK)
    r = s.makefile("r")
    for m in ({"type": "hello", "client": "vm-test"},
              {"type": "resolve_conflict", "seq": 7, "path": sys.argv[2], "keep": sys.argv[3]}):
        s.sendall((json.dumps(m) + "\n").encode())
    for line in r:
        m = json.loads(line)
        if m.get("type") == "done" and m.get("seq") == 7:
            err = m.get("error", "")
            print(err)
            raise SystemExit(1 if err else 0)
    raise SystemExit("the service closed the connection")


main()
