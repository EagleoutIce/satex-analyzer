#!/usr/bin/env python3
"""The speed ladder: cost per operation, satex against pdfTeX, smallest workload first.
  benches/speed/ladder.py SATEX_BINARY [REPEATS] [--only relax,macro,...]
Each rung runs at N and 4N operations. The cost per operation is the CPU time difference
divided by 3N, so start-up, format load and the kernel cancel out. ini rungs run under
`pdftex -ini` and satex with kernel none; latex rungs under pdflatex and satex's kernel.
A rung is only worth climbing past when its ratio is small."""
import os, subprocess, sys, time

here = os.path.dirname(os.path.abspath(__file__))
args = [a for a in sys.argv[1:] if not a.startswith("--")]
if not args or "--help" in sys.argv:
    sys.exit(__doc__)
satex, reps = os.path.abspath(args[0]), int(args[1]) if len(args) > 1 else 3
only = next((sys.argv[i + 1].split(",") for i, a in enumerate(sys.argv) if a == "--only"), None)
out = os.path.join(here, "..", "..", "target", "speed-out", "ladder")
os.makedirs(out, exist_ok=True)

INI = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6\n"

def lines(unit, n, per=50):
    return "".join(unit * min(per, n - i) + "\n" for i in range(0, n, per))

# name: (ini?, base N, document for n operations)
RUNGS = {
    "relax": (True, 100_000, lambda n: INI + lines("\\relax", n) + "\\end\n"),
    "macro": (True, 100_000, lambda n: INI + "\\def\\m{}\n" + lines("\\m", n) + "\\end\n"),
    "count": (True, 50_000, lambda n: INI + "\\countdef\\n=10\n" + lines("\\advance\\n by1 ", n) + "\\end\n"),
    "ifnum": (True, 50_000, lambda n: INI + "\\countdef\\n=10\n" + lines("\\ifnum\\n<5 \\fi", n) + "\\end\n"),
    "number": (True, 50_000, lambda n: INI + "\\countdef\\n=10\n" + lines("\\edef\\x{\\number\\n}", n) + "\\end\n"),
    "loop": (True, 20_000, lambda n: INI + "\\def\\loop#1\\repeat{\\def\\body{#1}\\iterate}\n"
             "\\def\\iterate{\\body \\let\\next\\iterate \\else\\let\\next\\relax\\fi \\next}\n\\let\\repeat=\\fi\n"
             f"\\countdef\\n=10 \\n=0\n\\loop \\advance\\n by 1 \\ifnum\\n<{n} \\repeat\n\\end\n"),
    # The same ops read from a file outside the project: library code, which records less.
    "librelax": (True, 100_000, lambda n: ("lib", INI + lines("\\relax", n))),
    "libmacro": (True, 100_000, lambda n: ("lib", INI + "\\def\\m{}\n" + lines("\\m", n))),
    "alphalph": (False, 2_000, lambda n: "\\documentclass{article}\n\\usepackage{alphalph}\n\\newcounter{c}\n"
                 "\\begin{document}\n" + lines("\\stepcounter{c}\\edef\\x{\\alphalph{\\value{c}}}", n, 5)
                 + "\\end{document}\n"),
    "ref": (False, 1_000, lambda n: "\\documentclass{article}\n\\begin{document}\n"
            + "".join(f"\\section{{S}}\\label{{s{i}}} See \\ref{{s{i}}} on page \\pageref{{s{i}}}.\n" for i in range(n))
            + "\\end{document}\n"),
}

def cpu(cmd):
    """Least CPU seconds of `reps` runs."""
    best = None
    for _ in range(reps):
        p = subprocess.Popen(cmd, cwd=out, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        ru = os.wait4(p.pid, 0)[2]
        best = min(best or 9e9, ru.ru_utime + ru.ru_stime)
    return best

def tex_cmd(ini, path):
    return ["pdftex", "-ini", "-interaction=batchmode", path] if ini else \
        ["pdflatex", "-interaction=batchmode", "-draftmode", path]

def sat_cmd(ini, path):
    # `summary`: the analysis without the lints, which have their own cost
    extra = ["--set", "kernel=none"] if ini else []
    return [satex, "--no-config", "--set", "cache.document=false", *extra, "-f", path, "summary", "--format", "json"]

print(f"{'rung':10} {'N':>8} {'pdftex ns/op':>13} {'satex ns/op':>12} {'ratio':>7}")
for name, (ini, n, doc) in RUNGS.items():
    if only and name not in only:
        continue
    t = {}
    for k in (n, 4 * n):
        text = doc(k)
        path = os.path.join(out, f"{name}-{k}.tex")
        if isinstance(text, tuple):
            # library rung: the ops in a file one folder up, the document in a project folder of its own
            lib = os.path.join(out, f"{name}-{k}-lib.tex")
            with open(lib, "w") as f:
                f.write(text[1])
            os.makedirs(os.path.join(out, "doc"), exist_ok=True)
            path = os.path.join(out, "doc", f"{name}-{k}.tex")
            text = f"\\input {lib} \\end\n"
        with open(path, "w") as f:
            f.write(text)
        t[k] = (cpu(tex_cmd(ini, path)), cpu(sat_cmd(ini, path)))
    per = [(t[4 * n][i] - t[n][i]) / (3 * n) * 1e9 for i in (0, 1)]
    ratio = per[1] / per[0] if per[0] > 0 else float("inf")
    print(f"{name:10} {n:>8} {per[0]:>13.1f} {per[1]:>12.1f} {ratio:>7.1f}", flush=True)
