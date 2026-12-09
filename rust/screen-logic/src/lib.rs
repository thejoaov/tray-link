//! JS bindings for `verify/reference/settings-draft.ts`: generated from the signatures in `port.rs` by rust-anything.
//! Regenerate with `rust-anything refresh` after changing them.

use napi_derive::napi;

pub mod js;
pub mod port;
pub mod wire;

#[allow(unused_imports)]
use serde_json::Value;
pub mod utf16;

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".into())
}

#[allow(dead_code)]
fn run<T>(f: impl FnOnce() -> Result<T, String>) -> napi::Result<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(result) => result.map_err(napi::Error::from_reason),
        Err(payload) => Err(napi::Error::from_reason(format!(
            "Rust panic: {}",
            panic_message(&*payload)
        ))),
    }
}

/// `visibleOrder`.
#[napi(js_name = "visibleOrder")]
pub fn visible_order(draft_order: Vec<String>, removed: Vec<String>) -> napi::Result<Vec<String>> {
    run(move || {
        let out = port::visible_order(draft_order, removed)?;
        Ok(out)
    })
}

/// `draftDirty`.
#[napi(js_name = "draftDirty")]
pub fn draft_dirty(
    saved_order: Vec<String>,
    draft_order: Vec<String>,
    removed: Vec<String>,
) -> napi::Result<bool> {
    run(move || {
        let out = port::draft_dirty(saved_order, draft_order, removed)?;
        Ok(out)
    })
}

/// `moveFavorite`.
#[napi(js_name = "moveFavorite")]
pub fn move_favorite(
    draft_order: Vec<String>,
    removed: Vec<String>,
    index: f64,
    up: bool,
) -> napi::Result<Vec<String>> {
    run(move || {
        let out = port::move_favorite(draft_order, removed, index, up)?;
        Ok(out)
    })
}

/// `savePayload`.
#[napi(js_name = "savePayload")]
pub fn save_payload(draft_order: Vec<String>, removed: Vec<String>) -> napi::Result<String> {
    run(move || {
        let out = port::save_payload(draft_order, removed)?;
        crate::js::to_json(&out)
    })
}

/// `backupMappings`.
#[napi(js_name = "backupMappings")]
pub fn backup_mappings(projects: String) -> napi::Result<String> {
    run(move || {
        let projects = crate::js::from_json(&projects)?;
        let out = port::backup_mappings(projects)?;
        crate::js::to_json(&out)
    })
}

/// `backupUnavailable`.
#[napi(js_name = "backupUnavailable")]
pub fn backup_unavailable(projects: String) -> napi::Result<f64> {
    run(move || {
        let projects = crate::js::from_json(&projects)?;
        let out = port::backup_unavailable(projects)?;
        Ok(out)
    })
}

/// `restoreEnabled`.
#[napi(js_name = "restoreEnabled")]
pub fn restore_enabled(draft: bool, projects: String) -> napi::Result<bool> {
    run(move || {
        let projects = crate::js::from_json(&projects)?;
        let out = port::restore_enabled(draft, projects)?;
        Ok(out)
    })
}

// ---- the binary wire ------------------------------------------------------------------------

type WireBuffers = (
    napi::bindgen_prelude::Uint8Array,
    napi::bindgen_prelude::Uint8Array,
    napi::bindgen_prelude::Uint32Array,
);

thread_local! {
    static WIRE: std::cell::RefCell<Option<WireBuffers>> = const { std::cell::RefCell::new(None) };
    static PENDING: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    static SCRATCH: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Registers the argument, result and argument-length buffers `index.cjs` uses.
#[napi(js_name = "rustAnythingWireInit")]
pub fn rust_anything_wire_init(
    input: napi::bindgen_prelude::Uint8Array,
    output: napi::bindgen_prelude::Uint8Array,
    mut len: napi::bindgen_prelude::Uint32Array,
) {
    WIRE.with(|w| {
        let mut w = w.borrow_mut();
        if let Some((_, _, old)) = w.as_mut() {
            // SAFETY: the call is synchronous; JS does not touch `wLen` until it returns.
            let old = unsafe { old.as_mut() };
            if let Some(owner) = old.get_mut(1) {
                *owner = 0;
            }
        }
        // SAFETY: the call is synchronous; JS does not touch `wLen` until it returns.
        if let Some(owner) = unsafe { len.as_mut() }.get_mut(1) {
            *owner = 1;
        }
        *w = Some((input, output, len));
    });
}

/// Copies a result that did not fit into the (now larger) result buffer.
#[napi(js_name = "rustAnythingWireFlush")]
pub fn rust_anything_wire_flush() -> f64 {
    let bytes = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    WIRE.with(|w| {
        let mut w = w.borrow_mut();
        let Some((_, output, _)) = w.as_mut() else {
            return -1.0;
        };
        // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
        let out = unsafe { output.as_mut() };
        let n = bytes.len().min(out.len());
        out[..n].copy_from_slice(&bytes[..n]);
        n as f64
    })
}

/// Reads the argument bytes (`wLen[0]` of them), runs `f`, and writes its result; a negative
/// return is the size of a result that did not fit, kept for `rustAnythingWireFlush`.
fn wire_io(
    f: impl FnOnce(&mut wire::Reader, &mut wire::Writer) -> Result<(), String>,
) -> napi::Result<f64> {
    WIRE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some((input, output, len)) = guard.as_mut() else {
            return Err(napi::Error::from_reason(
                "rust-anything: the wire buffers are not registered",
            ));
        };
        let len = (len.first().copied().unwrap_or(0) as usize).min(input.len());
        let mut w = wire::Writer(SCRATCH.with(|s| std::mem::take(&mut *s.borrow_mut())));
        w.0.clear();
        let result = run(|| f(&mut wire::Reader::new(&input[..len]), &mut w));
        let keep = |w: wire::Writer| SCRATCH.with(|s| *s.borrow_mut() = w.0);
        match result {
            // A result of another shape than the TS type: JS runs the call through JSON.
            Err(e) if e.reason.starts_with(wire::MISMATCH) => {
                keep(w);
                return Ok(f64::NAN);
            }
            Err(e) => {
                keep(w);
                let mut m = wire::Writer::default();
                m.string16(&e.reason);
                // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
                let out = unsafe { output.as_mut() };
                if m.0.len() > out.len() {
                    return Err(e);
                }
                out[..m.0.len()].copy_from_slice(&m.0);
                return Ok(f64::INFINITY);
            }
            Ok(()) => {}
        }
        // SAFETY: the call is synchronous; JS does not touch `output` until it returns.
        let out = unsafe { output.as_mut() };
        let n = w.0.len();
        if n > out.len() {
            PENDING.with(|p| *p.borrow_mut() = w.0);
            return Ok(-(n as f64));
        }
        out[..n].copy_from_slice(&w.0);
        keep(w);
        Ok(n as f64)
    })
}

/// `visibleOrder` over the binary wire.
#[napi(js_name = "visibleOrderWire")]
pub fn visible_order_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let draft_order: Vec<String> = r.list(|r| r.string16())?;
        let removed: Vec<String> = r.list(|r| r.string16())?;
        let out = &port::visible_order(draft_order, removed)?;
        w.tag(1);
        w.count(out.len());
        for x0 in out.iter() {
            w.string16(x0);
        }
        Ok(())
    })
}

/// `draftDirty` over the binary wire.
#[napi(js_name = "draftDirtyWire")]
pub fn draft_dirty_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let saved_order: Vec<String> = r.list(|r| r.string16())?;
        let draft_order: Vec<String> = r.list(|r| r.string16())?;
        let removed: Vec<String> = r.list(|r| r.string16())?;
        let out = &port::draft_dirty(saved_order, draft_order, removed)?;
        w.bool(*out);
        Ok(())
    })
}

/// `moveFavorite` over the binary wire.
#[napi(js_name = "moveFavoriteWire")]
pub fn move_favorite_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let draft_order: Vec<String> = r.list(|r| r.string16())?;
        let removed: Vec<String> = r.list(|r| r.string16())?;
        let index: f64 = r.f64()?;
        let up: bool = r.bool()?;
        let out = &port::move_favorite(draft_order, removed, index, up)?;
        w.tag(1);
        w.count(out.len());
        for x0 in out.iter() {
            w.string16(x0);
        }
        Ok(())
    })
}

static S_SAVE_PAYLOAD_OUT: wire::Schema = wire::Schema::Obj(&[
    ("order", wire::Schema::List(&wire::Schema::Str16)),
    ("removed", wire::Schema::List(&wire::Schema::Str16)),
]);

/// `savePayload` over the binary wire.
#[napi(js_name = "savePayloadWire")]
pub fn save_payload_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let draft_order: Vec<String> = r.list(|r| r.string16())?;
        let removed: Vec<String> = r.list(|r| r.string16())?;
        let out = &port::save_payload(draft_order, removed)?;
        wire::write_value(w, out, &S_SAVE_PAYLOAD_OUT)?;
        Ok(())
    })
}

static S_BACKUP_MAPPINGS_0: wire::Schema = wire::Schema::List(&wire::Schema::Obj(&[
    ("id", wire::Schema::Str16),
    ("replacement", wire::Schema::OptJs(&wire::Schema::Str16)),
    ("skip", wire::Schema::Bool),
]));
static S_BACKUP_MAPPINGS_OUT: wire::Schema = wire::Schema::List(&wire::Schema::Obj(&[
    ("id", wire::Schema::Str16),
    ("path", wire::Schema::OptJs(&wire::Schema::Str16)),
    ("skip", wire::Schema::Bool),
]));

/// `backupMappings` over the binary wire.
#[napi(js_name = "backupMappingsWire")]
pub fn backup_mappings_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let projects: Vec<serde_json::Value> =
            r.list(|r| wire::read_value(r, S_BACKUP_MAPPINGS_0.inner()))?;
        let out = &port::backup_mappings(projects)?;
        w.tag(1);
        w.count(out.len());
        for x0 in out.iter() {
            wire::write_value(w, x0, S_BACKUP_MAPPINGS_OUT.inner())?;
        }
        Ok(())
    })
}

static S_BACKUP_UNAVAILABLE_0: wire::Schema = wire::Schema::List(&wire::Schema::Obj(&[
    ("available", wire::Schema::Bool),
    ("skip", wire::Schema::Bool),
    ("remote", wire::Schema::Bool),
]));

/// `backupUnavailable` over the binary wire.
#[napi(js_name = "backupUnavailableWire")]
pub fn backup_unavailable_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let projects: Vec<serde_json::Value> =
            r.list(|r| wire::read_value(r, S_BACKUP_UNAVAILABLE_0.inner()))?;
        let out = &port::backup_unavailable(projects)?;
        w.f64(*out);
        Ok(())
    })
}

static S_RESTORE_ENABLED_1: wire::Schema = wire::Schema::Dyn;

/// `restoreEnabled` over the binary wire.
#[napi(js_name = "restoreEnabledWire")]
pub fn restore_enabled_wire() -> napi::Result<f64> {
    wire_io(|r, w| {
        let draft: bool = r.bool()?;
        let projects: serde_json::Value = wire::read_value(r, &S_RESTORE_ENABLED_1)?;
        let out = &port::restore_enabled(draft, projects)?;
        w.bool(*out);
        Ok(())
    })
}
