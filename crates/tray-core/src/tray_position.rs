use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Deserialize)]
pub struct Rectangle {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Deserialize)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Position {
    pub x: f64,
    pub y: f64,
}

pub fn calculate_tray_position(
    work_area: Rectangle,
    tray_bounds: Rectangle,
    window: Size,
    is_linux: bool,
) -> Position {
    const PADDING: f64 = 12.0;

    let tray_center_x = tray_bounds.x + tray_bounds.width / 2.0;
    let tray_center_y = tray_bounds.y + tray_bounds.height / 2.0;
    let missing_tray = is_linux
        && tray_bounds.x == 0.0
        && tray_bounds.y == 0.0
        && tray_bounds.width == 0.0
        && tray_bounds.height == 0.0;
    let is_left = !missing_tray
        && tray_center_x - work_area.x < work_area.x + work_area.width - tray_center_x;
    let is_top = missing_tray
        || tray_center_y - work_area.y < work_area.y + work_area.height - tray_center_y;

    Position {
        x: if is_left {
            work_area.x + PADDING
        } else {
            work_area.x + work_area.width - window.width - PADDING
        },
        y: if is_top {
            work_area.y + PADDING
        } else {
            work_area.y + work_area.height - window.height - PADDING
        },
    }
}
