"""The VM checks' client of the service and of the server's pages.

  nc-client call <json>                       sends one command (seq 7), prints its answer as JSON
  nc-client browser <login url> <user> <pw>   a person in a browser: Login Flow v2 with a login
                                              and "Grant access" (prints how it went)
  nc-client open <url> <user> <pw>            logs in, opens the address, prints where it ended
"""

import base64
import html
import http.cookiejar
import json
import os
import re
import socket
import ssl
import sys
import urllib.parse
import urllib.request

SOCK = os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/run/user/1000"), "spectra-nextcloud.sock")
CA = "/etc/ssl/certs/ca-certificates.crt"


def call(msg):
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.settimeout(120)
    s.connect(SOCK)
    r = s.makefile("r")
    msg = dict(msg, seq=7)
    for m in ({"type": "hello", "client": "vm-test"}, msg):
        s.sendall((json.dumps(m) + "\n").encode())
    for line in r:
        m = json.loads(line)
        if m.get("seq") == 7:
            print(json.dumps(m))
            return
    raise SystemExit("the service closed the connection")


class Browser:
    def __init__(self, base):
        self.base = base
        ctx = ssl.create_default_context(cafile=CA) if base.startswith("https") else None
        self.op = urllib.request.build_opener(
            urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()),
            urllib.request.HTTPSHandler(context=ctx),
        )

    def get(self, url):
        r = self.op.open(url)
        return r.geturl(), r.read().decode()

    def post(self, url, data, token):
        req = urllib.request.Request(
            url,
            data=urllib.parse.urlencode(data).encode(),
            headers={"requesttoken": token, "Origin": self.base},
        )
        r = self.op.open(req)
        return r.geturl(), r.read().decode()


def initial_state(page, key):
    m = re.search(r'id="initial-state-core-' + key + r'" value="([^"]*)"', page)
    if not m:
        raise SystemExit(f"no {key} on the page:\n{page[:3000]}")
    return json.loads(base64.b64decode(html.unescape(m.group(1))))


def request_token(page):
    m = re.search(r'data-requesttoken="([^"]*)"', page)
    if not m:
        raise SystemExit(f"no request token on the page:\n{page[:3000]}")
    return html.unescape(m.group(1))


def log_in(b, user, password, back):
    """The server's login form; ends on `back` (a path on the server)."""
    _, login = b.get(b.base + "/index.php/login?redirect_url=" + urllib.parse.quote(back))
    return b.post(
        b.base + "/index.php/login",
        {"user": user, "password": password, "redirect_url": back, "timezone": "UTC", "timezone_offset": "0"},
        request_token(login),
    )


def base_of(url):
    u = urllib.parse.urlparse(url)
    return f"{u.scheme}://{u.netloc}"


def browser(login_url, user, password):
    b = Browser(base_of(login_url))
    # The login page from the service: it lands on the flow's "Log in" page.
    _, page = b.get(login_url)
    auth = initial_state(page, "loginFlowAuth")
    # "Log in", back to the flow's grant page.
    grant = urllib.parse.urlparse(auth["loginRedirectUrl"])
    _, page = log_in(b, user, password, grant.path + ("?" + grant.query if grant.query else ""))
    g = initial_state(page, "loginFlowGrant")
    # "Grant access".
    where, page = b.post(g["actionUrl"], {"stateToken": g["stateToken"]}, request_token(page))
    done = re.search(r"<h2[^>]*>([^<]*)</h2>", page)
    print(json.dumps({"url": where, "heading": done.group(1).strip() if done else ""}))


def open_as(url, user, password):
    b = Browser(base_of(url))
    u = urllib.parse.urlparse(url)
    where, _ = log_in(b, user, password, u.path)
    print(json.dumps({"url": where}))


def main():
    if len(sys.argv) == 3 and sys.argv[1] == "call":
        call(json.loads(sys.argv[2]))
    elif len(sys.argv) == 5 and sys.argv[1] == "browser":
        browser(*sys.argv[2:])
    elif len(sys.argv) == 5 and sys.argv[1] == "open":
        open_as(*sys.argv[2:])
    else:
        raise SystemExit(__doc__)


main()
