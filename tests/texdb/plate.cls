\NeedsTeXFormat{LaTeX2e}
\ProvidesClass{plate}[2026/02/03 v0.3 a class on top of article]
\DeclareOption*{\PassOptionsToClass{\CurrentOption}{article}}
\ProcessOptions\relax
\LoadClass{article}
\RequirePackage{optioned}
\newcommand*\platetitle[1]{\section*{#1}}
\endinput
