"""Exercise the published Windows host in a disposable profile directory."""
import argparse
import ctypes
from contextlib import contextmanager
import hashlib
import http.client
import json
from pathlib import Path
import socket
import subprocess
import tempfile
import time


def encoded(obj):
    return json.dumps(obj, ensure_ascii=False).encode("utf-8")


def rpc(port, method, params):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        conn.request("POST", "/mcp", encoded({"jsonrpc": "2.0", "id": 1,
                     "method": method, "params": params}), {"Content-Type": "application/json"})
        response = conn.getresponse()
        body = json.loads(response.read())
        assert response.status == 200 and "result" in body, body
        return body["result"]
    finally:
        conn.close()


@contextmanager
def started(command, port, folder):
    process = subprocess.Popen(command, creationflags=subprocess.CREATE_NO_WINDOW)
    try:
        for _ in range(100):
            assert process.poll() is None, "The isolated host stopped before startup"
            try:
                rpc(port, "ping", {})
                break
            except OSError:
                time.sleep(0.1)
        else:
            raise TimeoutError("The loopback endpoint did not start")
        yield
    finally:
        # Only post WM_CLOSE to the process that this test created.
        key = hashlib.sha256(str(folder).upper().encode()).hexdigest()[:16].upper()
        user = ctypes.windll.user32
        user.FindWindowW.restype = ctypes.c_void_p
        hwnd = ctypes.c_void_p(user.FindWindowW("Static", "CypSoft.DeleteNewline." + key))
        owner = ctypes.c_ulong()
        if hwnd and user.GetWindowThreadProcessId(hwnd, ctypes.byref(owner)) and owner.value == process.pid:
            user.PostMessageW(hwnd, 0x0010, 0, 0)
        try:
            assert process.wait(timeout=6) == 0
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
            raise


def smoke(exe, folder):
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    settings = folder / "Settings.json"
    command = [str(exe), "--data-dir", str(folder)]
    profiles = [{"HotkeyName": "정리", "Hotkey": {"Modifiers": 0, "Key": 0},
                 "RegexChain": {"ChainItems": [{"RegexExpression": r"[\r\n]+", "Replace": sep}]},
                 "InputText": "unchanged"} for sep in (" ", "|")]
    settings.write_bytes(encoded({"StartOnTray": True, "McpPort": port,
                                  "Notification": False, "RegexCollection": profiles}))

    def tool(tool_name, fail=False, **args):
        result = rpc(port, "tools/call", {"name": tool_name, "arguments": args})
        assert bool(result.get("isError")) == fail, result
        return None if fail else result["structuredContent"]

    def cli(request=None, fail=False):
        result = subprocess.run(command + ["--profiles" if request is None else "--transform"],
                                input=encoded(request), capture_output=True, timeout=10,
                                creationflags=subprocess.CREATE_NO_WINDOW)
        assert result.returncode == (2 if fail else 0), result
        return json.loads(result.stdout)

    request = {"profileName": "정리", "groupName": "문서", "input": "자료\r\n검증\n📚"}
    with started(command, port, folder):
        assert json.loads(settings.read_bytes())["McpEnabled"] is True
        tools = {t["name"]: t for t in rpc(port, "tools/list", {})["tools"]}
        assert tools["apply_regex_profile"]["annotations"]["readOnlyHint"]
        group = tool("upsert_regex_group", name="문서")["groupId"]
        tool("assign_regex_group", groupId=group, profileIndices=[0])
        assert tool("get_regex_groups")["groups"][0]["profileIndices"] == [0]
        before = settings.read_bytes()
        assert cli()["profiles"][0]["groupName"] == "문서"
        result = tool("apply_regex_profile", **request)
        assert result["output"] == "자료 검증 📚" and result == cli(request), result
        ambiguous = {"profileName": "정리", "input": request["input"]}
        tool("apply_regex_profile", fail=True, **ambiguous)
        assert "Ambiguous" in cli(ambiguous, fail=True)["error"]
        assert cli({"profileIndex": 1, "input": request["input"]})["output"] == "자료|검증|📚"
        assert before == settings.read_bytes(), "A read-only call changed the profile store"
        print(f"{len(tools)} MCP tools. Unicode, ambiguity, group membership, CLI parity and read-only use passed.")
    assert cli(request)["output"] == "자료 검증 📚"
    with started(command, port, folder):
        assert tool("apply_regex_profile", **request)["output"] == "자료 검증 📚"
        tool("delete_regex_group", groupId=group)
        inventory = cli()
        assert not inventory["groups"] and len(inventory["profiles"]) == 2
        assert all(p["groupId"] is None for p in inventory["profiles"])
        tool("set_app_setting", key="McpEnabled", value=False)
        for _ in range(40):
            try:
                with socket.create_connection(("127.0.0.1", port), 5):
                    time.sleep(0.05)
            except ConnectionRefusedError:
                break
        else:
            raise AssertionError("Listener was left running after MCP was disabled")
    assert json.loads(settings.read_bytes())["McpEnabled"] is False
    assert cli({"input": "ab", "chain": [{"regex": "(a)(b)", "replace": "$2$1"}]})["output"] == "ba"
    print("Restart, group deletion, MCP shutdown and offline replacement passed.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("--temp", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=args.temp) as scratch:
        smoke(args.exe.resolve(strict=True), Path(scratch).resolve())
