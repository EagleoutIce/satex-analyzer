/** How far the caret may move without a key before a person sees it: [sideways, down] in CSS px for a caret `h` px tall
 * (its height is the on-screen font size). The floor covers layout rounding and a redrawn baseline at small text, the
 * share the same at large zoom. A width of a word space (a third of the size) is past it from 16 px up. One frame is
 * enough: a caret that goes and comes back is a flash. */
export const caretSlack = (h) => [Math.max(4, 0.25 * h), Math.max(3, 0.2 * h)];
export const caretJumped = (dx, dy, h) => { const [x, y] = caretSlack(h); return Math.abs(dx) > x || Math.abs(dy) > y; };
/** The most a caret may step sideways as a build lands over an echo row marked undecided, in caret heights: one
 * syllable, which TeX may set on the other line. */
export const UNDECIDED_STEP = 1.2;
/** Whether such a step is excused: the frame before held an undecided echo row, a build is landing (`landed`: that row is
 * gone, or a page image was swapped since the last key: the two may be a frame apart), a syllable sideways at most, no
 * more down than ever. The caller excuses one step a key at most. */
export const landingStep = (before, landed, dx, dy, h) => landed && before.some((e) => e.undecided)
  && Math.abs(dx) <= UNDECIDED_STEP * h && Math.abs(dy) <= caretSlack(h)[1];
/** The echoed word the caret of frame `f` stands behind: its text, and how far the caret is from its start. */
function behind(f) {
  const [x, y, , h] = f.caret, row = f.echoes.find((e) => e.at?.length && e.r[1] <= y + h / 2 && y + h / 2 <= e.r[1] + e.r[3]);
  const word = row?.at.findLast(([text, from]) => text.trim() && from <= x);
  return word && { text: word[0], by: x - word[1] };
}
/** How wide the start of `word` is that `f` sets with a hyphen at the end of a row, where `rest` stands behind it. */
function brokenOff(f, word, rest) {
  if (!word.endsWith(rest)) return null;
  const start = word.slice(0, -rest.length);
  for (const { at } of f.echoes) {
    const [last, hyphen] = at?.slice(-2) ?? [];
    if (hyphen?.[0] === '-' && last[0] === start) return hyphen[1] - last[1];
  }
  return null;
}
/** Whether the caret went sideways with the word it stands behind: the line was set anew (TeX took a syllable over to the
 * line above, maybe of this very word), the caret never left its text. The caller excuses one step a key at most, so a
 * flash there and back is none. */
export function wentAlong(prev, f, dy) {
  const was = behind(prev), now = behind(f), [x, down] = caretSlack(f.caret[3]);
  if (!was || !now || Math.abs(dy) > down) return false;
  const off = was.text === now.text ? 0 : brokenOff(f, was.text, now.text);
  return off != null && Math.abs(now.by + off - was.by) <= x;
}
