export const QUIET = `(() => { const h = self.satexHealth?.(); return h ? !h.busy && !h.running && !h.due && !h.queued : !document.getElementById('play-status').hasAttribute('data-busy'); })()`;
