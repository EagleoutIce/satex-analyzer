export default [
  { kind: 'texlive', name: 'texlive-browse', data: 'database', steps: 'the Database page: tikz lists pgf first, open it, back; two filters from the legend below the box, Backspace, Back, reload; a search of the browser itself; the map by keyboard; the filter of a folded list of commands; a typo; a release from its bar, back' },
  { kind: 'texlive', name: 'texlive-loading', data: 'database', slow: 120_000, steps: 'the Database page on a slow line: the bar of the package list says bytes and a percentage that only rises, never 100, and is gone with the overview; a file that does not come is named and tried again' },
  { kind: 'texlive', name: 'texlive-speed', timing: true, speed: { key: 50, click: 200 }, steps: 'tikz typed and its first hit opened: of processor time on the thread of the page a key takes less than 50 ms, the name of the package less than 100 ms, its whole page less than 200 ms' },
  { kind: 'texlive', name: 'texlive-phone-dark', data: 'database', size: [320, 700], theme: 'dark', steps: 'as texlive-browse at 320 px in the dark theme: nothing scrolls sideways' },
  { kind: 'texlive', name: 'texlive-plots', data: 'database', widths: [320, 768, 1200, 1900], steps: 'overview, a package and results at four widths: a year at one x in all plots, level base lines, no text cut off or over other text, no series twice' },
];
