#!/usr/bin/env python3
"""Checks that every feature has a test in the gate: each lint rule, query, subcommand, LSP capability and command,
setting, assumption and convention, taken from satex's own lists and looked up by name in the sources under tests/it,
without the tests of tests/slow.txt and tests/known-red.txt.

    scripts/feature-coverage.py [SATEX]    (default target/ci/satex)

It fails on a feature without one that scripts/feature-gaps.txt does not list. That list may only shrink.
"""

import json
import re
import subprocess
import sys
from pathlib import Path

root = Path(__file__).resolve().parent.parent
satex = sys.argv[1] if len(sys.argv) > 1 else str(root / "target/ci/satex")


def run(*args, stdin=None):
    out = subprocess.run([satex, *args], input=stdin, capture_output=True, timeout=300, check=False, cwd=root)
    return out.stdout.decode()


def names(path):
    return {line for line in (root / path).read_text().splitlines() if line and not line.startswith("#")}


left_out = names("tests/slow.txt") | names("tests/known-red.txt")


def gate_source(path):
    """The file without the bodies of the tests the gate leaves out."""
    rel = path.relative_to(root / "tests/it").with_suffix("")
    module = "::".join(rel.parts)
    text = path.read_text()
    out, end = [], 0
    for test in re.finditer(r"^( *)#\[test\]\n(?:\1#.*\n)*\1(?:pub )?fn (\w+).*?^\1\}\n", text, re.M | re.S):
        if any(t == f"{module}::{test[2]}" or t.endswith(f"::{test[2]}") and t.startswith(module) for t in left_out):
            out.append(text[end : test.start()])
            end = test.end()
    out.append(text[end:])
    return "".join(out)


tests = root / "tests/it"
# a file of cases is named after its rule (tests/it/rules)
source = "\n".join(
    gate_source(p) if p.suffix == ".rs" else f"{p.stem}\n{p.read_text(errors='replace')}"
    for p in sorted(tests.rglob("*"))
    if p.is_file() and p.suffix in (".rs", ".txt") and p.name != "interfaces.txt"
)


def word(name):
    return rf"(?<![\w-]){re.escape(name)}(?![\w-])"


def quoted(name):
    return rf'"{re.escape(name)}"'


def features():
    """(kind, name, pattern that a test of it matches)"""
    for rule in json.loads(run("lint", "--rules", "--format", "json")):
        yield "rule", rule["code"], word(rule["code"])
    for query in json.loads(run("query", "--list", "--format", "json")):
        q = re.escape(query["name"])
        yield "query", query["name"], rf'"{q}"|\bquery {q}(?![\w-])'
    commands = run("--help").split("Commands:\n", 1)[1].split("\n\n", 1)[0]
    for name in re.findall(r"^  (\S+)", commands, re.M):
        if name != "help":
            yield "subcommand", name, quoted(name)
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"capabilities": {}}}).encode()
    reply = run("lsp", stdin=b"Content-Length: %d\r\n\r\n%s" % (len(body), body))
    caps = json.loads(reply.split("\r\n\r\n", 1)[1].split("Content-Length:")[0])["result"]["capabilities"]
    methods = {
        "codeActionProvider": "textDocument/codeAction",
        "codeLensProvider": "textDocument/codeLens",
        "colorProvider": "textDocument/documentColor",
        "completionProvider": "textDocument/completion",
        "definitionProvider": "textDocument/definition",
        "documentHighlightProvider": "textDocument/documentHighlight",
        "documentLinkProvider": "textDocument/documentLink",
        "documentSymbolProvider": "textDocument/documentSymbol",
        "hoverProvider": "textDocument/hover",
        "inlayHintProvider": "textDocument/inlayHint",
        "linkedEditingRangeProvider": "textDocument/linkedEditingRange",
        "referencesProvider": "textDocument/references",
        "renameProvider": "textDocument/rename",
        "signatureHelpProvider": "textDocument/signatureHelp",
        "workspaceSymbolProvider": "workspace/symbol",
    }
    for cap, value in caps.items():
        if cap == "executeCommandProvider":
            for command in value["commands"]:
                yield "lsp", command, quoted(command)
        elif cap not in ("textDocumentSync", "experimental"):
            # a capability this table does not know shows as a gap under its own name
            yield "lsp", methods.get(cap, cap), quoted(methods.get(cap, cap))
    schema = json.loads((root / "satex.schema.json").read_text())["properties"]

    def key(name):
        n = re.escape(name)
        return rf'(?<![\w-]){n}(?![\w-])\s*[:=.+\[{{]|"{n}"|\.{n}\b'

    for name, prop in schema.items():
        yield "setting", name, key(name)
        if name in ("analysis", "conventions", "lints"):
            for sub in prop.get("properties", {}):
                yield "setting", f"{name}.{sub}", key(sub)


found = list(features())
assert {kind for kind, _, _ in found} == {"rule", "query", "subcommand", "lsp", "setting"}, "a list is empty"
gaps = {f"{kind} {name}" for kind, name, pattern in found if not re.search(pattern, source)}
listed = names("scripts/feature-gaps.txt")
for gap in sorted(listed - gaps):
    print(f"covered or gone, drop it from scripts/feature-gaps.txt: {gap}")
for gap in sorted(gaps - listed):
    print(f"no test in the gate: {gap}")
print(f"features: {len(found)}, without a test in the gate: {len(gaps)}")
sys.exit(1 if gaps - listed else 0)
