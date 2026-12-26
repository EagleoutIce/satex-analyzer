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

unsafe extern "C" {
    fn emscripten_exit_with_live_runtime() -> !;
    fn satex_status(json: *const c_char);
    fn satex_note(json: *const c_char);
    fn satex_cancelled() -> i32;
    fn satex_mail() -> *mut c_char;
    fn satex_reply(json: *const c_char);
    fn free(ptr: *mut std::ffi::c_void);
}

/// A request the page put in its mailbox while a run is under way (crates/editor/src/lsp/wasm-status.js).
pub(super) fn mail() -> Option<lsp_server::Request> {
    let ptr = unsafe { satex_mail() };
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `satex_mail` hands a NUL-terminated string `stringToNewUTF8` allocated, freed here once read.
    let text = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
    unsafe { free(ptr.cast()) };
    serde_json::from_str(&text).ok()
}

/// The answer to a [`mail`], to the page now.
pub(super) fn reply(response: &lsp_server::Response) {
    if let Some(json) = serde_json::to_string(response).ok().and_then(|j| CString::new(j).ok()) {
        unsafe { satex_reply(json.as_ptr()) }
    }
}

/// `note` to the page now, while the message still runs.
pub(super) fn notify(note: &lsp_server::Notification) {
    if let Some(json) = serde_json::to_string(note).ok().and_then(|j| CString::new(j).ok()) {
        unsafe { satex_note(json.as_ptr()) }
    }
}

/// Whether the page asked to stop the run under way (crates/editor/src/lsp/wasm-status.js).
pub(super) fn cancelled() -> bool {
    unsafe { satex_cancelled() == 1 }
}

/// Whether anything the page sent waits, a newer text or a message such as a package's files: idle work ends for it.
pub(super) fn waits() -> bool {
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
            unsafe { satex_status(json.as_ptr()) }
        }
    })));
    LOCAL.set(Some(Local { batch, reply: CString::default() }));
    unsafe { emscripten_exit_with_live_runtime() }
}

/// # Safety
/// `text` is a NUL-terminated UTF-8 string; the result lives until the next call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn satex_lsp(text: *const c_char) -> *const c_char {
    let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
    LOCAL.with_borrow_mut(|local| {
        let Some(local) = local else { return c"[]".as_ptr() };
        let out = serde_json::to_string(&local.batch.message(&text)).unwrap_or_else(|_| "[]".into());
        local.reply = CString::new(out).unwrap_or_default();
        local.reply.as_ptr()
    })
}
