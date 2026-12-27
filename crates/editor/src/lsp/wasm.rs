//! The server in the browser playground (`doc/site/worker.js`): no threads, no stdio.
//! `satex lsp` sets up the engine and returns with the runtime alive. The page hands
//! each JSON-RPC message to `satex_lsp`, which answers with the JSON array to send
//! back ([`Batch`]). While a message runs, `satex_status` (crates/editor/src/lsp/wasm-status.js)
//! tells the page the engine's state, as `satex/status` does for an editor.

use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char};

use super::batch::Batch;

struct Local {
    batch: Batch,
    reply: CString,
}

thread_local! { static LOCAL: RefCell<Option<Local>> = const { RefCell::new(None) }; }

// SAFETY: Emscripten's runtime defines it. It leaves by a JavaScript exception: called as one that never unwinds, it ran
// whatever cleanup the compiler had put around it, and freed what the page still uses
unsafe extern "C-unwind" {
    fn emscripten_exit_with_live_runtime() -> !;
}

// SAFETY: wasm-status.js and the C library define these with these signatures
unsafe extern "C" {
    fn satex_status(json: *const c_char);
    fn satex_note(json: *const c_char);
    fn satex_cancelled() -> i32;
    fn satex_mail() -> *mut c_char;
    fn satex_reply(json: *const c_char);
    fn free(ptr: *mut std::ffi::c_void);
}

/// A request the page put in its mailbox while a run is under way (crates/editor/src/lsp/wasm-status.js).
pub(super) fn mail() -> Option<lsp_server::Request> {
    // SAFETY: takes no argument, returns a string or null
    let ptr = unsafe { satex_mail() };
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `satex_mail` hands a NUL-terminated string `stringToNewUTF8` allocated, freed here once read.
    let text = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
    // SAFETY: allocated by the page's `malloc`, not read again
    unsafe { free(ptr.cast()) };
    serde_json::from_str(&text).ok()
}

/// The answer to a [`mail`], to the page now.
pub(super) fn reply(response: &lsp_server::Response) {
    if let Some(json) = serde_json::to_string(response).ok().and_then(|j| CString::new(j).ok()) {
        // SAFETY: a NUL-terminated string that outlives the call, which copies it
        unsafe { satex_reply(json.as_ptr()) }
    }
}

/// `note` to the page now, while the message still runs.
pub(super) fn notify(note: &lsp_server::Notification) {
    if let Some(json) = serde_json::to_string(note).ok().and_then(|j| CString::new(j).ok()) {
        // SAFETY: a NUL-terminated string that outlives the call, which copies it
        unsafe { satex_note(json.as_ptr()) }
    }
}

/// Whether the page asked to stop the run under way (crates/editor/src/lsp/wasm-status.js).
pub(super) fn cancelled() -> bool {
    // SAFETY: takes no argument, returns a number
    unsafe { satex_cancelled() == 1 }
}

/// Whether anything the page sent waits, a newer text or a message such as a package's files: idle work ends for it.
pub(super) fn waits() -> bool {
    // SAFETY: takes no argument, returns a number
    unsafe { satex_cancelled() != 0 }
}

pub fn serve(
    cfg: crate::project::config::Config,
    configure: super::Configure,
    root: std::path::PathBuf,
    main: Option<std::path::PathBuf>,
) -> ! {
    let batch = Batch::new(cfg, configure, root, main);
    // serve never returns: the listener lives as long as the page
    std::mem::forget(crate::util::progress::listen(Box::new(|now: &crate::util::progress::Status| {
        if let Some(json) = serde_json::to_string(now).ok().and_then(|j| CString::new(j).ok()) {
            // SAFETY: a NUL-terminated string that outlives the call, which copies it
            unsafe { satex_status(json.as_ptr()) }
        }
    })));
    LOCAL.set(Some(Local { batch, reply: CString::default() }));
    // SAFETY: ends `main` and keeps the runtime; nothing on this stack is used afterwards
    unsafe { emscripten_exit_with_live_runtime() }
}

/// # Safety
/// `text` is a NUL-terminated UTF-8 string; the result lives until the next call.
// SAFETY: the one symbol of this name; `doc/site/worker.js` calls it
#[unsafe(no_mangle)]
pub unsafe extern "C" fn satex_lsp(text: *const c_char) -> *const c_char {
    // SAFETY: the function's own contract
    let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
    LOCAL.with_borrow_mut(|local| {
        let Some(local) = local else { return c"[]".as_ptr() };
        let out = serde_json::to_string(&local.batch.message(&text)).unwrap_or_else(|_| "[]".into());
        local.reply = CString::new(out).unwrap_or_default();
        local.reply.as_ptr()
    })
}
