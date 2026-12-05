% acmart's \Description (acmart.cls 2026, lines 891-925), reduced: the macro drops its text,
% and a figure without one warns at its end.
\NeedsTeXFormat{LaTeX2e}
\ProvidesClass{describing}[2026/12/05 v1.0 acmart's Description]
\LoadClass{article}
\RequirePackage{graphicx}
\newif\if@Description@present
\@Description@presenttrue
\newcommand\Description[2][]{\global\@Description@presenttrue\ignorespaces}
\AtBeginEnvironment{figure}{\@Description@presentfalse}
\AtEndEnvironment{figure}{\if@Description@present\else
  \ClassWarning{describing}{A possible image without description}\fi}
