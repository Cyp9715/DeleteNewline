"""Exercise a real read-only MCP session without a desktop or TCP port."""
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import threading


def check(exe, folder):
    guide = exe.parent / "Skill" / "SKILL.md"
    if not guide.exists():
        guide = Path(__file__).resolve().parents[1] / "skill" / "DeleteNewline" / "SKILL.md"
    examples = re.findall(r'```json\n(.+?)\n```\n\nExpected `output` is `(.+?)`',
                          guide.read_text(encoding="utf-8"), re.DOTALL)
    assert len(examples) == 2
    settings = folder / "Settings.json"
    with subprocess.Popen([str(exe), "--data-dir", str(folder), "--mcp-stdio"],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0)) as proc:
        timeout = threading.Timer(30, proc.kill)
        timeout.start()
        try:
            seq = 0

            def rpc(method, params, invalid=False):
                nonlocal seq
                seq += 1
                msg = dict(jsonrpc="2.0", method=method, params=params, id=seq)
                proc.stdin.write(json.dumps(msg, ensure_ascii=False).encode("utf-8") + b"\r\n")
                proc.stdin.flush()
                response = json.loads(proc.stdout.readline())
                assert response["jsonrpc"] == "2.0" and response["id"] == seq, response
                if invalid:
                    assert response["error"]["code"] == -32602, response
                    return
                return response["result"]

            def call(tool, fail=False, **args):
                result = rpc("tools/call", dict(name=tool, arguments=args))
                assert result["isError"] == fail, result
                if fail:
                    return result["content"][0]["text"]
                assert json.loads(result["content"][0]["text"]) == result["structuredContent"]
                return result["structuredContent"]

            info = rpc("initialize", {"protocolVersion": "2025-11-25"})
            assert "Read-only" in info["instructions"]
            proc.stdin.write(b'{"jsonrpc":"2.0","method":"notifications/initialized"}\n')
            tools = rpc("tools/list", {})["tools"]
            assert {t["name"] for t in tools} == {
                "apply_regex_profile", "get_regex_profiles", "test_regex_chain"}
            rpc("tools/call", dict(name="delete_regex_profile", arguments={"index": 0}), invalid=True)

            for raw, expected in examples:
                assert call("test_regex_chain", **json.loads(raw)) == {
                    "output": json.loads('"' + expected + '"')}
            assert call("test_regex_chain", input="한😀글", chain=[dict(regex=".", replace="")]) == {"output": ""}
            assert not call("get_regex_profiles")["profiles"]
            assert not settings.exists()

            item = dict(HotkeyName="Invoice IDs", HotkeyComment="Normalize billing references",
                        InputText="private sample", RegexChain={"ChainItems": [
                            dict(RegexExpression="^inv ([0-9]+)$", Replace="ID-$1")]})
            settings.write_text(json.dumps({"RegexCollection": [item]}), encoding="utf-8")
            before = settings.read_bytes()
            found = call("get_regex_profiles", query="BILLING")
            assert "private sample" not in json.dumps(found)
            row = found["profiles"][0]
            selection = dict(profileIndex=row["index"], expectedRevision=found["revision"])
            assert call("apply_regex_profile", input="inv 007", **selection)["output"] == "ID-007"
            assert call("apply_regex_profile", input="inv 007", profileName=row["name"])["output"] == "ID-007"
            assert settings.read_bytes() == before

            # Simulate a desktop edit between discovery and execution.
            item["RegexChain"]["ChainItems"][0]["Replace"] = "Order $1"
            settings.write_text(json.dumps({"RegexCollection": [item]}), encoding="utf-8")
            assert "Catalog changed" in call("apply_regex_profile", fail=True, input="inv 007", **selection)
            assert call("apply_regex_profile", input="inv 007", profileName=row["name"])["output"] == "Order 007"
            for bad, code in [(b"{", -32700), (b"x" * (1024 * 1024 + 30), -32600)]:
                proc.stdin.write(bad + b"\n")
                proc.stdin.flush()
                assert json.loads(proc.stdout.readline())["error"]["code"] == code
                assert rpc("ping", {}) == {}
        finally:
            proc.stdin.close()
            try:
                assert proc.wait(timeout=5) == 0
            finally:
                timeout.cancel()
    print("Stdio MCP passed with guide examples, Unicode, catalog changes, read-only access and frame recovery.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        check(Path(sys.argv[1]).resolve(strict=True), Path(temp))
