"""Exercise the published Windows host in a disposable profile directory."""
import argparse
import ctypes
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import hashlib
import http.client
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import tempfile
import time


def encoded(obj):
    return json.dumps(obj, ensure_ascii=False).encode("utf-8")


def rpc(port, method, params, path="/mcp", *, invalid=False, chunked=False):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        data = encoded({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
        payload = iter([data[:30], data[30:]]) if chunked else data
        conn.request("POST", path, payload, {"Content-Type": "application/json"}, encode_chunked=chunked)
        response = conn.getresponse()
        body = json.loads(response.read())
        assert response.status == 200, body
        if invalid:
            assert body["error"]["code"] == -32602, body
            return body["error"]
        assert "result" in body, body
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
    assert version["serverInfo"]["version"].startswith("4.0.4")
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
def started(command, port, folder, env):
    process = subprocess.Popen(command, env=env, creationflags=subprocess.CREATE_NO_WINDOW)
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


def text_only(port, request, full_catalog):
    path = "/mcp/text"
    info = rpc(port, "initialize", {"protocolVersion": "2025-11-25"}, path)
    assert "Read-only" in info["instructions"]
    tools = rpc(port, "tools/list", {}, path)["tools"]
    assert {t["name"] for t in tools} == {"apply_regex_profile", "get_regex_profiles", "test_regex_chain"}
    assert len(tools) == 3 and all(t["annotations"]["readOnlyHint"] for t in tools)
    for t in tools:
        full = full_catalog[t["name"]]["inputSchema"]["properties"]
        assert set(t["inputSchema"]["properties"]) <= set(full)

    def call(name, invalid=False, chunked=False, fail=False, **args):
        result = rpc(port, "tools/call", {"name": name, "arguments": args},
                     path, invalid=invalid, chunked=chunked)
        if invalid:
            return result
        assert bool(result.get("isError")) == fail, result
        if not fail:
            assert json.loads(result["content"][0]["text"]) == result["structuredContent"]
            return result["structuredContent"]

    # A client can connect without a skill and use the defaults.
    result = call("get_regex_profiles", query="pdf")
    assert len(result["profiles"]) == 1 and result["profiles"][0]["groupName"] == "문서"
    assert result["profiles"][0]["index"] == 0
    assert not call("get_regex_profiles", query="unchanged")["profiles"]
    assert call("get_regex_profiles", query="정리") == call("get_regex_profiles", summary=True)
    assert b"unchanged" not in encoded(result)
    assert all(k not in result["profiles"][0] for k in ("inputText", "chain", "hotkey"))
    assert call("apply_regex_profile", **request)["output"] == "자료 검증 📚"
    call("apply_regex_profile", input="abc", profileName="정리", fail=True)
    call("apply_regex_profile", invalid=True, input="abc", profileIndex=0)
    assert call("apply_regex_profile", input="A\r\nB", profileIndex=1,
                expectedRevision=result["revision"])["output"] == "A|B"
    for text, regex, replace, expected in [
        ("A 2026/12/07, B 2026-12-08", r"\b(\d{4})/(\d{2})/(\d{2})\b", "$1-$2-$3",
         "A 2026-12-07, B 2026-12-08"),
        ("first\r\nline\r\n\r\nnext", r"(?<![\r\n])(?:\r\n|\n|\r)(?![\r\n])", " ", "first line\r\n\r\nnext"),
        ("한글😀", ".", "", ""),
        ("keep this", "absent", "", "keep this"),
    ]:
        assert call("test_regex_chain", input=text, chain=[{"regex": regex, "replace": replace}]) == {"output": expected}
    call("get_regex_profiles", invalid=True, summary=False)
    call("test_regex_chain", invalid=True, input="data", chain=[{"regex": "."}])
    call("test_regex_chain", invalid=True, input="data", chain=[{"regex": ".", "replace": ""}], outputOnly=False)
    call("delete_regex_profile", invalid=True, index=0)
    call("set_app_setting", invalid=True, chunked=True, key="Theme", value="Light")
    call("upsert_regex_profile", invalid=True, index=0, comment="wrong")
    assert call("get_regex_profiles", chunked=True)["revision"] == result["revision"]
    print("Text endpoint: compact search, exact output, protected indices, rejected writes and chunked requests passed.")


def first_install(exe, folder):
    home = folder / "first-install"
    local = home / "Local"
    env = dict(os.environ, USERPROFILE=str(home), LOCALAPPDATA=str(local))
    settings = local / "CypSoft" / "DeleteNewline" / "Settings.json"

    def run(option, body=None):
        return subprocess.run([str(exe), option], env=env, check=True, timeout=10,
                              input=encoded(body) if body else b"", capture_output=True,
                              creationflags=subprocess.CREATE_NO_WINDOW).stdout

    # The MSI setup action must work before the first desktop launch.
    run("--init-settings")
    saved = settings.read_bytes()
    defaults = json.loads(saved)
    assert defaults["Notification"] is True and defaults["NotificationSound"] is False
    assert defaults["StartOnTray"] is False and defaults["TopMost"] is False
    assert defaults["AppBackgroundRequestedTheme"] == "Dark"
    assert defaults["McpEnabled"] is True and defaults["McpPort"] == 39333
    region = ctypes.create_unicode_buffer(4)
    ctypes.windll.kernel32.GetUserDefaultGeoName(region, len(region))
    assert defaults["Localization"] == ("ko-KR" if region.value == "KR" else "en-US")
    profiles = defaults["RegexCollection"]
    assert len(profiles) == 1
    assert profiles[0]["HotkeyName"] == ("줄바꿈 정리" if region.value == "KR" else "Remove line breaks")
    assert profiles[0]["Hotkey"] == {"Modifiers": 2, "Key": 112}
    assert profiles[0]["RegexChain"]["ChainItems"] == [{"RegexExpression": r"\R+", "Replace": " "}]
    source = "첫째\r\n둘째\n\n셋째\r넷째\u2028\u2029다섯째\v\f\u0085끝  📚"
    result = json.loads(run("--transform", {"profileIndex": 0, "input": source}))
    assert result["output"] == "첫째 둘째 셋째 넷째 다섯째 끝  📚"
    agent_profile = encoded({"RegexCollection": [{"HotkeyName": "AI preset", "InputText": "원본"}]})
    for existing in (saved, agent_profile, b'{"RegexCollection":[]}', b'{"Notification":false}', b'{'):
        settings.write_bytes(existing)
        run("--init-settings")
        assert settings.read_bytes() == existing
    print("Fresh install defaults and regional Alt+F1 preset passed. Existing settings preserved.")


def skill_delivery(exe, folder):
    source = exe.parent / "Skill"
    if not source.is_dir():  # A standalone cargo build has no packaged assets.
        return
    home = folder / "isolated-user"
    home.mkdir()
    env = dict(os.environ, USERPROFILE=str(home), LOCALAPPDATA=str(home / "Local"))
    paths = [home / root / "skills" / "delete-newline" for root in (".agents", ".claude")]
    retired = [home / root / "skills" / "delete-newline" for root in (".copilot", ".config/opencode")]

    def install():
        subprocess.run([str(exe), "--install-skill"], env=env, check=True, timeout=10,
                       creationflags=subprocess.CREATE_NO_WINDOW)

    install()
    assert not (home / ".copilot").exists() and not (home / ".config").exists()
    # Recreate the four-copy preview and make sure an upgrade only retires
    # exact duplicates, without touching other skills or user additions.
    for dest in retired:
        shutil.copytree(source, dest)
        (dest.parent / "other-skill").mkdir()
    install()
    for dest in retired:
        assert not dest.exists() and (dest.parent / "other-skill").is_dir()
        shutil.copytree(source, dest)
    (retired[0] / "SKILL.md").write_text("My guide", encoding="utf-8")
    (retired[1] / "notes.txt").write_text("My notes", encoding="utf-8")
    install()
    assert (retired[0] / "SKILL.md").read_text(encoding="utf-8") == "My guide"
    assert (retired[1] / "notes.txt").read_text(encoding="utf-8") == "My notes"
    assert all((dest / "Invoke-DeleteNewline.ps1").is_file() for dest in retired)
    for dest in paths:
        for name in ("SKILL.md", "Invoke-DeleteNewline.ps1"):
            assert (dest / name).read_bytes() == (source / name).read_bytes()
    edited = paths[1] / "SKILL.md"
    edited.write_text("Custom instructions", encoding="utf-8")
    install()
    assert edited.read_text(encoding="utf-8") == "Custom instructions"
    print("Shared and Claude skills installed. Untouched duplicates retired and user files preserved.")


def smoke(exe, folder):
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    # Exercise the normal installed desktop path without reading or writing the
    # account's actual catalog or skills. Only the agent CLI accepts --data-dir.
    home = folder / "desktop-user"
    local = home / "AppData" / "Local"
    env = dict(os.environ, USERPROFILE=str(home), LOCALAPPDATA=str(local))
    data = local / "CypSoft" / "DeleteNewline"
    data.mkdir(parents=True)
    settings = data / "Settings.json"
    command = [str(exe)]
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
                                env=env, input=encoded(request), capture_output=True, timeout=10,
                                creationflags=subprocess.CREATE_NO_WINDOW)
        assert result.returncode == (2 if fail else 0), result
        return json.loads(result.stdout)

    request = {"profileName": "정리", "groupName": "문서", "input": "자료\r\n검증\n📚"}
    with started(command, port, data, env):
        transport(port)
        assert json.loads(settings.read_bytes())["McpEnabled"] is True
        assert tool("get_app_settings")["Theme"] == "Dark"
        assert tool("get_app_settings")["NotificationSound"] is False
        tools = {t["name"]: t for t in rpc(port, "tools/list", {})["tools"]}
        assert len(tools) == 16
        assert "hotkey" not in tools["upsert_regex_profile"]["inputSchema"]["properties"]
        assert tools["apply_regex_profile"]["annotations"]["readOnlyHint"]
        assert "description" in tools["upsert_regex_group"]["inputSchema"]["properties"]
        description = "문서와 PDF에서 가져온 문장 정리"
        group = tool("upsert_regex_group", name="초안", description=description)["groupId"]
        renamed = tool("upsert_regex_group", groupId=group, name="문서")
        assert renamed["description"] == description
        listed = tool("get_regex_profiles", summary=True)
        tool("assign_regex_group", groupId=group, profileIndices=[0], expectedRevision=listed["revision"])
        assert tool("get_regex_groups")["groups"][0]["profileIndices"] == [0]
        assert tool("get_regex_profiles")["groups"][0]["description"] == description
        assert cli()["groups"][0]["description"] == description
        before = settings.read_bytes()
        assert tool("get_app_settings")["McpTextEndpoint"] == f"http://127.0.0.1:{port}/mcp/text"
        text_only(port, request, tools)
        assert before == settings.read_bytes()
        assert tool("get_regex_profiles", summary=True, query="pDf")["profiles"][0]["groupName"] == "문서"
        assert cli()["profiles"][0]["groupName"] == "문서"
        catalog = tool("get_regex_profiles", summary=True)
        revision = catalog["revision"]
        assert revision == tool("get_regex_groups")["revision"]
        assert [p["index"] for p in catalog["profiles"]] == [0, 1]
        assert b"unchanged" not in encoded(catalog)
        assert all("chain" not in p and "inputText" not in p for p in catalog["profiles"])
        details = tool("get_regex_profiles", profileIndex=0, expectedRevision=revision)
        assert len(details["profiles"]) == 1 and details["profiles"][0]["inputText"] == "unchanged"
        assert "hotkey" not in details["profiles"][0]
        assert tool("test_regex_chain", input="A", chain=[{"regex": "A"}], outputOnly=True) == {"output": ""}
        assert tool("apply_regex_profile", expectedRevision=revision, **request) == cli(request)
        result = tool("apply_regex_profile", **request)
        assert result["output"] == "자료 검증 📚" and result == cli(request), result
        ambiguous = {"profileName": "정리", "input": request["input"]}
        tool("apply_regex_profile", fail=True, **ambiguous)
        assert "Ambiguous" in cli(ambiguous, fail=True)["error"]
        assert cli({"profileIndex": 1, "input": request["input"]})["output"] == "자료|검증|📚"
        assert before == settings.read_bytes(), "A read-only call changed the profile store"
        assert tool("get_app_settings")["McpPort"] == port
        tool("upsert_regex_profile", fail=True, index=0, chain=[{"regex": "("}], expectedRevision=revision)
        tool("set_app_setting", fail=True, key="McpPort", value=port - 1)
        tool("assign_regex_group", fail=True, groupId=group, profileIndices=[1, 100], expectedRevision=revision)
        tool("test_regex_chain", fail=True, profileIndex="oops", index=0, input="a")
        tool("test_regex_chain", fail=True, profileIndex=0, chain=[], input="a")
        assert before == settings.read_bytes(), "Failed mutations changed the profile store"
        assert tool("get_regex_profiles", summary=True)["revision"] == revision
        # Two agents read the same snapshot. Exactly one edit may win.
        def guarded_edit(i):
            return rpc(port, "tools/call", {"name": "upsert_regex_profile", "arguments": {
                "index": 0, "comment": f"writer {i}", "expectedRevision": revision}})
        with ThreadPoolExecutor(max_workers=2) as pool:
            results = list(pool.map(guarded_edit, range(2)))
        assert sorted(result["isError"] for result in results) == [False, True]
        assert "Catalog changed" in next(r for r in results if r["isError"])["content"][0]["text"]
        fresh = tool("get_regex_profiles", summary=True)["revision"]
        assert fresh != revision
        assert "revision" not in json.loads(settings.read_bytes())
        stable = settings.read_bytes()
        tool("delete_regex_profile", fail=True, index=0, expectedRevision=revision)
        tool("apply_regex_profile", fail=True, profileIndex=0, input="a", expectedRevision=revision)
        tool("assign_regex_group", fail=True, profileIndices=[0], groupId=None, expectedRevision=revision)
        tool("update_regex_chain_item", fail=True, profileIndex=0, chainIndex=0,
             replace="x", expectedRevision=revision)
        assert stable == settings.read_bytes()
        print("Compact discovery, scoped reads, output-only calls and competing guarded edits passed.")

        def create(i):
            return tool("upsert_regex_profile", name=f"Test {i}", chain=[])["index"]
        with ThreadPoolExecutor(max_workers=8) as pool:
            assert sorted(pool.map(create, range(12))) == list(range(2, 14))
        listed = tool("get_regex_profiles", summary=True)
        assert len(listed["profiles"]) == 14
        rule = {"profileIndex": 2, "chainIndex": 0}
        inserted = tool("insert_regex_chain_item", **rule, regex="(A)(B)", replace="$2$1",
                        expectedRevision=listed["revision"])
        assert tool("test_regex_chain", profileIndex=2, input="AB")["output"] == "BA"
        edited = tool("update_regex_chain_item", **rule, replace="$1!", expectedRevision=inserted["revision"])
        assert tool("test_regex_chain", index=2, input="AB")["output"] == "A!"
        tool("delete_regex_chain_item", **rule, expectedRevision=edited["revision"])
        # Deleting a preceding row moves another profile into the old index.
        catalog = tool("get_regex_profiles", summary=True)
        target = catalog["profiles"][3]["name"]
        tool("delete_regex_profile", index=2, expectedRevision=catalog["revision"])
        tool("apply_regex_profile", fail=True, profileIndex=3, input="X",
             expectedRevision=catalog["revision"])
        tool("delete_regex_profile", fail=True, index=3, expectedRevision=catalog["revision"])
        assert tool("apply_regex_profile", profileName=target, input="X")["profileIndex"] == 2
        # Another row occupies the old index. An omitted version must never
        # bypass the conflict, even if a caller ignores tools/list.
        shifted = tool("get_regex_profiles", summary=True)
        assert shifted["profiles"][3]["name"] == catalog["profiles"][4]["name"]
        stored = settings.read_bytes()
        error = rpc(port, "tools/call", {"name": "delete_regex_profile", "arguments": {"index": 3}}, invalid=True)
        assert "expectedRevision" in error["message"] and "get_regex_profiles" in error["message"]
        tool("upsert_regex_profile", fail=True, index=3, name="wrong")
        assert tool("get_regex_profiles", summary=True) == shifted
        assert settings.read_bytes() == stored
        chosen = next(p for p in shifted["profiles"] if p["name"] == target)
        tool("delete_regex_profile", index=chosen["index"], expectedRevision=shifted["revision"])
        remaining = tool("get_regex_profiles", summary=True)
        assert remaining["profiles"][2]["name"] == catalog["profiles"][4]["name"]
        assert not any(p["name"] == target for p in remaining["profiles"])
        print("Missing and stale revisions blocked, reselected target deleted and adjacent profile preserved.")
        rev = remaining["revision"]
        for i in range(len(remaining["profiles"]) - 1, 1, -1):
            rev = tool("delete_regex_profile", index=i, expectedRevision=rev)["revision"]
        # The editor and the full MCP route share one persistent ordering.
        created = tool("upsert_regex_group", name="Workflow")
        workflow = created["groupId"]
        assert tool("get_regex_groups")["rootOrder"] == [1, group, workflow]
        temp = tool("upsert_regex_profile", name="Pipeline", groupId=workflow,
                    chain=[{"regex": "A", "replace": "B"}, {"regex": "B", "replace": "C"}],
                    expectedRevision=created["revision"])
        assert "hotkey" not in temp["profile"]
        reordered = tool("move_regex_chain_item", profileIndex=temp["index"], chainIndex=1,
                         toIndex=0, expectedRevision=temp["revision"])
        assert reordered["chainIndex"] == 0
        assert tool("apply_regex_profile", profileName="Pipeline", input="A")["output"] == "B"
        moved = tool("move_regex_card", card=workflow, target=group, after=False,
                     expectedRevision=reordered["revision"])
        assert moved["rootOrder"] == [1, workflow, group], moved
        assert tool("get_regex_groups")["revision"] == moved["revision"]
        tool("delete_regex_group", fail=True, groupId=workflow, deleteProfiles=True)
        tool("delete_regex_group", fail=True, groupId=workflow, deleteProfiles=True,
             expectedRevision=reordered["revision"])
        assert tool("get_regex_groups")["rootOrder"] == moved["rootOrder"]
        settings_revision = tool("get_app_settings")["revision"]
        assert settings_revision == moved["revision"]
        updated = tool("set_app_setting", key="Theme", value="Light", expectedRevision=settings_revision)
        tool("set_app_setting", fail=True, key="Theme", value="Dark", expectedRevision=settings_revision)
        assert tool("get_app_settings")["revision"] == updated["revision"]
        tool("set_app_setting", key="NotificationSound", value=True, expectedRevision=updated["revision"])
        prior_session = tool("get_regex_profiles", summary=True)["revision"]
        print("Concurrent creates, per-rule edits, rejected writes and profile deletion passed.")
        print(f"{len(tools)} MCP tools. Unicode, ambiguity, group membership, CLI parity and read-only use passed.")
    assert cli(request)["output"] == "자료 검증 📚"
    with started(command, port, data, env):
        tool("delete_regex_profile", fail=True, expectedRevision=prior_session, index=0)
        restored = tool("get_regex_groups")
        assert restored["rootOrder"] == [1, workflow, group]
        assert tool("apply_regex_profile", profileName="Pipeline", input="A")["output"] == "B"
        removed = tool("delete_regex_group", groupId=workflow, deleteProfiles=True,
                       expectedRevision=restored["revision"])
        assert removed["deletedProfileCount"] == 1
        assert tool("get_regex_groups")["rootOrder"] == [1, group]
        assert not tool("get_regex_profiles", query="Pipeline")["profiles"]
        print("Card and rule order survived restart. Guarded group deletion removed only its members.")
        assert tool("apply_regex_profile", **request)["output"] == "자료 검증 📚"
        assert tool("get_regex_groups")["groups"][0]["description"] == description
        assert tool("get_app_settings")["Theme"] == "Light"
        restored_settings = tool("get_app_settings")
        assert restored_settings["NotificationSound"] is True and restored_settings["Notification"] is False
        assert restored_settings["NotificationMode"] == "Off"
        tool("set_app_setting", key="NotificationSound", value=False, expectedRevision=restored_settings["revision"])
        assert json.loads(settings.read_bytes())["NotificationSound"] is False
        current = tool("get_app_settings")
        for mode, enabled, sound in (("Sound", True, True), ("Off", False, False), ("Silent", True, False)):
            update = tool("set_app_setting", key="NotificationMode", value=mode,
                          expectedRevision=current["revision"])
            current = tool("get_app_settings")
            assert current["revision"] == update["revision"] and current["NotificationMode"] == mode
            for snapshot in (current, json.loads(settings.read_bytes())):
                assert snapshot["Notification"] is enabled and snapshot["NotificationSound"] is sound
        tool("set_app_setting", fail=True, key="NotificationMode", value="invalid",
             expectedRevision=current["revision"])
        assert tool("get_app_settings") == current
        print("Legacy notification preferences, all three modes and rejected updates passed.")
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
        exe = args.exe.resolve(strict=True)
        folder = Path(scratch).resolve()
        first_install(exe, folder)
        smoke(exe, folder)
        skill_delivery(exe, folder)
