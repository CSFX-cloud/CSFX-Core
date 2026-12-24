import json
import ssl
import urllib.error
import urllib.request

from . import settings as paths

TIMEOUT_SECONDS = 20


class PatroniError(Exception):
    pass


def request(method: str, path: str, body: dict | None = None) -> str:
    context = ssl.create_default_context(cafile=str(paths.CA_FILE))
    context.load_cert_chain(str(paths.CERTIFICATE_FILE), str(paths.KEY_FILE))
    call = urllib.request.Request(
        f"https://localhost:{paths.PATRONI_PORT}{path}",
        method=method,
        data=None if body is None else json.dumps(body).encode(),
        headers={"Content-Type": "application/json"},
    )
    try:
        with urllib.request.urlopen(call, context=context, timeout=TIMEOUT_SECONDS) as response:
            return response.read().decode()
    except urllib.error.HTTPError as error:
        raise PatroniError(error.read().decode().strip() or f"patroni answered {error.code}") from error
    except OSError as error:
        raise PatroniError("patroni is not reachable") from error


def cluster() -> dict:
    return json.loads(request("GET", "/cluster"))


def is_synchronous() -> bool:
    return bool(json.loads(request("GET", "/config")).get("synchronous_mode"))


def leader(state: dict) -> str | None:
    return next((member["name"] for member in state["members"] if member["role"] == "leader"), None)


def is_leader(node: str) -> bool:
    try:
        return leader(cluster()) == node
    except PatroniError:
        return False
