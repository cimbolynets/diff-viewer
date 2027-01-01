"""A language server for the tests: answers from a table, and writes down what it is told.

fake_server.py TABLE LOG NAME ENCODING
"""

import json
import os
import sys

table_path, log_path, name, encoding = sys.argv[1:]


def read():
    size = 0
    while (line := sys.stdin.buffer.readline()) not in (b"\r\n", b""):
        key, value = line.split(b":")
        if key == b"Content-Length":
            size = int(value)
    return json.loads(sys.stdin.buffer.read(size)) if size else None


def send(**message):
    body = json.dumps({"jsonrpc": "2.0", **message}).encode()
    sys.stdout.buffer.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
    sys.stdout.buffer.flush()


modified = 0
while (message := read()) is not None:
    with open(log_path, "a") as log:
        log.write(json.dumps(message) + "\n")
    method, id = message.get("method"), message.get("id")
    with open(table_path) as f:
        table = json.load(f)
    if method == "initialize":
        send(id=id, result={
            "capabilities": {"positionEncoding": encoding, "textDocumentSync": {"openClose": True, "change": 2}},
            "serverInfo": {"name": name},
        })
    elif method == "initialized":
        send(id="settings", method="workspace/configuration", params={"items": [{"section": "a"}, {"section": "b"}]})
        send(id="edit", method="workspace/applyEdit", params={"edit": {}})
        send(method="$/progress", params={"token": 1, "value": {"kind": "begin", "title": "Indexing", "percentage": 0}})
        send(method="$/progress", params={"token": 1, "value": {"kind": "report", "percentage": 43}})
        if "message" in table:
            sys.stderr.write("ERROR " + "x" * 200 + "error: no manifest\n --> here\n")
            sys.stderr.flush()
        if name == "rust-analyzer":
            send(method="experimental/serverStatus", params={"health": "ok", "quiescent": False})
            send(method="experimental/serverStatus", params={"health": table.get("health", "ok"), "quiescent": True, "message": table.get("message")})
            with open(log_path, "a") as log:
                log.write('{"method": "quiescent"}\n')
    elif method == "shutdown":
        send(id=id, result=None)
    elif method == "exit":
        break
    elif id is not None and method in table:
        if table.get("slow"):
            import subprocess
            import time
            helper = subprocess.Popen(["/bin/sleep", "5"], stdout=subprocess.DEVNULL, stdin=subprocess.DEVNULL)
            with open(log_path + ".pid", "w") as f:
                f.write(str(helper.pid))
            time.sleep(2)
        if table.get("crash"):
            sys.stderr.write("reading\n\npanicked at src/main.rs:1\n")
            sys.stderr.flush()
            os._exit(1)
        if modified < table.get("modified", 0):
            modified += 1
            send(id=id, error={"code": -32801, "message": "content modified"})
        elif "error" in table:
            send(id=id, error={"code": -32603, "message": table["error"]})
        else:
            send(id=id, result=table[method])
