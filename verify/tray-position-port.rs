#![forbid(unsafe_code)]

use serde_json::Value;

// Rust Anything represents negative zero in captured arguments as a tagged value.
// It is finite, so treat it like the zero Electron uses in this calculation.
fn normalize_zero(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        for field in object.values_mut() {
            if field.get("$num").and_then(Value::as_str) == Some("-0") {
                *field = Value::from(0);
            }
        }
    }
    value
}

pub fn calculate_tray_position(
    work_area: Value,
    tray_bounds: Value,
    window: Value,
    is_linux: bool,
) -> Result<Value, String> {
    let position = tray_core::tray_position::calculate_tray_position(
        serde_json::from_value(normalize_zero(work_area))
            .map_err(|_| "Expected finite tray dimensions")?,
        serde_json::from_value(normalize_zero(tray_bounds))
            .map_err(|_| "Expected finite tray dimensions")?,
        serde_json::from_value(normalize_zero(window))
            .map_err(|_| "Expected finite tray dimensions")?,
        is_linux,
    );
    serde_json::to_value(position).map_err(|error| error.to_string())
}
