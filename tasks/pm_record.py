#!/usr/bin/env python3
from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

CASES = Path(__file__).resolve().parent.parent / "packages" / "script" / "tests" / "pm_api"
HOST_IN_THE_RECORD = "api.test"
ENVIRONMENT = {"token": "abc-1", "nested": "{{token}}-x", "shared": "environment"}
COLLECTION = {"shared": "collection", "only_collection": "c"}
GLOBALS = {"shared": "global", "only_global": "g"}
NEXT_SCRIPT = "// next script\n"
ADDED_BY_THE_SENDER = {
    "accept",
    "accept-encoding",
    "cache-control",
    "connection",
    "content-length",
    "content-type",
    "host",
    "postman-token",
    "user-agent",
}
FORM_PART = re.compile(r'name="([^"]*)"\r\n(?:[^\r]+\r\n)*\r\n(.*?)\r\n--', re.DOTALL)

RUN_ONE = """
const newman = require(process.argv[1]);
const input = JSON.parse(require('fs').readFileSync(0, 'utf8'));
const out = { tests: [], console: [], error: null, changes: {} };
const show = (value) => {
  if (typeof value === 'string') return value;
  return value !== null && typeof value === 'object' ? JSON.stringify(value) : String(value);
};
const kept = (value) => (value !== null && typeof value === 'object' ? JSON.stringify(value) : String(value ?? (value === null ? 'null' : '')));
const values = (list) => Object.fromEntries(list.all().map(({ key, value }) => [key, kept(value)]));
newman
  .run({ ...input, reporters: [], timeoutScript: 10000 })
  .on('assertion', (_, { assertion, skipped, error }) => {
    const reason = error ? `${error.name}: ${error.message}` : undefined;
    out.tests.push({ name: assertion, verdict: skipped ? 'skipped' : error ? 'failed' : 'passed', reason });
  })
  .on('console', (_, { level, messages }) => out.console.push({ kind: level, text: messages.map(show).join(' ') }))
  .on('exception', (_, { error }) => {
    out.error ??= `${error.name}: ${error.message}`;
  })
  .on('script', (error, { execution }) => {
    if (error) out.error ??= `${error.name}: ${error.message}`;
    if (execution?.collectionVariables) out.changes.collection = values(execution.collectionVariables.values);
    if (execution?.return && 'nextRequest' in execution.return) out.next = execution.return.nextRequest;
  })
  .on('done', (error, summary) => {
    if (error) throw error;
    out.is_skipped = !summary.run.executions.some(({ response }) => response);
    out.changes = {
      collection: values(summary.collection.variables),
      ...out.changes,
      environment: values(summary.environment.values),
      global: values(summary.globals.values),
    };
    process.stdout.write(JSON.stringify(out));
  });
"""


class Server(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, routes: dict):
        super().__init__(("127.0.0.1", 0), Answerer)
        self.routes = routes
        self.seen: list[dict] = []

    @property
    def host(self) -> str:
        return f"127.0.0.1:{self.server_address[1]}"


class Answerer(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def answer(self) -> None:
        body = self.rfile.read(int(self.headers.get("Content-Length", 0))).decode()
        self.server.seen.append(
            {
                "method": self.command,
                "target": self.path,
                "headers": sorted(
                    [name, value] for name, value in self.headers.items() if name.lower() not in ADDED_BY_THE_SENDER
                ),
                "body": FORM_PART.findall(body) if "multipart" in self.headers.get("Content-Type", "") else body,
            }
        )
        route = self.server.routes.get(self.path.split("?")[0], {"echo": True})
        if route.get("echo"):
            headers = {name.lower(): value for name, value in self.headers.items()}
            seen = {"method": self.command, "url": self.path, "headers": headers, "body": body}
            route = {
                "status": 200,
                "reason": "OK",
                "headers": [["Content-Type", "application/json"]],
                "body": json.dumps(seen, ensure_ascii=False),
            }
        content = route["body"].encode()
        self.send_response_only(route["status"], route["reason"])
        for name, value in route["headers"]:
            self.send_header(name, value)
        if route["status"] != 204:
            self.send_header("Content-Length", str(len(content)))
        self.end_headers()
        self.wfile.write(content)

    do_GET = do_POST = do_PUT = do_PATCH = answer

    def log_message(self, *_: object) -> None:
        pass


def variables(values: dict[str, str]) -> list[dict[str, str]]:
    return [{"key": key, "value": value} for key, value in values.items()]


def newman_input(name: str, script: str, case: dict, host: str) -> dict:
    is_before = name.startswith("before-")
    path = case.get("path", "/echo" if is_before else "/order")
    request = {
        "method": case.get("method", "GET"),
        "url": f"http://{{{{host}}}}{path}?status=pending&empty=",
        "header": [{"key": "X-One", "value": "1"}, {"key": "X-Gone", "value": "x"}],
    }
    if "body" in case:
        request["body"] = case["body"]
    *of_the_collection, of_the_request = [
        {"listen": "prerequest" if is_before else "test", "script": {"exec": part.split("\n")}}
        for part in script.split(NEXT_SCRIPT)
    ]
    item = {"name": "Get order", "request": request, "event": [of_the_request]}
    return {
        "collection": {
            "info": {
                "name": "Shop",
                "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json",
            },
            "item": [{"name": "Orders", "item": [item]}],
            "event": of_the_collection,
            "variable": variables(COLLECTION),
        },
        "environment": {"name": "dev", "values": variables({"host": host, **ENVIRONMENT})},
        "globals": {"values": variables(GLOBALS)},
    }


def changes(before: dict[str, str], after: dict[str, str]) -> dict[str, str | None]:
    changed: dict[str, str | None] = {key: value for key, value in after.items() if before.get(key) != value}
    return changed | {key: None for key in before if key not in after}


def record_of(name: str, script: str, case: dict, server: Server, newman: Path) -> dict:
    server.seen.clear()
    given = newman_input(name, script, case, server.host)
    result = subprocess.run(
        ["node", "--unhandled-rejections=none", "-e", RUN_ONE, str(newman)],
        input=json.dumps(given),
        stdout=subprocess.PIPE,
        check=True,
        encoding="utf-8",
        timeout=60,
    )
    record = json.loads(result.stdout)
    levels = {"environment": {"host": server.host, **ENVIRONMENT}, "collection": COLLECTION, "global": GLOBALS}
    record["changes"] = {
        level: changed for level, held in levels.items() if (changed := changes(held, record["changes"][level]))
    }
    record["console"] = [line for line in record["console"] if not line["text"].startswith('Using "')]
    if name.startswith("before-"):
        record["request"] = server.seen[-1] if server.seen else None
    else:
        del record["is_skipped"]
    if "on_purpose" in case:
        record["on_purpose"] = case["on_purpose"]
    return json.loads(json.dumps(record).replace(server.host, HOST_IN_THE_RECORD))


def main() -> int:
    parser = argparse.ArgumentParser(description="Record what Newman makes of the scripts of the pm_api test.")
    parser.add_argument("newman", type=Path, help="a folder where 'npm install newman' ran")
    newman = parser.parse_args().newman.resolve() / "node_modules" / "newman"
    if not newman.is_dir():
        print(f"pm-record: there is no Newman in {newman}", file=sys.stderr)
        return 1
    version = json.loads((newman / "package.json").read_text(encoding="utf-8"))["version"]
    cases = json.loads((CASES / "cases.json").read_text(encoding="utf-8"))
    server = Server(json.loads((CASES / "server.json").read_text(encoding="utf-8")))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    records = {}
    for path in sorted((CASES / "cases").glob("*.js")):
        case = cases.get(path.stem, {})
        records[path.stem] = record_of(path.stem, path.read_text(encoding="utf-8"), case, server, newman)
    server.shutdown()
    made = {"newman": version, "cases": records}
    text = json.dumps(made, ensure_ascii=False, indent=2) + "\n"
    (CASES / "record.json").write_text(text, encoding="utf-8")
    print(f"pm-record: {len(records)} scripts with Newman {version}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
