#!/usr/bin/env python3
"""The crates a released binary is built from, as a CycloneDX SBOM, from `cargo metadata` and Cargo.lock.

  python3 scripts/sbom.py OUT.cdx.json
Development dependencies are left out. Build scripts and proc macros are in: their code decides what is built."""

import json
import subprocess
import sys
import tomllib

meta = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--format-version", "1"]))
with open("Cargo.lock", "rb") as lock:
    sums = {(p["name"], p["version"]): p.get("checksum") for p in tomllib.load(lock)["package"]}
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
root = next(i for i, p in packages.items() if p["name"] == "satex-analyzer")
seen, todo = {root}, [root]
while todo:
    for dep in nodes[todo.pop()]["deps"]:
        if dep["pkg"] not in seen and any(k["kind"] != "dev" for k in dep["dep_kinds"]):
            seen.add(dep["pkg"])
            todo.append(dep["pkg"])


def component(i):
    p = packages[i]
    name, version = p["name"], p["version"]
    purl = f"pkg:cargo/{name}@{version}"
    out = {"type": "library", "name": name, "version": version, "purl": purl, "bom-ref": purl}
    if p["license"]:
        out["licenses"] = [{"expression": p["license"].replace("/", " OR ")}]
    if sums.get((name, version)):
        out["hashes"] = [{"alg": "SHA-256", "content": sums[name, version]}]
    # code that runs on the building machine
    runs = sorted({k for t in p["targets"] for k in t["kind"] if k in ("custom-build", "proc-macro")})
    if runs:
        out["properties"] = [{"name": "satex:runs-at-build", "value": k} for k in runs]
    return out


bom = {
    "bomFormat": "CycloneDX",
    "specVersion": "1.5",
    "version": 1,
    "metadata": {"component": component(root) | {"type": "application"}},
    "components": sorted((component(i) for i in seen - {root}), key=lambda c: c["purl"]),
}
with open(sys.argv[1], "w") as out:
    json.dump(bom, out, indent=1, sort_keys=True)
    out.write("\n")
