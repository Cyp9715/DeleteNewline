"""Run the same offline transformations on one or two built Windows hosts."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

# Expected None means the rule must fail without returning partial output.
EXAMPLES = [
    ("가\r\n\n나\r다", r"[\r\n]+", " ", "가 나 다"),
    ("A😀\nC", r"\n", " | ", "A😀 | C"),
    ("aa   b\tc", r"\s+", " ", "aa b c"),
    ("안녕, 세상!", r"(\w+), (\w+)", "$2 $1", "세상 안녕!"),
    ("PDF 파일", "PDF", "문서", "문서 파일"),
    ("가나다", r"[가-힣]+", "<$&>", "<가나다>"),
    ("ABC abc", "(?i)abc", "x", "x x"),
    ("a\nb", "^", ">", ">a\n>b"),
    ("a\nb", "$", "!", "a!\nb!"),
    ("a\r\nb", r"\r?$", "", "a\nb"),
    ("abc", "(?=b)", "-", "a-bc"),
    ("abc", "(?<=a)b", "_", "a_c"),
    ("abc", "(?<!a)b", "_", "abc"),
    ("ab ac", "a(?!b)", "*", "ab *c"),
    ("ID: abc-abc, xy-xy", r"(?<=ID: )(\w+)-\1\b", "$1", "ID: abc, xy-xy"),
    ("a a b", r"(?<word>\w+) \k<word>", "${word}", "a b"),
    ("2026/12/06", r"(\d{4})/(\d{2})/(\d{2})", "$1-$2-$3", "2026-12-06"),
    ("ab", "(?<x>a)(b)", "${x}-$1-$2-$$-$0-$&-$+", "a-b-a-$-ab-ab-a"),
    ("aa", r"(?'tag'a)\k'tag'", "${tag}", "a"),
    ("ab", r"(?#comment)(a)(b)", "$2$1", "ba"),
    ("가나다ABC", r"[\p{IsHangulSyllables}]+", "X", "XABC"),
    ("가A나Bㄱ", r"\P{IsHangulSyllables}+", "", "가나"),
    ("가A나Bㄱ", r"[\p{IsHangulSyllables}\p{IsHangulCompatibilityJamo}]+", "-", "-A-B-"),
    ("aba", r"(?<x>a)(b)\2", "$2", "a"),
    ("abb", r"(?<x>a)(b)\1", "$1", "b"),
    ("ab", r"(?<name>a)(?<name>b)", "${name}-$1-$+", "b-b-b"),
    ("a", r"(?<x>a)|(?<x>b)", "${x}", "a"),
    ("a", "(a)(b)?", "$1-$2", "a-"),
    ("ab", "(a)(b)", "$2$1", "ba"),
    ("abc", "(b)", "[$`:$':$_]", "a[a:c:abc]c"),
    ("aaa", "a+", "$$1", "$1"),
    ("X", "(X)", "${1}23", "X23"),
    ("X", "X", "$19 ${missing}", "$19 ${missing}"),
    ("a", "(a)", "$10", "$10"),
    ("A", "A", r"\r\n\t\x21\uAC00", "\r\n\t!가"),
    ("A", "A", r"\uD83D\uDE00", "😀"),
    ("A", "A", r"\\", "\\"),
    ("1", "1", r"\040\101", " A"),
    ("A", "A", r"\a\b\f\v\e\cJ", "\a\b\f\v\x1b\n"),
    ("a", "a", "end\\", "end"),
    ("x", r"\bx\b", "!", "!"),
    ("a\nb", "(?s)a.b", "x", "x"),
    ("ab", ".*", "!", "!!"),
    ("b", "a*", "!", "!b!"),
    ("", "^$", "!", "!"),
    ("abc", "", r"\q", "abc"),
    ("", "x", "y", ""),
    ("abc", ".", "", ""),
    ("a", "(", "x", None),
    ("a", "[", "", None),
    ("x", "x", r"\q", None),
    ("x", "x", r"\x0", None),
    ("x", "x", r"\uqqqq", None),
]


def run(exe, folder, request):
    result = subprocess.run([str(exe), "--data-dir", folder, "--transform"],
                            input=json.dumps(request, ensure_ascii=False).encode("utf-8"),
                            capture_output=True, timeout=10, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    assert result.returncode in (0, 2), result
    response = json.loads(result.stdout)
    if result.returncode:
        assert "error" in response and "output" not in response, response
        return None
    return response["output"]


def check(exes, folder):
    failures = []
    cases = [({"input": text, "chain": [{"regex": pattern, "replace": replacement}]}, expected)
             for text, pattern, replacement, expected in EXAMPLES]
    cases.extend([
        ({"input": "x", "chain": [{"regex": "x", "replace": "ab"}, {"regex": "b", "replace": "c"}]}, "ac"),
        ({"input": "x", "chain": [{"regex": "x", "replace": "ab"}, {"regex": "("}]}, None),
        ({"input": "안녕", "chain": []}, "안녕"),
    ])
    for i, (request, expected) in enumerate(cases):
        results = [run(exe, folder, request) for exe in exes]
        if any(value != expected for value in results):
            failures.append((i, request, expected, results))
    assert not failures, failures
    print(f"{len(cases)} compatibility cases passed on {len(exes)} host(s).")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("--reference", type=Path)
    parser.add_argument("--temp", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=args.temp) as tmp:
        check([path.resolve(strict=True) for path in (args.exe, args.reference) if path], tmp)
