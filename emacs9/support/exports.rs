// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! The functions of Emacs' haiku_support.h. Their names and what they take are Emacs'. Windows, views,
//! menus and scroll bars are numbers here, and a window and its view are the same.
//!
//! What a Plan 9 window does not have is left away: decorations, the order of windows of different
//! programs, dragging things between programs, and Haiku's own dialogs.

use crate::bitmap::bitmap;
use crate::canvas::Canvas;
use crate::fonts::{self, Face, Font};
use crate::menus::{Item, Menu, Tracker, What};
use crate::window::events::{Pair, MENU_BAR_RESIZE};
use crate::window::{display, listen, pointer, sleep, with, Number, Windows};
use rio::Rect;
use std::ffi::{c_char, c_double, c_int, c_long, c_void, CStr};
use std::ptr::null_mut;
use std::time::Duration;

type Id = *mut c_void;

fn number(it: Id) -> Number {
    it.addr()
}

unsafe fn text(it: *const c_char) -> String {
    if it.is_null() { String::new() } else { CStr::from_ptr(it).to_string_lossy().into_owned() }
}

/// Draws to a frame.
fn draw(view: Id, f: impl FnOnce(&mut Canvas)) {
    with(|w| {
        if let Some(frame) = w.frames.get_mut(&number(view)) {
            f(&mut frame.canvas);
        }
    });
}

fn on_frame(view: Id, f: impl FnOnce(&mut Windows, Number)) {
    with(|w| f(w, number(view)));
}

// The program and the screen.

#[no_mangle]
pub extern "C" fn BApplication_setup() -> Id {
    with(|w| w.menu_font = Font::plain());
    if fonts::faces().is_empty() {
        eprintln!("emacs: there are no fonts in /sys/lib/emacs9/fonts");
        std::process::exit(1);
    }
    display();
    listen();
    pointer(1)
}

/// Emacs' screen is rio's window.
#[no_mangle]
pub unsafe extern "C" fn be_get_screen_dimensions(width: *mut c_int, height: *mut c_int) {
    (*width, *height) = display().size();
}

#[no_mangle]
pub unsafe extern "C" fn be_get_explicit_workarea(_: *mut c_int, _: *mut c_int, _: *mut c_int, _: *mut c_int) -> bool {
    false
}

#[no_mangle]
pub unsafe extern "C" fn be_get_display_resolution(x: *mut c_double, y: *mut c_double) {
    (*x, *y) = (96.0, 96.0);
}

#[no_mangle]
pub extern "C" fn be_get_display_planes() -> c_int {
    24
}

#[no_mangle]
pub extern "C" fn be_get_display_color_cells() -> c_int {
    1 << 24
}

#[no_mangle]
pub extern "C" fn be_is_display_grayscale() -> bool {
    false
}

#[no_mangle]
pub extern "C" fn be_get_display_screens() -> c_int {
    1
}

#[no_mangle]
pub unsafe extern "C" fn be_get_version_string(to: *mut c_char, size: c_int) {
    let text = b"9front\0";
    to.copy_from(text.as_ptr().cast(), text.len().min(size as usize));
}

/// Emacs knows some names of colours from Haiku, and all of them have to be there.
#[no_mangle]
pub unsafe extern "C" fn be_get_ui_color(name: *const c_char, color: *mut u32) -> c_int {
    let name = text(name);
    *color = match () {
        _ if name.contains("SELECTED_BACKGROUND") => 0xFFEE_EE9E,
        _ if name.contains("LINK") => 0xFF00_0099,
        _ if name.contains("TEXT") || name.contains("MARK") => 0xFF00_0000,
        _ if name.contains("DOCUMENT") || name.contains("LIST") => 0xFFFF_FFFF,
        _ if name.contains("BACKGROUND") => 0xFFEA_FFFF,
        _ => 0xFF99_994C,
    };
    0
}

/// Plan 9 has no sound for this. Emacs can flash instead: see visible-bell.
#[no_mangle]
pub extern "C" fn haiku_ring_bell() {}

#[no_mangle]
pub extern "C" fn be_warp_pointer(_: c_int, _: c_int) {}

// Colours.

/// Hue, saturation and lightness, all up to 1.
#[no_mangle]
pub unsafe extern "C" fn rgb_color_hsl(rgb: u32, h: *mut c_double, s: *mut c_double, l: *mut c_double) {
    let [red, green, blue] = [16, 8, 0].map(|shift| (rgb >> shift & 0xFF) as f64 / 255.0);
    let (most, least) = (red.max(green).max(blue), red.min(green).min(blue));
    let range = most - least;
    *l = (most + least) / 2.0;
    (*h, *s) = (0.0, 0.0);
    if range > 0.0 {
        *s = range / (1.0 - (2.0 * *l - 1.0).abs());
        let sixth = match most {
            _ if most == red => (green - blue) / range,
            _ if most == green => 2.0 + (blue - red) / range,
            _ => 4.0 + (red - green) / range,
        };
        *h = (sixth / 6.0).rem_euclid(1.0);
    }
}

#[no_mangle]
pub unsafe extern "C" fn hsl_color_rgb(h: c_double, s: c_double, l: c_double, rgb: *mut u32) {
    let chroma = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let channel = |from: f64| {
        let at = (h * 6.0 + from).rem_euclid(6.0);
        let part = (2.0 - (at - 3.0).abs()).clamp(0.0, 1.0);
        ((l + chroma * (0.5 - part)).clamp(0.0, 1.0) * 255.0).round() as u32
    };
    *rgb = channel(0.0) << 16 | channel(4.0) << 8 | channel(2.0);
}

// Windows.

#[no_mangle]
pub unsafe extern "C" fn BWindow_new(view: *mut Id) -> Id {
    let window = with(|w| pointer(w.new_frame()));
    *view = window;
    window
}

#[no_mangle]
pub extern "C" fn BWindow_quit(window: Id) {
    on_frame(window, |w, it| w.delete_frame(it));
}

/// It goes with its window.
#[no_mangle]
pub extern "C" fn BView_emacs_delete(_: Id) {}

#[no_mangle]
pub extern "C" fn BWindow_set_offset(window: Id, x: c_int, y: c_int) {
    on_frame(window, |w, it| w.move_to(it, x, y));
}

/// Of a child frame, in its parent.
#[no_mangle]
pub extern "C" fn EmacsWindow_move_weak_child(_: Id, child: Id, x: c_int, y: c_int) {
    on_frame(child, |w, it| w.move_to(it, x, y));
}

/// Hides rio's window.
#[no_mangle]
pub extern "C" fn BWindow_iconify(_: Id) {
    let _ = std::fs::write("/dev/wctl", "hide");
}

#[no_mangle]
pub extern "C" fn BWindow_set_visible(window: Id, visible: c_int) {
    on_frame(window, |w, it| w.set_visible(it, visible != 0));
}

#[no_mangle]
pub unsafe extern "C" fn BWindow_retitle(window: Id, title: *const c_char) {
    let title = text(title);
    on_frame(window, |w, it| {
        if let Some(frame) = w.frames.get_mut(&it) {
            frame.title = title;
        }
        w.show_title();
    });
}

#[no_mangle]
pub extern "C" fn BWindow_resize(window: Id, width: c_int, height: c_int) {
    on_frame(window, |w, it| w.resize(it, width, height));
}

#[no_mangle]
pub extern "C" fn BWindow_activate(window: Id) {
    on_frame(window, |w, it| {
        w.raise(it);
        w.activate(it);
    });
}

#[no_mangle]
pub extern "C" fn BWindow_center_on_screen(_: Id) {}

#[no_mangle]
pub extern "C" fn BWindow_change_decoration(_: Id, _: c_int) {}

#[no_mangle]
pub extern "C" fn BWindow_set_tooltip_decoration(window: Id) {
    with(|w| w.frames.get_mut(&number(window)).into_iter().for_each(|frame| frame.tooltip = true));
}

#[no_mangle]
pub extern "C" fn BWindow_set_override_redirect(_: Id, _: bool) {}

#[no_mangle]
pub extern "C" fn BWindow_set_avoid_focus(window: Id, avoid: c_int) {
    with(|w| w.frames.get_mut(&number(window)).into_iter().for_each(|frame| frame.shy = avoid != 0));
}

#[no_mangle]
pub extern "C" fn BWindow_set_size_alignment(_: Id, _: c_int, _: c_int) {}

#[no_mangle]
pub extern "C" fn BWindow_sync(_: Id) {}

#[no_mangle]
pub extern "C" fn BWindow_Flush(_: Id) {}

#[no_mangle]
pub extern "C" fn BWindow_send_behind(_: Id, other: Id) {
    on_frame(other, |w, it| w.raise(it));
}

#[no_mangle]
pub extern "C" fn BWindow_is_active(window: Id) -> bool {
    with(|w| w.is_active(number(window)))
}

#[no_mangle]
pub unsafe extern "C" fn BWindow_dimensions(window: Id, width: *mut c_int, height: *mut c_int) {
    let rect = frame_rect(window);
    (*width, *height) = (rect.width, rect.height);
}

fn frame_rect(window: Id) -> Rect {
    with(|w| w.frames.get(&number(window)).map(|frame| frame.rect).unwrap_or_default())
}

#[no_mangle]
pub extern "C" fn BWindow_set_z_group(_: Id, _: c_int) {}

#[no_mangle]
pub extern "C" fn BWindow_set_sticky(_: Id, _: bool) {}

#[no_mangle]
pub extern "C" fn EmacsWindow_parent_to(window: Id, parent: Id) {
    on_frame(window, |w, it| w.set_parent(it, number(parent)));
}

#[no_mangle]
pub extern "C" fn EmacsWindow_unparent(window: Id) {
    on_frame(window, |w, it| w.set_parent(it, 0));
}

#[no_mangle]
pub unsafe extern "C" fn be_get_window_decorator_dimensions(
    _: Id,
    left: *mut c_int,
    top: *mut c_int,
    right: *mut c_int,
    bottom: *mut c_int,
) {
    for side in [left, top, right, bottom] {
        if !side.is_null() {
            *side = 0;
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn be_get_window_decorator_frame(
    window: Id,
    left: *mut c_int,
    top: *mut c_int,
    width: *mut c_int,
    height: *mut c_int,
) {
    let rect = frame_rect(window);
    (*left, *top, *width, *height) = (rect.x, rect.y, rect.width, rect.height);
}

#[no_mangle]
pub extern "C" fn be_send_move_frame_event(_: Id) {}

/// It always fills rio's window.
#[no_mangle]
pub extern "C" fn be_set_window_fullscreen_mode(_: Id, _: c_int) {}

#[no_mangle]
pub extern "C" fn be_lock_window(_: Id) {}

#[no_mangle]
pub extern "C" fn be_unlock_window(_: Id) {}

#[no_mangle]
pub extern "C" fn be_set_use_frame_synchronization(_: Id, _: bool) {}

#[no_mangle]
pub extern "C" fn be_clear_grab_view() {
    with(|w| w.clear_grab());
}

// Views.

#[no_mangle]
pub extern "C" fn EmacsView_set_up_double_buffering(_: Id) {}

#[no_mangle]
pub extern "C" fn EmacsView_disable_double_buffering(_: Id) {}

#[no_mangle]
pub extern "C" fn EmacsView_double_buffered_p(_: Id) -> c_int {
    1
}

#[no_mangle]
pub extern "C" fn EmacsView_flip_and_blit(view: Id) {
    on_frame(view, |w, it| w.show(it, None));
}

#[no_mangle]
pub extern "C" fn BView_resize_to(view: Id, width: c_int, height: c_int) {
    on_frame(view, |w, it| w.set_canvas(it, width.max(1), height.max(1)));
}

/// What is drawn to is known, so that the next two need not tell.
#[no_mangle]
pub extern "C" fn BView_draw_lock(_: Id, _: bool, _: c_int, _: c_int, _: c_int, _: c_int) {}

#[no_mangle]
pub extern "C" fn BView_draw_unlock(_: Id) {}

#[no_mangle]
pub extern "C" fn BView_invalidate_region(view: Id, x: c_int, y: c_int, width: c_int, height: c_int) {
    draw(view, |canvas| canvas.touch(&Rect::new(x, y, width, height)));
}

#[no_mangle]
pub extern "C" fn BView_invalidate(view: Id) {
    draw(view, |canvas| canvas.touch(&canvas.all()));
}

#[no_mangle]
pub extern "C" fn BView_set_view_cursor(view: Id, cursor: Id) {
    on_frame(view, |w, it| w.set_frame_cursor(it, number(cursor)));
}

#[no_mangle]
pub unsafe extern "C" fn BView_get_mouse(view: Id, x: *mut c_int, y: *mut c_int) {
    let (mouse, rect) = (with(|w| w.mouse), frame_rect(view));
    (*x, *y) = (mouse.0 - rect.x, mouse.1 - rect.y);
}

#[no_mangle]
pub unsafe extern "C" fn BView_convert_to_screen(view: Id, x: *mut c_int, y: *mut c_int) {
    let rect = frame_rect(view);
    (*x, *y) = (*x + rect.x, *y + rect.y);
}

#[no_mangle]
pub unsafe extern "C" fn BView_convert_from_screen(view: Id, x: *mut c_int, y: *mut c_int) {
    let rect = frame_rect(view);
    (*x, *y) = (*x - rect.x, *y - rect.y);
}

// Drawing.

#[no_mangle]
pub extern "C" fn BView_StartClip(view: Id) {
    draw(view, |canvas| canvas.save());
}

#[no_mangle]
pub extern "C" fn BView_EndClip(view: Id) {
    draw(view, |canvas| canvas.restore());
}

#[no_mangle]
pub extern "C" fn BView_ClipToRect(view: Id, x: c_int, y: c_int, width: c_int, height: c_int) {
    draw(view, |canvas| canvas.clip(&Rect::new(x, y, width, height)));
}

#[no_mangle]
pub extern "C" fn BView_ClipToInverseRect(view: Id, x: c_int, y: c_int, width: c_int, height: c_int) {
    draw(view, |canvas| canvas.clip_out(&Rect::new(x, y, width, height)));
}

#[no_mangle]
pub extern "C" fn BView_SetHighColor(view: Id, color: u32) {
    draw(view, |canvas| canvas.set_high(color));
}

#[no_mangle]
pub extern "C" fn BView_SetLowColor(view: Id, color: u32) {
    draw(view, |canvas| canvas.set_low(color));
}

#[no_mangle]
pub extern "C" fn BView_SetViewColor(view: Id, color: u32) {
    with(|w| w.frames.get_mut(&number(view)).into_iter().for_each(|frame| frame.background = color));
}

#[no_mangle]
pub extern "C" fn BView_SetPenSize(view: Id, size: c_int) {
    draw(view, |canvas| canvas.set_pen_size(size));
}

#[no_mangle]
pub extern "C" fn BView_MovePenTo(view: Id, x: c_int, y: c_int) {
    draw(view, |canvas| canvas.move_pen(x, y));
}

/// The font is valid until BFont_close, and only Emacs' main thread uses it.
#[no_mangle]
pub extern "C" fn BView_SetFont(view: Id, font: Id) {
    with(|w| w.frames.get_mut(&number(view)).into_iter().for_each(|frame| frame.font = font.cast()));
}

#[no_mangle]
pub unsafe extern "C" fn BView_DrawString(view: Id, text: *const c_char, length: isize) {
    let text = std::slice::from_raw_parts(text.cast(), length.max(0) as usize);
    with(|w| {
        let Some(frame) = w.frames.get_mut(&number(view)) else { return };
        if let Some(font) = frame.font.as_mut() {
            frame.canvas.text(font, text);
        }
    });
}

#[no_mangle]
pub unsafe extern "C" fn BView_DrawChar(view: Id, c: c_char) {
    BView_DrawString(view, &c, 1);
}

#[no_mangle]
pub extern "C" fn BView_FillRectangle(view: Id, x: c_int, y: c_int, width: c_int, height: c_int) {
    draw(view, |canvas| canvas.fill(&Rect::new(x, y, width, height)));
}

/// Both corners are in it.
#[no_mangle]
pub extern "C" fn BView_FillRectangleAbs(view: Id, x: c_int, y: c_int, right: c_int, bottom: c_int) {
    draw(view, |canvas| canvas.fill(&Rect::new(x, y, right - x + 1, bottom - y + 1)));
}

#[no_mangle]
pub extern "C" fn BView_StrokeRectangle(view: Id, x: c_int, y: c_int, width: c_int, height: c_int) {
    draw(view, |canvas| canvas.stroke(&Rect::new(x, y, width, height)));
}

#[no_mangle]
pub extern "C" fn BView_StrokeLine(view: Id, x: c_int, y: c_int, to_x: c_int, to_y: c_int) {
    draw(view, |canvas| canvas.line((x, y), (to_x, to_y)));
}

#[no_mangle]
pub extern "C" fn BView_FillTriangle(view: Id, a: c_int, b: c_int, c: c_int, d: c_int, e: c_int, f: c_int) {
    draw(view, |canvas| canvas.triangle([(a, b), (c, d), (e, f)]));
}

#[no_mangle]
pub extern "C" fn BView_InvertRect(view: Id, x: c_int, y: c_int, width: c_int, height: c_int) {
    draw(view, |canvas| canvas.invert(&Rect::new(x, y, width, height)));
}

#[no_mangle]
pub extern "C" fn BView_CopyBits(
    view: Id,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
    to_x: c_int,
    to_y: c_int,
    _: c_int,
    _: c_int,
) {
    draw(view, |canvas| canvas.copy(&Rect::new(x, y, width, height), to_x, to_y));
}

/// Draws a part of the picture, which comes first, to an area of the view.
#[no_mangle]
pub unsafe extern "C" fn BView_DrawBitmap(
    view: Id,
    it: Id,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
    to_x: c_int,
    to_y: c_int,
    to_width: c_int,
    to_height: c_int,
    smooth: bool,
) {
    let (from, to) = (Rect::new(x, y, width, height), Rect::new(to_x, to_y, to_width, to_height));
    draw(view, |canvas| canvas.bitmap(bitmap(it), &from, &to, smooth));
}

#[no_mangle]
pub unsafe extern "C" fn be_draw_bitmap_with_mask(
    view: Id,
    it: Id,
    mask: Id,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
    to_x: c_int,
    to_y: c_int,
    to_width: c_int,
    to_height: c_int,
    smooth: bool,
) {
    let (from, to) = (Rect::new(x, y, width, height), Rect::new(to_x, to_y, to_width, to_height));
    draw(view, |canvas| canvas.bitmap_with_mask(bitmap(it), bitmap(mask), &from, &to, smooth));
}

#[no_mangle]
pub unsafe extern "C" fn be_draw_image_mask(
    mask: Id,
    view: Id,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
    to_x: c_int,
    to_y: c_int,
    to_width: c_int,
    to_height: c_int,
    color: u32,
) {
    let (from, to) = (Rect::new(x, y, width, height), Rect::new(to_x, to_y, to_width, to_height));
    draw(view, |canvas| canvas.mask(bitmap(mask), &from, &to, color));
}

#[no_mangle]
pub unsafe extern "C" fn BView_DrawBitmapWithEraseOp(view: Id, it: Id, x: c_int, y: c_int, width: c_int, height: c_int) {
    draw(view, |canvas| canvas.bitmap_erasing(bitmap(it), &Rect::new(x, y, width, height)));
}

/// The size of the picture is -1 for all of it.
#[no_mangle]
pub unsafe extern "C" fn BView_DrawBitmapTiled(
    view: Id,
    it: Id,
    _: c_int,
    _: c_int,
    width: c_int,
    height: c_int,
    to_x: c_int,
    to_y: c_int,
    to_width: c_int,
    to_height: c_int,
) {
    let whole = |size: c_int| if size < 0 { c_int::MAX } else { size };
    let to = Rect::new(to_x, to_y, to_width, to_height);
    draw(view, |canvas| canvas.bitmap_tiled(bitmap(it), whole(width), whole(height), &to));
}

#[no_mangle]
pub extern "C" fn be_apply_affine_transform(
    view: Id,
    a: c_double,
    b: c_double,
    left: c_double,
    c: c_double,
    d: c_double,
    top: c_double,
) {
    draw(view, |canvas| canvas.set_matrix([a, b, left, c, d, top]));
}

/// Which place of a picture was clicked.
#[no_mangle]
pub unsafe extern "C" fn be_apply_inverse_transform(
    matrix: *const [[c_double; 3]; 3],
    x: c_int,
    y: c_int,
    to_x: *mut c_int,
    to_y: *mut c_int,
) {
    let [[a, b, left], [c, d, top], _] = *matrix;
    let (size, x, y) = (a * d - b * c, x as f64 - left, y as f64 - top);
    *to_x = ((d * x - b * y) / size).floor() as c_int;
    *to_y = ((a * y - c * x) / size).floor() as c_int;
}

// Cursors. Each is its number in haiku_support.h, and nearly all are rio's arrow.

const NO_CURSOR: usize = 12;
const SIDEWAYS: [usize; 3] = [16, 18, 24];
const UP_AND_DOWN: [usize; 3] = [15, 17, 23];

#[no_mangle]
pub extern "C" fn be_create_cursor_from_id(id: c_int) -> Id {
    pointer(id as usize)
}

#[no_mangle]
pub extern "C" fn be_create_pixmap_cursor(_: Id, _: c_int, _: c_int) -> Id {
    pointer(1)
}

#[no_mangle]
pub extern "C" fn be_delete_cursor(_: Id) {}

/// As in cursor(6), or nothing for the arrow.
pub fn cursor_shape(id: usize) -> Option<[u8; 72]> {
    let sideways = SIDEWAYS.contains(&id);
    if !sideways && !UP_AND_DOWN.contains(&id) && id != NO_CURSOR {
        return None;
    }
    let mut cursor = [0; 72];
    if id == NO_CURSOR {
        return Some(cursor);
    }
    // Two arrows, and the same one larger behind them.
    let arrow = |x: i32, y: i32| {
        let (along, across) = if sideways { (x, y) } else { (y, x) };
        let (along, across) = ((2 * along - 15).abs(), (2 * across - 15).abs());
        (across <= 1 && along < 13) || (along >= 5 && across + along <= 14)
    };
    for (x, y) in (0..16).flat_map(|y| (0..16).map(move |x| (x, y))) {
        let near = (-1..=1).any(|i| (-1..=1).any(|j| arrow(x + i, y + j)));
        let (byte, bit) = ((y * 2 + x / 8) as usize, 0x80 >> (x % 8));
        cursor[8 + byte] |= if near { bit } else { 0 };
        cursor[40 + byte] |= if arrow(x, y) { bit } else { 0 };
    }
    cursor[..4].copy_from_slice(&(-8i32).to_le_bytes());
    cursor[4..8].copy_from_slice(&(-8i32).to_le_bytes());
    Some(cursor)
}

// Scroll bars.

#[no_mangle]
pub extern "C" fn be_make_scroll_bar_for_view(view: Id, horizontal: c_int, x: c_int, y: c_int, right: c_int, bottom: c_int) -> Id {
    let rect = Rect::new(x, y, right - x + 1, bottom - y + 1);
    with(|w| pointer(w.new_bar(number(view), horizontal != 0, rect)))
}

#[no_mangle]
pub extern "C" fn BScrollBar_delete(bar: Id) {
    with(|w| w.delete_bar(number(bar)));
}

/// As wide as acme's.
#[no_mangle]
pub extern "C" fn BScrollBar_default_size(_: c_int) -> c_int {
    14
}

/// Emacs only moves scroll bars with this.
#[no_mangle]
pub extern "C" fn BView_move_frame(bar: Id, x: c_int, y: c_int, right: c_int, bottom: c_int) {
    with(|w| w.move_bar(number(bar), Rect::new(x, y, right - x + 1, bottom - y + 1)));
}

#[no_mangle]
pub extern "C" fn BView_scroll_bar_update(bar: Id, portion: c_int, whole: c_int, position: c_int, dragging: c_int, _: bool) {
    with(|w| w.update_bar(number(bar), portion, whole, position, dragging));
}

#[no_mangle]
pub extern "C" fn BView_publish_scroll_bar(_: Id, _: c_int, _: c_int, _: c_int, _: c_int) {}

#[no_mangle]
pub extern "C" fn BView_forget_scroll_bar(_: Id, _: c_int, _: c_int, _: c_int, _: c_int) {}

#[no_mangle]
pub extern "C" fn BView_inside_scroll_bar(view: Id, x: c_int, y: c_int) -> bool {
    with(|w| w.inside_bar(number(view), x, y))
}

// Menus.

fn new_menu() -> Number {
    with(|w| {
        let number = w.new_number();
        w.menus.insert(number, Menu::default());
        number
    })
}

fn add_item(menu: Id, item: Item) {
    with(|w| w.menus.entry(number(menu)).or_default().items.push(item));
}

fn delete_items(w: &mut Windows, menu: Number, range: std::ops::Range<usize>) {
    let Some(menu) = w.menus.get_mut(&menu) else { return };
    let end = range.end.min(menu.items.len());
    let items: Vec<Item> = menu.items.drain(range.start.min(end)..end).collect();
    for sub in items.into_iter().map(|item| item.sub).filter(|&sub| sub != 0) {
        delete_menu(w, sub);
    }
}

fn delete_menu(w: &mut Windows, menu: Number) {
    delete_items(w, menu, 0..usize::MAX);
    w.menus.remove(&menu);
}

#[no_mangle]
pub extern "C" fn BPopUpMenu_new(_: *const c_char) -> Id {
    pointer(new_menu())
}

#[no_mangle]
pub extern "C" fn BPopUpMenu_delete(menu: Id) {
    on_frame(menu, delete_menu);
}

#[no_mangle]
pub unsafe extern "C" fn BMenu_add_item(
    menu: Id,
    label: *const c_char,
    data: Id,
    enabled: bool,
    marked: bool,
    _: bool,
    _: Id,
    key: *const c_char,
    _: *const c_char,
) {
    let item = Item::new(What::Item, text(label));
    add_item(menu, Item { key: text(key), data: number(data), enabled, marked, ..item });
}

#[no_mangle]
pub extern "C" fn BMenu_add_separator(menu: Id) {
    add_item(menu, Item::new(What::Separator, String::new()));
}

#[no_mangle]
pub unsafe extern "C" fn BMenu_add_title(menu: Id, title: *const c_char) {
    add_item(menu, Item::new(What::Title, text(title)));
}

#[no_mangle]
pub unsafe extern "C" fn BMenu_new_submenu(menu: Id, label: *const c_char, enabled: bool) -> Id {
    let sub = new_menu();
    add_item(menu, Item { sub, enabled, ..Item::new(What::Item, text(label)) });
    pointer(sub)
}

#[no_mangle]
pub unsafe extern "C" fn BMenu_new_menu_bar_submenu(menu: Id, label: *const c_char) -> Id {
    BMenu_new_submenu(menu, label, true)
}

#[no_mangle]
pub extern "C" fn BMenu_count_items(menu: Id) -> c_int {
    with(|w| w.menus.get(&number(menu)).map_or(0, |menu| menu.items.len() as c_int))
}

/// Emacs asks only for titles of the menu bar, each of which is the menu that it opens.
#[no_mangle]
pub extern "C" fn BMenu_item_at(menu: Id, index: c_int) -> Id {
    with(|w| w.menus.get(&number(menu)).and_then(|menu| menu.items.get(index as usize)).map_or(null_mut(), |item| pointer(item.sub)))
}

#[no_mangle]
pub extern "C" fn BMenu_item_get_menu(item: Id) -> Id {
    item
}

#[no_mangle]
pub unsafe extern "C" fn BMenu_item_set_label(item: Id, label: *const c_char) {
    let (label, sub) = (text(label), number(item));
    with(|w| {
        for item in w.menus.values_mut().flat_map(|menu| &mut menu.items).filter(|item| item.sub == sub) {
            if item.label != label {
                item.label.clone_from(&label);
            }
        }
        touch_bars(w);
    });
}

/// So that they are shown with what Emacs draws next.
fn touch_bars(w: &mut Windows) {
    let height = Menu::bar_height(w.menu_font.as_ref());
    for frame in w.frames.values_mut().filter(|frame| frame.menu_bar != 0) {
        frame.canvas.touch(&Rect::new(0, 0, frame.canvas.width, height));
    }
}

#[no_mangle]
pub extern "C" fn BMenu_delete_all(menu: Id) {
    on_frame(menu, |w, menu| delete_items(w, menu, 0..usize::MAX));
}

#[no_mangle]
pub extern "C" fn BMenu_delete_from(menu: Id, start: c_int, count: c_int) {
    on_frame(menu, |w, menu| {
        delete_items(w, menu, start as usize..(start + count) as usize);
        touch_bars(w);
    });
}

#[no_mangle]
pub extern "C" fn BMenuBar_new(view: Id) -> Id {
    let bar = new_menu();
    on_frame(view, |w, it| {
        let height = Menu::bar_height(w.menu_font.as_ref());
        if let Some(frame) = w.frames.get_mut(&it) {
            frame.menu_bar = bar;
            let x = frame.canvas.width;
            w.send(MENU_BAR_RESIZE, Pair { window: view, x, y: height });
        }
        touch_bars(w);
    });
    pointer(bar)
}

#[no_mangle]
pub extern "C" fn BMenuBar_delete(bar: Id) {
    on_frame(bar, |w, bar| {
        touch_bars(w);
        for frame in w.frames.values_mut().filter(|frame| frame.menu_bar == bar) {
            frame.menu_bar = 0;
        }
        delete_menu(w, bar);
    });
}

fn open_menu(bar: Id, x: Option<c_int>) -> bool {
    with(|w| {
        let frame = w.frames.iter().find(|(_, frame)| frame.menu_bar == number(bar)).map(|(&it, _)| it);
        frame.is_some_and(|frame| w.tracker.is_none() && Tracker::start_bar(w, frame, x))
    })
}

#[no_mangle]
pub extern "C" fn BMenuBar_start_tracking(bar: Id) -> bool {
    open_menu(bar, None)
}

#[no_mangle]
pub unsafe extern "C" fn be_replay_menu_bar_event(bar: Id, event: *const Pair) -> bool {
    open_menu(bar, Some((*event).x))
}

#[repr(C)]
pub struct Time {
    seconds: i64,
    nanoseconds: c_long,
}

/// Waits until a menu is closed, and returns what was chosen in it. Calls `wait` all the time for how
/// long it may wait, and `help` with items that the mouse is over.
unsafe fn track(mut wait: impl FnMut() -> Duration, mut help: impl FnMut(Number)) -> Number {
    loop {
        let most = wait();
        let (result, item) = with(|w| (w.result.take(), w.help.take()));
        if let Some(item) = item {
            help(item);
        }
        if let Some(result) = result {
            return result;
        }
        // Not longer, as it could have ended just before.
        sleep(most.min(Duration::from_millis(50)));
    }
}

#[no_mangle]
pub unsafe extern "C" fn BMenu_run(
    menu: Id,
    x: c_int,
    y: c_int,
    help: unsafe extern "C" fn(Id, Id),
    _: unsafe extern "C" fn(),
    _: unsafe extern "C" fn(),
    pending: unsafe extern "C" fn() -> Time,
    data: Id,
) -> Id {
    if !with(|w| Tracker::start_popup(w, number(menu), x, y)) {
        return null_mut();
    }
    let wait = || {
        let time = pending();
        if time.nanoseconds < 0 { Duration::MAX } else { Duration::new(time.seconds.max(0) as u64, time.nanoseconds as u32) }
    };
    pointer(track(wait, |item| help(pointer(item), data)))
}

// Dialogs: a text, and buttons below it.

#[no_mangle]
pub unsafe extern "C" fn BAlert_new(title: *const c_char, _: c_int) -> Id {
    let alert = pointer(new_menu());
    for line in text(title).lines() {
        add_item(alert, Item::new(What::Title, line.into()));
    }
    BMenu_add_separator(alert);
    alert
}

/// A button is the number of its dialog, and then its own, from 1.
fn button(id: Id) -> (Number, usize) {
    (number(id) >> 8, number(id) & 0xFF)
}

#[no_mangle]
pub unsafe extern "C" fn BAlert_add_button(alert: Id, label: *const c_char) -> Id {
    let label = text(label);
    with(|w| {
        let Some(menu) = w.menus.get_mut(&number(alert)) else { return null_mut() };
        let data = menu.items.iter().filter(|item| item.data != 0).count() + 1;
        menu.items.push(Item { data, ..Item::new(What::Item, label) });
        pointer(number(alert) << 8 | data)
    })
}

#[no_mangle]
pub extern "C" fn BButton_set_enabled(id: Id, enabled: c_int) {
    let (alert, data) = button(id);
    with(|w| {
        let Some(menu) = w.menus.get_mut(&alert) else { return };
        menu.items.iter_mut().filter(|item| item.data == data).for_each(|item| item.enabled = enabled != 0);
    });
}

#[no_mangle]
pub extern "C" fn BAlert_set_offset_spacing(_: Id) {}

/// Returns which button it was, or -1, and deletes the dialog.
#[no_mangle]
pub unsafe extern "C" fn BAlert_go(
    alert: Id,
    _: unsafe extern "C" fn(),
    _: unsafe extern "C" fn(),
    pending: unsafe extern "C" fn(),
) -> i32 {
    let chosen = if with(|w| Tracker::start_dialog(w, number(alert))) {
        let wait = || {
            pending();
            Duration::MAX
        };
        track(wait, |_| ())
    } else {
        0
    };
    BAlert_delete(alert);
    chosen as i32 - 1
}

#[no_mangle]
pub extern "C" fn BAlert_delete(alert: Id) {
    BPopUpMenu_delete(alert);
}

/// Emacs shows its own tooltips, as lisp/plan9.el says.
#[no_mangle]
pub extern "C" fn BView_set_tooltip(_: Id, _: *const c_char) {}

#[no_mangle]
pub extern "C" fn BView_show_tooltip(_: Id) {}

#[no_mangle]
pub extern "C" fn be_show_sticky_tooltip(_: Id, _: *const c_char, _: c_int, _: c_int) {}

// Emacs asks in the minibuffer instead.

#[no_mangle]
pub extern "C" fn be_popup_file_dialog(
    _: c_int,
    _: *const c_char,
    _: c_int,
    _: c_int,
    _: Id,
    _: *const c_char,
    _: *const c_char,
    _: unsafe extern "C" fn(),
) -> *mut c_char {
    null_mut()
}

#[no_mangle]
pub extern "C" fn be_select_font(
    _: unsafe extern "C" fn(),
    _: unsafe extern "C" fn() -> bool,
    _: Id,
    _: Id,
    _: *mut c_int,
    _: bool,
    _: c_int,
    _: c_int,
    _: c_int,
    _: bool,
    _: *mut bool,
) -> bool {
    false
}

// Nothing can be dragged out of a window.

#[no_mangle]
pub extern "C" fn be_drag_message(
    _: Id,
    _: Id,
    _: bool,
    _: unsafe extern "C" fn(),
    _: unsafe extern "C" fn(),
    _: unsafe extern "C" fn(),
    _: unsafe extern "C" fn() -> bool,
) -> bool {
    false
}

#[no_mangle]
pub extern "C" fn be_drag_and_drop_in_progress() -> bool {
    false
}

// Fonts.

type Name = [c_char; 64];

const FAMILY: c_int = 1;
const STYLE: c_int = 1 << 1;
const SLANT: c_int = 1 << 2;
const WEIGHT: c_int = 1 << 3;
const SPACING: c_int = 1 << 4;
const WANTED: c_int = 1 << 5;
const NEED_ONE_OF: c_int = 1 << 6;
const WIDTH: c_int = 1 << 7;
const LANGUAGE: c_int = 1 << 8;
const INDICES: c_int = 1 << 9;
const ANTIALIAS: c_int = 1 << 10;

const OBLIQUE: c_int = 0;
const UPRIGHT: c_int = 1;
const ITALIC: c_int = 2;

#[repr(C)]
#[derive(Clone)]
pub struct Pattern {
    specified: c_int,
    next: *mut Pattern,
    last: *mut Pattern,
    next_family: *mut Pattern,
    family: Name,
    style: Name,
    fixed: c_int,
    slant: c_int,
    width: c_int,
    language: c_int,
    weight: c_int,
    wanted: *mut c_int,
    wanted_count: c_int,
    need_one_of: *mut c_int,
    need_one_of_count: c_int,
    family_index: c_int,
    style_index: c_int,
    oblique_seen: c_int,
    antialias: c_int,
}

fn name(text: &str) -> Name {
    let mut name = [0; 64];
    for (to, &from) in name[..63].iter_mut().zip(text.as_bytes()) {
        *to = from as c_char;
    }
    name
}

fn same(a: &Name, b: &str) -> bool {
    let length = a.iter().position(|&c| c == 0).unwrap_or(64);
    // SAFETY: bytes.
    let a = unsafe { std::slice::from_raw_parts(a.as_ptr().cast::<u8>(), length) };
    a.eq_ignore_ascii_case(b.as_bytes())
}

/// As haiku_font_weight has it, which is not in order.
fn weight(face: &Face) -> c_int {
    match face.weight {
        0..150 => 0,
        150..250 => 40,
        250..330 => 50,
        330..380 => 75,
        380..450 => 100,
        450..550 => 2000,
        550..650 => 180,
        650..750 => 200,
        750..850 => 205,
        _ => 1000,
    }
}

fn slant(face: &Face) -> c_int {
    match () {
        _ if face.oblique || face.style.contains("Oblique") => OBLIQUE,
        _ if face.italic => ITALIC,
        _ => UPRIGHT,
    }
}

fn width(face: &Face) -> c_int {
    face.width as c_int - 1
}

unsafe fn numbers<'a>(list: *const c_int, count: c_int) -> &'a [c_int] {
    if count <= 0 { &[] } else { std::slice::from_raw_parts(list, count as usize) }
}

impl Pattern {
    fn of(face: &'static Face) -> Pattern {
        let family = fonts::families().iter().position(|&family| family == face.family).unwrap_or(0);
        Pattern {
            specified: FAMILY | SPACING | SLANT | WEIGHT | WIDTH | INDICES | if face.style.is_empty() { 0 } else { STYLE },
            next: null_mut(),
            last: null_mut(),
            next_family: null_mut(),
            family: name(&face.family),
            style: name(&face.style),
            fixed: face.fixed as c_int,
            slant: slant(face),
            width: width(face),
            language: 0,
            weight: weight(face),
            wanted: null_mut(),
            wanted_count: 0,
            need_one_of: null_mut(),
            need_one_of_count: 0,
            family_index: family as c_int,
            style_index: face.style_index() as c_int,
            oblique_seen: 1,
            antialias: 1,
        }
    }

    unsafe fn matches(&self, face: &Face) -> bool {
        let asks = |what: c_int| self.specified & what != 0;
        let has = |&c: &c_int| face.has(c as u32);
        // The reading of text, or none, first. The file has to be read for its characters.
        (!asks(FAMILY) || same(&self.family, &face.family))
            && (!asks(STYLE) || same(&self.style, &face.style))
            && (!asks(SPACING) || (self.fixed != 0) == face.fixed)
            && (!asks(SLANT) || self.slant == slant(face) || (self.slant != UPRIGHT && slant(face) != UPRIGHT))
            && (!asks(WEIGHT) || self.weight == weight(face))
            && (!asks(WIDTH) || self.width == width(face))
            && (!asks(LANGUAGE) || face.has(['一', '가', 'あ'][self.language.clamp(0, 2) as usize] as u32))
            && (!asks(WANTED) || numbers(self.wanted, self.wanted_count).iter().all(has))
            && (!asks(NEED_ONE_OF) || numbers(self.need_one_of, self.need_one_of_count).iter().any(has))
    }

    unsafe fn find(&self) -> Option<&'static Face> {
        fonts::faces().iter().find(|face| self.matches(face))
    }
}

#[no_mangle]
pub extern "C" fn be_init_font_data() {}

#[no_mangle]
pub extern "C" fn be_evict_font_cache() {}

/// A list of all that match. Emacs turns it around, so that the first comes last.
#[no_mangle]
pub unsafe extern "C" fn BFont_find(wanted: *const Pattern) -> *mut Pattern {
    let mut list = null_mut();
    for face in fonts::faces().iter().filter(|face| (*wanted).matches(face)) {
        let mut pattern = Pattern::of(face);
        pattern.next = list;
        if (*wanted).specified & ANTIALIAS != 0 {
            pattern.specified |= ANTIALIAS;
            pattern.antialias = (*wanted).antialias;
        }
        list = Box::into_raw(Box::new(pattern));
    }
    list
}

#[no_mangle]
pub unsafe extern "C" fn haiku_font_pattern_free(mut list: *mut Pattern) {
    while !list.is_null() {
        list = Box::from_raw(list).next;
    }
}

fn open(face: &'static Face, size: f32) -> Id {
    Font::new(face, size).map_or(null_mut(), |font| Box::into_raw(Box::new(font)).cast())
}

/// Returns 1 if there is none.
#[no_mangle]
pub unsafe extern "C" fn BFont_open_pattern(pattern: *const Pattern, to: *mut Id, size: f32) -> c_int {
    *to = (*pattern).find().map_or(null_mut(), |face| open(face, size));
    (*to).is_null() as c_int
}

#[no_mangle]
pub extern "C" fn be_open_font_at_index(_: c_int, style: c_int, size: f32) -> Id {
    fonts::faces().get(style as usize).map_or(null_mut(), |face| open(face, size))
}

#[no_mangle]
pub unsafe extern "C" fn be_find_font_indices(pattern: *const Pattern, family: *mut c_int, style: *mut c_int) -> c_int {
    let Some(face) = (*pattern).find() else { return 1 };
    let found = Pattern::of(face);
    (*family, *style) = (found.family_index, found.style_index);
    0
}

unsafe fn font<'a>(it: Id) -> &'a mut Font {
    &mut *it.cast()
}

/// Views forget the font, which they could only draw with after they were told of another one.
#[no_mangle]
pub unsafe extern "C" fn BFont_close(it: Id) {
    with(|w| {
        for frame in w.frames.values_mut().filter(|frame| frame.font.cast() == it) {
            frame.font = null_mut();
        }
    });
    drop(Box::<Font>::from_raw(it.cast()));
}

#[no_mangle]
pub unsafe extern "C" fn be_set_font_antialiasing(it: Id, smooth: bool) {
    font(it).smooth = smooth;
}

#[no_mangle]
pub extern "C" fn be_use_subpixel_antialiasing() -> bool {
    false
}

#[no_mangle]
pub unsafe extern "C" fn BFont_metrics(
    it: Id,
    size: *mut c_int,
    least: *mut c_int,
    most: *mut c_int,
    average: *mut c_int,
    height: *mut c_int,
    space: *mut c_int,
    ascent: *mut c_int,
    descent: *mut c_int,
    underline: *mut c_int,
    thickness: *mut c_int,
) {
    let font = font(it);
    let widths: Vec<c_int> = (b' '..=b'~').map(|c| font.glyph(c as u32).advance).filter(|&width| width > 0).collect();
    *size = font.size.round() as c_int;
    *least = widths.iter().copied().min().unwrap_or(1);
    *most = widths.iter().copied().max().unwrap_or(1);
    *average = (widths.iter().sum::<c_int>() / widths.len().max(1) as c_int).max(1);
    *space = font.glyph(' ' as u32).advance;
    (*ascent, *descent) = (font.ascent, font.descent);
    *height = font.ascent + font.descent;
    (*underline, *thickness) = (0, 0);
}

#[no_mangle]
pub unsafe extern "C" fn BFont_have_char_p(it: Id, c: i32) -> c_int {
    font(it).face.has(c as u32) as c_int
}

#[no_mangle]
pub unsafe extern "C" fn BFont_have_char_block(it: Id, from: i32, to: i32) -> c_int {
    (from..=to).all(|c| font(it).face.has(c as u32)) as c_int
}

/// How far the pen moves, and where the glyph begins and ends from the pen.
#[no_mangle]
pub unsafe extern "C" fn BFont_char_bounds(
    it: Id,
    text: *const c_char,
    advance: *mut c_int,
    left: *mut c_int,
    right: *mut c_int,
) {
    BFont_nchar_bounds(it, text, advance, left, right, 1);
}

#[no_mangle]
pub unsafe extern "C" fn BFont_nchar_bounds(
    it: Id,
    text: *const c_char,
    advance: *mut c_int,
    left: *mut c_int,
    right: *mut c_int,
    count: i32,
) {
    // No character has more than 5 bytes, and a first byte tells how many, so there is no reading on.
    let mut at = text.cast::<u8>();
    for i in 0..count as usize {
        let length = match *at {
            0..0xC0 => 1,
            0xC0..0xE0 => 2,
            0xE0..0xF0 => 3,
            0xF0..0xF8 => 4,
            _ => 5,
        };
        let c = fonts::characters(std::slice::from_raw_parts(at, length)).next().unwrap_or(0);
        at = at.add(length);
        let glyph = font(it).glyph(c);
        *advance.add(i) = glyph.advance;
        *left.add(i) = glyph.left;
        *right.add(i) = glyph.left + glyph.width;
    }
}

#[no_mangle]
pub unsafe extern "C" fn BFont_populate_fixed_family(pattern: *mut Pattern) {
    (*pattern).specified |= FAMILY;
    (*pattern).family = name(fonts::FIXED);
}

#[no_mangle]
pub unsafe extern "C" fn BFont_populate_plain_family(pattern: *mut Pattern) {
    (*pattern).specified |= FAMILY;
    (*pattern).family = name(fonts::PLAIN);
}

/// For free().
#[no_mangle]
pub unsafe extern "C" fn be_list_font_families(count: *mut usize) -> *mut Name {
    extern "C" {
        fn calloc(count: usize, size: usize) -> Id;
    }
    let families = fonts::families();
    let list = calloc(families.len().max(1), size_of::<Name>()).cast::<Name>();
    *count = if list.is_null() { 0 } else { families.len() };
    for (i, family) in families.iter().enumerate().take(*count) {
        list.add(i).write(name(family));
    }
    list
}

/// Emacs only asks for the styles of the usual fonts.
#[no_mangle]
pub unsafe extern "C" fn be_font_style_to_flags(_: *const c_char, pattern: *mut Pattern) {
    (*pattern).specified |= SLANT | WEIGHT | WIDTH;
    ((*pattern).slant, (*pattern).weight, (*pattern).width) = (UPRIGHT, 100, 4);
}

#[no_mangle]
pub extern "C" fn be_plain_font_height() -> c_int {
    with(|w| w.menu_font.as_ref().map_or(0, |font| font.ascent + font.descent))
}

#[no_mangle]
pub unsafe extern "C" fn be_string_width_with_plain_font(string: *const c_char) -> c_int {
    let string = text(string);
    with(|w| w.menu_font.as_mut().map_or(0, |font| font.text_width(&string)))
}

#[no_mangle]
pub extern "C" fn be_listen_font_settings() {}

#[no_mangle]
pub extern "C" fn be_lock_font_defaults() -> bool {
    true
}

#[no_mangle]
pub extern "C" fn be_unlock_font_defaults() {}

#[no_mangle]
pub extern "C" fn be_get_font_default(what: c_int) -> *const c_char {
    // fonts::FIXED and PLAIN.
    match what {
        0 => c"DejaVu Sans Mono".as_ptr(),
        2 => c"DejaVu Sans".as_ptr(),
        _ => c"Book".as_ptr(),
    }
}

#[no_mangle]
pub extern "C" fn be_get_font_size(_: c_int) -> c_int {
    fonts::SIZE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_there_and_back() {
        for color in [0, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0x808080, 0x123456, 0xFEDCBA, 0x7F00FF] {
            let (mut h, mut s, mut l, mut back) = (0.0, 0.0, 0.0, 0);
            unsafe {
                rgb_color_hsl(color, &mut h, &mut s, &mut l);
                hsl_color_rgb(h, s, l, &mut back);
            }
            assert_eq!(back, color, "{color:06x}");
        }
    }

    #[test]
    fn cursors() {
        assert!(cursor_shape(1).is_none());
        assert!(cursor_shape(NO_CURSOR).unwrap().iter().all(|&byte| byte == 0));
        assert_ne!(cursor_shape(16), cursor_shape(15));
    }
}
