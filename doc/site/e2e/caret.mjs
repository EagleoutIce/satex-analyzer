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
