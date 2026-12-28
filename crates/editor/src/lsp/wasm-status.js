// a JS exception must not unwind through Rust's frames: that aborts the engine
addToLibrary({
  // Whether the page asked to stop the run under way (1: a newer text came) or only idle work (2: a message waits).
  satex_cancelled__sig: 'i',
  satex_cancelled: () => { try { return Number(Module.cancelled?.() ?? 0); } catch (e) { return 0; } },
  satex_note: (json) => { try { Module.onNote?.(UTF8ToString(json)); } catch (e) { console.error(e); } },
  satex_mail__sig: 'p',
  satex_mail__deps: ['$stringToNewUTF8'],
  satex_mail: () => { try { const m = Module.mail?.(); return m ? stringToNewUTF8(m) : 0; } catch (e) { return 0; } },
  satex_reply: (json) => { try { Module.onMail?.(UTF8ToString(json)); } catch (e) { console.error(e); } },
  satex_status: (json) => { try { Module.onStatus?.(UTF8ToString(json)); } catch (e) { console.error(e); } },
});
