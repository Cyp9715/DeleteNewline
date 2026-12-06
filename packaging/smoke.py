"""Exercise the published Windows host in a disposable profile directory."""
import argparse
import ctypes
from concurrent.futures import ThreadPoolExecutor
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


def transport(port):
    def call(body, hdr=None, status=200, method="POST", encode_chunked=False):
        conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
        try:
            headers = {"Content-Type": "application/json", **(hdr or {})}
            conn.request(method, "/mcp", body, headers, encode_chunked=encode_chunked)
            response = conn.getresponse()
            data = response.read()
            assert response.status == status, (response.status, data)
            if method == "GET":
                assert response.getheader("Allow") == "POST"
            return json.loads(data) if data else None
        finally:
            conn.close()

    version = rpc(port, "initialize", {"protocolVersion": "unknown"})
    assert version["protocolVersion"] == "2025-11-25"
    assert version["serverInfo"]["version"].startswith("4.0.0")
    assert call(b"{", status=400)["error"]["code"] == -32700
    assert call(encoded({"jsonrpc": "2.0", "method": "notifications/initialized"}), status=202) is None
    call(None, status=405, method="GET")
    # Headers can be rejected before a separately transmitted body arrives.
    with socket.create_connection(("127.0.0.1", port), 5) as split:
        split.sendall(b"POST /mcp HTTP/1.1\r\nHost: localhost\r\nOrigin: https://attacker.example\r\n"
                      b"Content-Type: application/json\r\nContent-Length: 2\r\n\r\n")
        time.sleep(0.01)
        split.sendall(b"{}")
        assert split.recv(512).startswith(b"HTTP/1.1 403")
    for key, value, status in [("Origin", "https://attacker.example", 403), ("Origin", "null", 403),
                               ("Host", "attacker.example", 403), ("MCP-Protocol-Version", "unknown", 400),
                               ("Content-Type", "text/plain", 415)]:
        call(b"{}", {key: value}, status=status)
    ping = {"method": "ping", "jsonrpc": "2.0", "id": "한글"}
    for obj, code in [([], -32600), ({}, -32600), ({**ping, "id": {}}, -32600),
                      ({**ping, "params": []}, -32602), ({**ping, "method": "unknown"}, -32601),
                      ({**ping, "method": "tools/call", "params": {"name": "missing"}}, -32602)]:
        assert call(encoded(obj))["error"]["code"] == code
    assert call([bytes([c]) for c in encoded(ping)], encode_chunked=True)["id"] == "한글"
    print("MCP negotiation, notifications, error codes, loopback checks and split UTF-8 chunks passed.")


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
        hwnd = ctypes.c_void_p(user.FindWindowW(None, "CypSoft.DeleteNewline." + key))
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
        transport(port)
        assert json.loads(settings.read_bytes())["McpEnabled"] is True
        assert tool("get_app_settings")["Theme"] == "Dark"
        tools = {t["name"]: t for t in rpc(port, "tools/list", {})["tools"]}
        assert len(tools) == 14
        assert tools["apply_regex_profile"]["annotations"]["readOnlyHint"]
        assert "description" in tools["upsert_regex_group"]["inputSchema"]["properties"]
        description = "문서와 PDF에서 가져온 문장 정리"
        group = tool("upsert_regex_group", name="초안", description=description)["groupId"]
        assert tool("upsert_regex_group", groupId=group, name="문서")["description"] == description
        tool("assign_regex_group", groupId=group, profileIndices=[0])
        assert tool("get_regex_groups")["groups"][0]["profileIndices"] == [0]
        assert tool("get_regex_profiles")["groups"][0]["description"] == description
        assert cli()["groups"][0]["description"] == description
        before = settings.read_bytes()
        assert cli()["profiles"][0]["groupName"] == "문서"
        result = tool("apply_regex_profile", **request)
        assert result["output"] == "자료 검증 📚" and result == cli(request), result
        ambiguous = {"profileName": "정리", "input": request["input"]}
        tool("apply_regex_profile", fail=True, **ambiguous)
        assert "Ambiguous" in cli(ambiguous, fail=True)["error"]
        assert cli({"profileIndex": 1, "input": request["input"]})["output"] == "자료|검증|📚"
        assert before == settings.read_bytes(), "A read-only call changed the profile store"
        assert tool("get_app_settings")["McpPort"] == port
        tool("upsert_regex_profile", fail=True, index=0, chain=[{"regex": "("}])
        tool("set_app_setting", fail=True, key="McpPort", value=port - 1)
        tool("assign_regex_group", fail=True, groupId=group, profileIndices=[1, 100])
        tool("test_regex_chain", fail=True, profileIndex="oops", index=0, input="a")
        assert before == settings.read_bytes(), "Failed mutations changed the profile store"
        def create(i):
            return tool("upsert_regex_profile", name=f"Test {i}", chain=[])["index"]
        with ThreadPoolExecutor(max_workers=8) as pool:
            assert sorted(pool.map(create, range(12))) == list(range(2, 14))
        assert len(tool("get_regex_profiles")["profiles"]) == 14
        rule = {"profileIndex": 2, "chainIndex": 0}
        tool("insert_regex_chain_item", **rule, regex="(A)(B)", replace="$2$1")
        assert tool("test_regex_chain", profileIndex=2, input="AB")["output"] == "BA"
        tool("update_regex_chain_item", **rule, replace="$1!")
        assert tool("test_regex_chain", index=2, input="AB")["output"] == "A!"
        tool("delete_regex_chain_item", **rule)
        for i in range(13, 1, -1):
            tool("delete_regex_profile", index=i)
        tool("set_app_setting", key="Theme", value="Light")
        print("Concurrent creates, per-rule edits, rejected writes and profile deletion passed.")
        print(f"{len(tools)} MCP tools. Unicode, ambiguity, group membership, CLI parity and read-only use passed.")
    assert cli(request)["output"] == "자료 검증 📚"
    with started(command, port, folder):
        assert tool("apply_regex_profile", **request)["output"] == "자료 검증 📚"
        assert tool("get_regex_groups")["groups"][0]["description"] == description
        assert tool("get_app_settings")["Theme"] == "Light"
        tool("set_app_setting", key="Theme", value="Default")
        assert json.loads(settings.read_bytes())["AppBackgroundRequestedTheme"] == "Default"
        print("Dark by default, Light on restart and System preference saved.")
        tool("upsert_regex_group", groupId=group, name="문서", description="")
        assert cli()["groups"][0]["description"] == ""
        tool("delete_regex_group", groupId=group)
        inventory = cli()
        assert not inventory["groups"] and len(inventory["profiles"]) == 2
        assert all(p["groupId"] is None for p in inventory["profiles"])
        with socket.create_connection(("127.0.0.1", port), 5) as pending:
            pending.sendall(b"POST /mcp HTTP/1.1\r\nHost: localhost\r\n")
            tool("set_app_setting", key="McpEnabled", value=False)
            try:
                assert not pending.recv(1), "Incomplete connection survived MCP shutdown"
            except ConnectionResetError:
                pass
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
