/** Runs in the page: what it still has coming, '' at rest. The one rest condition: e2e probe, test.mjs, showcase. */
export function still() {
  const h = self.satexHealth?.();
  // (the Database, the docs: no playground, so at rest once loaded)
  const starting = document.getElementById('play-status')?.hasAttribute('data-busy') ?? document.readyState !== 'complete';
  if (!h) return starting ? 'the page is starting' : '';
  // a spinner or a blinking caret never ends and hides nothing
  const moving = document.getAnimations().filter((a) => a.playState === 'running' && a.effect?.getComputedTiming().endTime !== Infinity).length;
  return [h.boot && 'starting', h.busy && `busy (${h.status?.slice(0, 60)})`, h.running && `${h.running} running`, h.due && 'a check due', h.queued && 'a check queued',
    h.pending && `${h.pending} requests pending`, h.waiting?.length && `the worker owes ${h.waiting.join()}`, h.recovering && 'recovering', h.loading?.length && `loading ${h.loading.join()}`,
    ...h.pdfDue ?? [], moving && `${moving} animations`].filter(Boolean).join(', ');
}
export const QUIET = `!(${still})()`;
