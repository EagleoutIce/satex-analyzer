"""Generated benchmark documents, shared by run.py and scripts/bench_compile.py."""

# Deterministic text: word k of paragraph i.
WORDS = ("lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor incididunt ut "
         "labore et dolore magna aliqua enim ad minim veniam quis nostrud exercitation ullamco").split()

def words(i, n):
    return " ".join(WORDS[(i * 7 + k * 3 + k * k) % len(WORDS)] for k in range(n))

def mixed(pages, cls):
    """About one page per unit: three paragraphs, a section every second page, a chapter every
    tenth (book classes), and one of list, table, equation, cross-reference in turn."""
    book = cls != "article"
    # `thesis`: a report with what theses carry: figures drawn in TikZ and pgfplots every fifth page, booktabs, hyperref
    thesis = cls == "thesis"
    pre = "\\usepackage{tikz,pgfplots,booktabs,graphicx}\n\\pgfplotsset{compat=1.18}\n\\usepackage{hyperref}\n" if thesis else ""
    s = [f"\\documentclass{{{'report' if thesis else cls}}}\n\\usepackage{{amsmath,amssymb}}\n{pre}\\begin{{document}}\n"]
    for p in range(pages):
        if thesis and p % 5 == 4:
            s.append(f"\\begin{{figure}}[t]\\centering\n" + ("\\begin{tikzpicture}\\begin{axis}[width=8cm,height=5cm]\\addplot{x^2};\\addplot{%d*x};\\end{axis}\\end{tikzpicture}" % (p % 7 + 1) if p % 10 == 4 else
                     "\\begin{tikzpicture}\\draw[->] (0,0) -- (%d,0);\\foreach \\i in {1,...,%d} \\node[circle,draw] at (\\i,1) {\\i};\\end{tikzpicture}" % (p % 5 + 3, p % 5 + 2))
                     + f"\n\\caption{{{words(p, 6)}}}\\label{{f:{p}}}\n\\end{{figure}}\nFigure~\\ref{{f:{p}}} shows it.\n\n")
        if book and p % 10 == 0:
            s.append(f"\\chapter{{Chapter {p // 10}}}\\label{{c:{p}}}\n")
        if p % 2 == 0:
            s.append(f"\\section{{{words(p, 3)}}}\\label{{s:{p}}}\n")
        for i in range(3):
            s.append(words(p * 3 + i, 110) + f" \\cite{{b{(p + i) % 40}}}.\n\n")
        s.append([
            "\\begin{itemize}\n" + "".join(f"\\item {words(p + k, 12)}\n" for k in range(4)) + "\\end{itemize}\n",
            "\\begin{tabular}{lrr}\\hline\n" + "".join(f"{words(p + k, 2)} & {p * k} & {k}.5\\\\\n" for k in range(5))
            + "\\hline\\end{tabular}\n\n",
            f"\\begin{{equation}}\\label{{e:{p}}}\n\\sum_{{k=1}}^{{{p + 2}}} \\frac{{x_k^2}}{{k+1}} = \\int_0^1 f(t)\\,dt\n\\end{{equation}}\n",
            f"See Section~\\ref{{s:{p - p % 2}}} and page~\\pageref{{s:{p - p % 2}}}.\n\n",
        ][p % 4])
    s.append("\\begin{thebibliography}{99}\n" + "".join(f"\\bibitem{{b{k}}} {words(k, 8)}.\n" for k in range(40)))
    return "".join(s) + "\\end{thebibliography}\n\\end{document}\n"


def bigbuild(chapters):
    """The shape of a big build, as files by name: a book of `chapters` \\include'd chapters with
    TikZ figures, tables, cross-references by cleveref and varioref, biblatex citations, microtype,
    hyperref, and the lists that make a build take three and more runs. About five pages a chapter."""
    main = ("\\documentclass[a4paper,11pt,twoside]{book}\n\\usepackage[T1]{fontenc}\n\\usepackage{lmodern}\n"
            "\\usepackage[english]{babel}\n\\usepackage{csquotes,amsmath,booktabs,graphicx}\n"
            "\\usepackage[activate={true,nocompatibility},final]{microtype}\n"
            "\\usepackage{tikz}\n\\usetikzlibrary{arrows.meta,positioning,calc}\n"
            "\\usepackage[style=authoryear,backend=biber]{biblatex}\n\\addbibresource{refs.bib}\n"
            "\\usepackage{varioref}\n\\usepackage{hyperref}\n\\usepackage{cleveref}\n"
            "\\newcommand{\\term}[1]{\\emph{#1}}\n\\newcounter{claim}[chapter]\n"
            "\\newcommand{\\claim}[1]{\\refstepcounter{claim}\\par\\noindent\\textbf{Claim \\thechapter.\\theclaim.} #1\\par}\n"
            "\\begin{document}\n\\frontmatter\n\\tableofcontents\n\\listoffigures\n\\listoftables\n\\mainmatter\n"
            + "".join(f"\\include{{chap{c}}}\n" for c in range(1, chapters + 1))
            + "\\backmatter\n\\printbibliography\n\\end{document}\n")
    keys = ["knuth84", "lamport94", "cousot77", "turing36", "doe20"]
    bib = "".join(f"@book{{{k},\n  author = {{Author, A{i}}},\n  title = {{Title {words(i, 4)}}},\n  year = {{{1970 + 9 * i}}},\n"
                  f"  publisher = {{Press}},\n}}\n" for i, k in enumerate(keys))
    files = {"main.tex": main, "refs.bib": bib}
    for c in range(1, chapters + 1):
        s = [f"\\chapter{{{words(c, 3).title()}}}\\label{{ch:{c}}}\n"]
        for n in range(1, 4):
            u = c * 10 + n
            other = (c % chapters + 1) * 10 + n
            s.append(f"\\section{{{words(u, 4).title()}}}\\label{{sec:{u}}}\n")
            for i in range(4):
                s.append(f"{words(u * 5 + i, 120).capitalize()} \\term{{{words(u + i, 2)}}} "
                         f"\\autocite{{{keys[(u + i) % 5]}}}.\n\n")
            s.append(f"As \\textcite{{{keys[u % 5]}}} wrote, see \\cref{{sec:{other}}} \\vpageref{{sec:{other}}} "
                     f"and \\vref{{fig:{u}}}.\n\\claim{{{words(u, 9).capitalize()}.}}\\label{{cl:{u}}}\n")
            s.append("\\begin{figure}[tb]\\centering\n\\begin{tikzpicture}[node distance=12mm, box/.style={draw, rounded corners, minimum width=14mm}]\n"
                     f"\\node[box] (a) {{{words(u, 1)}}};\n\\node[box, right=of a] (b) {{{words(u + 1, 1)}}};\n"
                     "\\node[box, below=of $(a)!0.5!(b)$] (c) {$x_{" + str(u) + "}$};\n"
                     "\\draw[-Stealth] (a) -- (b);\n\\draw[-Stealth] (b) to[bend left] (c);\n\\draw[-Stealth] (c) to[bend left] (a);\n"
                     f"\\foreach \\i in {{0,...,{3 + u % 4}}} \\fill[blue!{20 + u % 60}] (\\i*0.4-0.6,-2.6) circle ({1 + u % 3}pt);\n"
                     f"\\end{{tikzpicture}}\n\\caption{{{words(u, 7).capitalize()}}}\\label{{fig:{u}}}\n\\end{{figure}}\n")
            if n == 2:
                s.append("\\begin{table}[tb]\\centering\n\\begin{tabular}{lrr}\\toprule\nName & A & B\\\\\\midrule\n"
                         + "".join(f"{words(u + k, 1)} & {u * k} & {k}.5\\\\\n" for k in range(1, 6))
                         + f"\\bottomrule\\end{{tabular}}\n\\caption{{{words(u, 5).capitalize()}}}\\label{{tab:{u}}}\n\\end{{table}}\n"
                           f"\\Cref{{tab:{u}}} belongs to \\cref{{ch:{c}}}, claim~\\ref{{cl:{u}}} on page~\\pageref{{cl:{u}}}.\n\n")
            s.append(f"\\begin{{equation}}\\label{{eq:{u}}}\n\\sum_{{k=1}}^{{{u}}} \\frac{{x_k^2}}{{k+1}} = \\int_0^1 f_{{{n}}}(t)\\,dt\n\\end{{equation}}\n"
                     f"\\Cref{{eq:{u}}} closes \\cref{{sec:{u}}}.\n\n")
        files[f"chap{c}.tex"] = "".join(s)
    return files
