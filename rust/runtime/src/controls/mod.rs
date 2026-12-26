#![forbid(unsafe_code)]

pub mod actions;
pub mod batch;
pub mod caret;
pub mod characters;
pub mod clipboard;
pub mod code_entry;
pub mod editing;
pub mod field;
pub mod filter;
pub mod gesture;
pub mod hit;
pub mod input_keys;
pub mod keyboard;
pub mod menu;
pub mod menu_events;
pub mod page;
pub mod paging;
pub mod pickers;
pub mod pointer;
mod pose;
pub mod reveal;
pub mod scroll;
pub mod search;
pub mod seek;
pub mod segments;
pub mod segments_wheel;
pub mod step_slider;
pub mod submenu;
pub mod swipe;
pub mod swipe_wheel;
pub mod tabs;
pub mod tracking;
pub mod wheel;
pub mod widgets;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

fn swift_min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}
fn swift_max(a: f64, b: f64) -> f64 {
    if b >= a { b } else { a }
}
