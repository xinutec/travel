#!/usr/bin/env python3
"""Link a Google account: OAuth loopback flow for read-only Gmail.

Prints the consent URL, waits for Google's redirect to 127.0.0.1, and writes
the refresh token to OUT (mode 600). The client id and secret come from
CLIENT_JSON, {"client_id": …, "client_secret": …}; neither is ever printed.

    scripts/google-auth.py CLIENT_JSON OUT
"""

import base64
import hashlib
import http.server
import json
import os
import secrets
import sys
import urllib.parse
import urllib.request

SCOPE = "https://www.googleapis.com/auth/gmail.readonly"
AUTH = "https://accounts.google.com/o/oauth2/v2/auth"
TOKEN = "https://oauth2.googleapis.com/token"


def main() -> None:
    client_path, out_path = sys.argv[1], sys.argv[2]
    with open(client_path) as f:
        client = json.load(f)
    verifier = secrets.token_urlsafe(64)
    challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).rstrip(b"=").decode()
    state = secrets.token_urlsafe(24)
    result: dict[str, str] = {}

    class Handler(http.server.BaseHTTPRequestHandler):
        def do_GET(self) -> None:
            query = dict(urllib.parse.parse_qsl(urllib.parse.urlparse(self.path).query))
            if "code" not in query and "error" not in query:
                self.send_response(404)
                self.end_headers()
                return
            result.update(query)
            self.send_response(200)
            self.send_header("Content-Type", "text/plain; charset=utf-8")
            self.end_headers()
            self.wfile.write(b"Linked. You can close this tab.\n")

        def log_message(self, *args: object) -> None:
            pass

    server = http.server.HTTPServer(("127.0.0.1", 0), Handler)
    redirect = f"http://127.0.0.1:{server.server_port}"
    url = AUTH + "?" + urllib.parse.urlencode(
        {
            "client_id": client["client_id"],
            "redirect_uri": redirect,
            "response_type": "code",
            "scope": SCOPE,
            "access_type": "offline",
            "prompt": "consent",
            "state": state,
            "code_challenge": challenge,
            "code_challenge_method": "S256",
        }
    )
    print(url, flush=True)
    while not result:
        server.handle_request()

    if "error" in result:
        sys.exit(f"Google refused: {result['error']}")
    if result.get("state") != state:
        sys.exit("state mismatch: not our redirect")

    body = urllib.parse.urlencode(
        {
            "code": result["code"],
            "client_id": client["client_id"],
            "client_secret": client["client_secret"],
            "redirect_uri": redirect,
            "grant_type": "authorization_code",
            "code_verifier": verifier,
        }
    ).encode()
    with urllib.request.urlopen(urllib.request.Request(TOKEN, data=body)) as resp:
        tokens = json.load(resp)
    if "refresh_token" not in tokens:
        sys.exit(f"no refresh token in the response; got {sorted(tokens)}")
    if SCOPE not in tokens.get("scope", "").split():
        sys.exit(f"granted scopes lack gmail.readonly: {tokens.get('scope')}")

    fd = os.open(out_path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w") as f:
        json.dump({"refresh_token": tokens["refresh_token"], "scope": tokens["scope"]}, f)
    print(f"refresh token written to {out_path}; scope {tokens['scope']}", flush=True)


if __name__ == "__main__":
    main()
