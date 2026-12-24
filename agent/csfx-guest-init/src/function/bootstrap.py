import base64
import importlib
import json
import os
import signal
import sys
import traceback
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import parse_qsl, urlsplit

TASK_ROOT = "/var/task"
REQUEST_ID_HEADER = "x-csfx-request-id"


def load_handler(value):
    module_name, _, function_name = value.rpartition(".")
    sys.path.insert(0, TASK_ROOT)
    handler = getattr(importlib.import_module(module_name.replace("/", ".")), function_name)
    if not callable(handler):
        raise TypeError(f"handler {value} is not callable")
    return handler


def to_event(request, body):
    url = urlsplit(request.path)
    try:
        text, binary = body.decode("utf-8"), False
    except UnicodeDecodeError:
        text, binary = base64.b64encode(body).decode("ascii"), True
    return {
        "method": request.command,
        "path": url.path,
        "query": dict(parse_qsl(url.query, keep_blank_values=True)),
        "headers": {name.lower(): value for name, value in request.headers.items()},
        "body": text,
        "isBase64Encoded": binary,
    }


def to_response(result):
    if result is None:
        return 204, {}, b""
    if isinstance(result, dict) and isinstance(result.get("statusCode"), int):
        body = result.get("body") or ""
        text = body if isinstance(body, str) else json.dumps(body)
        encoded = result.get("isBase64Encoded", False)
        payload = base64.b64decode(text) if encoded else text.encode("utf-8")
        return result["statusCode"], result.get("headers") or {}, payload
    return 200, {"content-type": "application/json"}, json.dumps(result).encode("utf-8")


class Request(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    handler = None

    def log_message(self, format, *args):
        return

    def respond(self):
        try:
            body = self.rfile.read(int(self.headers.get("content-length", 0)))
            context = {"requestId": self.headers.get(REQUEST_ID_HEADER)}
            status, headers, payload = to_response(type(self).handler(to_event(self, body), context))
        except Exception:
            traceback.print_exc()
            status, headers = 502, {"content-type": "application/json"}
            payload = json.dumps({"error": "the function raised an error"}).encode("utf-8")
        sys.stdout.flush()
        self.send_response(status)
        for name, value in headers.items():
            if name.lower() != "content-length":
                self.send_header(name, str(value))
        if status != 204:
            self.send_header("content-length", str(len(payload)))
        self.end_headers()
        if self.command != "HEAD" and status != 204:
            self.wfile.write(payload)

    do_GET = do_HEAD = do_POST = do_PUT = do_PATCH = do_DELETE = do_OPTIONS = respond


signal.signal(signal.SIGTERM, lambda *_: os._exit(0))
Request.handler = staticmethod(load_handler(os.environ["CSFX_FUNCTION_HANDLER"]))
HTTPServer(("127.0.0.1", int(os.environ["PORT"])), Request).serve_forever()
