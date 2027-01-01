// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! Emacs' frames in the one window that rio gives a program. A frame fills it, and other frames are
//! behind it. Child frames and tooltips have a size and a place of their own. All of them are layers.
//!
//! Emacs draws from its main thread. The mouse and the keyboard are read by others, which write to
//! Emacs' queue of events. They all share what is here.

use crate::canvas::Canvas;
use crate::fonts::Font;
use crate::keys::{self, Key, Keys};
use crate::menus::{Menu, Tracker};
use crate::ports::system_time;
use rio::{Display, Event, Kind, Layer, Rect};
use std::collections::HashMap;
use std::ffi::{c_int, c_void};
use std::fs::File;
use std::io::Read;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;

/// What haiku_support.h has as haiku_event_type, and the structures for them.
pub mod events {
    use std::ffi::{c_int, c_void};
    pub type Id = *mut c_void;

    pub const FRAME_RESIZED: c_int = 1;
    pub const KEY_DOWN: c_int = 3;
    pub const ACTIVATION: c_int = 5;
    pub const MOUSE_MOTION: c_int = 6;
    pub const BUTTON_DOWN: c_int = 7;
    pub const BUTTON_UP: c_int = 8;
    pub const SCROLL_BAR_VALUE: c_int = 11;
    pub const SCROLL_BAR_DRAG: c_int = 13;
    pub const WHEEL_MOVE: c_int = 14;
    pub const MENU_BAR_RESIZE: c_int = 15;
    pub const MENU_BAR_CLICK: c_int = 16;
    pub const MENU_BAR_SELECT: c_int = 18;
    pub const MENU_BAR_CLOSE: c_int = 19;
    pub const MENU_BAR_HELP: c_int = 20;

    #[repr(C)]
    pub struct Resized {
        pub window: Id,
        pub width: f32,
        pub height: f32,
    }
    #[repr(C)]
    pub struct Pressed {
        pub window: Id,
        pub modifiers: c_int,
        pub symbol: u32,
        pub character: u32,
        pub time: i64,
    }
    #[repr(C)]
    pub struct Activation {
        pub window: Id,
        pub active: c_int,
    }
    #[repr(C)]
    pub struct Motion {
        pub window: Id,
        pub left: bool,
        pub x: c_int,
        pub y: c_int,
        pub time: i64,
        pub dropping: bool,
    }
    #[repr(C)]
    pub struct Button {
        pub window: Id,
        pub bar: Id,
        pub button: c_int,
        pub modifiers: c_int,
        pub x: c_int,
        pub y: c_int,
        pub time: i64,
    }
    /// Of a scroll bar: its new position, or whether it is dragged.
    #[repr(C)]
    pub struct Scrolled {
        pub bar: Id,
        pub window: Id,
        pub value: c_int,
    }
    #[repr(C)]
    pub struct Wheel {
        pub window: Id,
        pub modifiers: c_int,
        pub x: f32,
        pub y: f32,
    }
    /// Two numbers: a size or a place.
    #[repr(C)]
    pub struct Pair {
        pub window: Id,
        pub x: c_int,
        pub y: c_int,
    }
    #[repr(C)]
    pub struct Selected {
        pub window: Id,
        pub item: Id,
    }
    #[repr(C)]
    pub struct Closed {
        pub window: Id,
    }
    #[repr(C)]
    pub struct Help {
        pub window: Id,
        pub index: c_int,
        pub data: Id,
        pub highlighted: bool,
    }
}
use events::*;

extern "C" {
    /// Puts it in the queue and interrupts Emacs.
    fn haiku_write(kind: c_int, event: *mut c_void) -> c_int;
    /// Leaves signals to Emacs' main thread.
    fn haiku_io_init_in_app_thread();
}

// The colours of acme and rio.
pub const WHITE: u32 = 0xFF_FFFF;
const TROUGH: u32 = 0xF2_F2EA;
const THUMB: u32 = 0xB8_B8A0;
const THUMB_HELD: u32 = 0x99_994C;

/// The name of a thing here, which Emacs has as a pointer. Zero is none.
pub type Number = usize;

pub fn pointer(number: Number) -> *mut c_void {
    std::ptr::without_provenance_mut(number)
}

pub struct Frame {
    pub layer: Arc<Layer>,
    pub canvas: Canvas,
    /// In rio's window.
    pub rect: Rect,
    pub visible: bool,
    pub parent: Number,
    pub tooltip: bool,
    pub shy: bool,
    pub title: String,
    pub background: u32,
    pub menu_bar: Number,
    bars: Vec<Number>,
    pub cursor: usize,
    /// What Emacs draws text with.
    pub font: *mut Font,
}

impl Frame {
    /// Fills the window.
    fn is_top(&self) -> bool {
        self.parent == 0 && !self.tooltip
    }
}

pub struct ScrollBar {
    frame: Number,
    pub rect: Rect,
    horizontal: bool,
    range: i32,
    portion: i32,
    value: i32,
}

impl ScrollBar {
    fn length(&self) -> i32 {
        if self.horizontal { self.rect.width } else { self.rect.height }.max(1)
    }

    /// Where the thumb begins, and its length.
    fn thumb(&self) -> (i32, i32) {
        let (length, range) = (self.length() as i64, self.range.max(1) as i64);
        let size = (length * self.portion.max(0) as i64 / range).clamp(8.min(length), length);
        let free = (range - self.portion as i64).max(1);
        (((length - size) * (self.value as i64).clamp(0, free) / free) as i32, size as i32)
    }

    /// The value for a thumb that begins there.
    fn value_at(&self, start: i32) -> i32 {
        let free = (self.length() - self.thumb().1).max(1) as i64;
        ((self.range - self.portion).max(0) as i64 * (start as i64).clamp(0, free) / free) as i32
    }

    fn draw(&self, held: bool) -> Canvas {
        let Rect { width, height, .. } = self.rect;
        let mut canvas = Canvas::new(width, height, TROUGH);
        let (start, size) = self.thumb();
        let thumb = if self.horizontal { Rect::new(start, 2, size, height - 3) } else { Rect::new(2, start, width - 3, size) };
        canvas.fill_with(&thumb, if held { THUMB_HELD } else { THUMB });
        canvas
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Grab {
    None,
    Frame(Number),
    /// A scroll bar, and how far from the thumb's beginning it is held.
    Bar(Number, i32),
}

#[derive(Default)]
pub struct Windows {
    last: Number,
    pub frames: HashMap<Number, Frame>,
    pub bars: HashMap<Number, ScrollBar>,
    pub menus: HashMap<Number, Menu>,
    /// Frames that can be seen, from the bottom to the top.
    order: Vec<Number>,
    /// Which frame has the keyboard, and whether rio gives it to our window.
    active: Number,
    current: bool,
    told_active: Number,
    pub mouse: (i32, i32),
    pub buttons: u32,
    modifiers: i32,
    grab: Grab,
    under: Number,
    cursor: usize,
    pub tracker: Option<Tracker>,
    pub menu_font: Option<Font>,
    /// How the last menu or dialog ended: with an item, or with nothing.
    pub result: Option<Number>,
    /// The item of a menu that the mouse is over, until Emacs was told.
    pub help: Option<Number>,
    out: Vec<(c_int, Box<[u64]>)>,
}

impl Default for Grab {
    fn default() -> Grab {
        Grab::None
    }
}

// SAFETY: the fonts and drawings in it belong to it.
unsafe impl Send for Windows {}

static WINDOWS: Mutex<Option<Windows>> = Mutex::new(None);
/// A menu or a dialog came to its end, or has something to tell.
static TRACKED: Condvar = Condvar::new();

fn lock() -> MutexGuard<'static, Option<Windows>> {
    WINDOWS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Calls `f` with all that is here, and sends Emacs the events that come of it.
pub fn with<T>(f: impl FnOnce(&mut Windows) -> T) -> T {
    let (result, out) = {
        let mut guard = lock();
        let windows = guard.get_or_insert_with(|| Windows { current: true, ..Windows::default() });
        (f(windows), std::mem::take(&mut windows.out))
    };
    for (kind, mut event) in out {
        // SAFETY: it is large enough, and made for this kind.
        unsafe { haiku_write(kind, event.as_mut_ptr().cast()) };
    }
    result
}

/// Waits for so long, or until `wake` was called.
pub fn sleep(time: std::time::Duration) {
    drop(TRACKED.wait_timeout(lock(), time).unwrap_or_else(PoisonError::into_inner));
}

pub fn wake() {
    TRACKED.notify_all();
}

pub fn display() -> &'static Display {
    static DISPLAY: OnceLock<&'static Display> = OnceLock::new();
    DISPLAY.get_or_init(|| {
        Display::get().unwrap_or_else(|| {
            eprintln!("emacs: there is no window here. Try emacs -nw in vt(1).");
            std::process::exit(1);
        })
    })
}

/// Starts to read the mouse, the keyboard, and whether the window is the current one.
pub fn listen() {
    fn in_thread(f: impl FnOnce() + Send + 'static) {
        thread::spawn(move || {
            unsafe { haiku_io_init_in_app_thread() };
            f();
        });
    }
    display().listen_to_mouse(|event| {
        thread_local!(static READY: () = unsafe { haiku_io_init_in_app_thread() });
        READY.with(|_| ());
        with(|w| w.on_mouse(&event));
    });
    in_thread(|| {
        let mut keys = Keys::new(&std::fs::read_to_string("/dev/kbmap").unwrap_or_default());
        let Ok(mut file) = File::open("/dev/kbd") else { return };
        let mut buffer = [0; 4096];
        while let Ok(n @ 1..) = file.read(&mut buffer) {
            for message in buffer[..n].split(|&byte| byte == 0) {
                let mut pressed = Vec::new();
                keys.update(&String::from_utf8_lossy(message), |key| pressed.push(key));
                with(|w| {
                    w.modifiers = keys.modifiers();
                    pressed.into_iter().for_each(|key| w.on_key(key));
                });
            }
        }
    });
    in_thread(|| {
        let Ok(mut file) = File::open("/dev/wctl") else { return };
        let mut buffer = [0; 128];
        // Each read waits for a change.
        while let Ok(n @ 48..) = file.read(&mut buffer) {
            let current = !String::from_utf8_lossy(&buffer[..n]).contains("notcurrent");
            with(|w| {
                w.current = current;
                w.tell_active();
            });
        }
    });
}

impl Windows {
    pub fn send<T>(&mut self, kind: c_int, event: T) {
        // No event has more than 200 bytes, which Emacs relies on too.
        let mut data = vec![0u64; size_of::<T>().div_ceil(8)].into_boxed_slice();
        const { assert!(align_of::<T>() <= 8) };
        // SAFETY: there is room, and it is aligned.
        unsafe { data.as_mut_ptr().cast::<T>().write(event) };
        self.out.push((kind, data));
    }

    pub fn new_number(&mut self) -> Number {
        self.last += 1;
        self.last
    }

    fn whole(&self) -> Rect {
        let (width, height) = display().size();
        Rect::new(0, 0, width, height)
    }

    // Frames.

    pub fn new_frame(&mut self) -> Number {
        let rect = self.whole();
        let number = self.new_number();
        let frame = Frame {
            layer: Arc::default(),
            canvas: Canvas::new(rect.width, rect.height, WHITE),
            rect,
            visible: false,
            parent: 0,
            tooltip: false,
            shy: false,
            title: String::new(),
            background: WHITE,
            menu_bar: 0,
            bars: Vec::new(),
            cursor: 0,
            font: std::ptr::null_mut(),
        };
        self.frames.insert(number, frame);
        number
    }

    pub fn delete_frame(&mut self, number: Number) {
        self.set_visible(number, false);
        let Some(frame) = self.frames.remove(&number) else { return };
        for bar in frame.bars {
            self.bars.remove(&bar);
        }
        for other in self.frames.values_mut().filter(|other| other.parent == number) {
            other.parent = 0;
        }
        if self.grab == Grab::Frame(number) {
            self.grab = Grab::None;
        }
    }

    /// Puts the layer where the frame is.
    fn place(&self, frame: &Frame) {
        display().place(&frame.layer, frame.rect, frame.visible, true);
    }

    pub fn set_visible(&mut self, number: Number, visible: bool) {
        let Some(frame) = self.frames.get_mut(&number) else { return };
        if frame.visible == visible {
            return;
        }
        frame.visible = visible;
        let (shy, layer) = (frame.shy || frame.tooltip, frame.layer.clone());
        if visible {
            self.show(number, None);
            self.place(&self.frames[&number]);
            self.raise(number);
            if !shy {
                self.activate(number);
            }
            self.tell_menu_bar(number);
        } else {
            self.place(&self.frames[&number]);
            display().remove(&layer);
            self.order.retain(|&other| other != number);
            if self.active == number {
                let next = self.order.iter().rev().copied().find(|other| {
                    let frame = &self.frames[other];
                    !frame.shy && !frame.tooltip
                });
                self.activate(next.unwrap_or(0));
            }
        }
    }

    /// How high the menu bar is. Emacs ignores this until it knows the frame, which may be after the bar
    /// was made, so it is told again when the frame can be seen.
    pub fn tell_menu_bar(&mut self, number: Number) {
        let Some(frame) = self.frames.get(&number).filter(|frame| frame.menu_bar != 0) else { return };
        let (x, y) = (frame.canvas.width, Menu::bar_height(self.menu_font.as_ref()));
        self.send(MENU_BAR_RESIZE, Pair { window: pointer(number), x, y });
    }

    /// With its child frames above it.
    pub fn raise(&mut self, number: Number) {
        let Some(frame) = self.frames.get(&number).filter(|frame| frame.visible) else { return };
        display().raise(&frame.layer);
        self.order.retain(|&other| other != number);
        self.order.push(number);
        let children: Vec<_> = self.order.iter().copied().filter(|other| self.frames[other].parent == number).collect();
        children.into_iter().for_each(|child| self.raise(child));
        if let Some(tracker) = &self.tracker {
            tracker.raise();
        }
    }

    pub fn activate(&mut self, number: Number) {
        self.active = number;
        self.tell_active();
        self.show_title();
    }

    pub fn is_active(&self, number: Number) -> bool {
        self.current && self.active == number
    }

    fn tell_active(&mut self) {
        let now = if self.current { self.active } else { 0 };
        let before = std::mem::replace(&mut self.told_active, now);
        if now != before {
            for (number, active) in [(before, 0), (now, 1)] {
                if number != 0 {
                    self.send(ACTIVATION, Activation { window: pointer(number), active });
                }
            }
        }
    }

    pub fn show_title(&self) {
        if let Some(frame) = self.frames.get(&self.active) {
            rio::set_title(&frame.title);
        }
    }

    /// Emacs asks for a size. A frame that fills the window keeps it, but Emacs waits for an answer.
    pub fn resize(&mut self, number: Number, width: i32, height: i32) {
        let Some(frame) = self.frames.get_mut(&number) else { return };
        if !frame.is_top() {
            (frame.rect.width, frame.rect.height) = (width.max(1), height.max(1));
        }
        self.place(&self.frames[&number]);
        self.tell_size(number);
    }

    fn tell_size(&mut self, number: Number) {
        let Rect { width, height, .. } = self.frames[&number].rect;
        self.send(FRAME_RESIZED, Resized { window: pointer(number), width: width as f32, height: height as f32 });
    }

    pub fn move_to(&mut self, number: Number, x: i32, y: i32) {
        let Some(frame) = self.frames.get(&number).filter(|frame| !frame.is_top()) else { return };
        let (left, top) = self.frames.get(&frame.parent).map_or((0, 0), |parent| (parent.rect.x, parent.rect.y));
        let frame = self.frames.get_mut(&number).unwrap();
        (frame.rect.x, frame.rect.y) = (left + x, top + y);
        self.place(&self.frames[&number]);
    }

    pub fn set_parent(&mut self, number: Number, parent: Number) {
        let whole = self.whole();
        let Some(frame) = self.frames.get_mut(&number) else { return };
        frame.parent = parent;
        if frame.is_top() {
            frame.rect = whole;
            self.tell_size(number);
        }
        self.place(&self.frames[&number]);
    }

    /// Shows what Emacs has drawn, with the menu bar and the scroll bars over it, or only this part, in
    /// which one of them changed.
    pub fn show(&mut self, number: Number, part: Option<Rect>) {
        let held = match self.grab {
            Grab::Bar(bar, _) => bar,
            _ => 0,
        };
        let open = self.tracker.as_ref().and_then(|tracker| tracker.open_title(number));
        let Some(frame) = self.frames.get_mut(&number) else { return };
        let (width, height) = (frame.canvas.width, frame.canvas.height);
        let Some(part) = part.or_else(|| frame.canvas.take_dirty()) else { return };
        let Some(part) = part.and(&frame.canvas.all()) else { return };
        let mut over = Vec::new();
        for bar in frame.bars.iter().filter_map(|number| Some((number, self.bars.get(number)?))) {
            if bar.1.rect.and(&part).is_some() {
                over.push((bar.1.rect, bar.1.draw(*bar.0 == held)));
            }
        }
        if let (Some(menu), Some(font)) = (self.menus.get(&frame.menu_bar), &mut self.menu_font) {
            let canvas = menu.draw_bar(width, font, open);
            over.push((canvas.all(), canvas));
        }
        let from = &frame.canvas;
        frame.layer.draw(width, height, |to| {
            let all = Canvas::row_range(width, &part);
            for row in all {
                to[row.clone()].copy_from_slice(&from.pixels[row]);
            }
            for (at, canvas) in &over {
                let Some(common) = at.and(&part) else { continue };
                for y in common.y..common.bottom() {
                    let start = (y * width + common.x) as usize;
                    let source = ((y - at.y) * at.width + common.x - at.x) as usize;
                    let n = common.width as usize;
                    to[start..start + n].copy_from_slice(&canvas.pixels[source..source + n]);
                }
            }
        });
        display().update(&frame.layer, &[part]);
    }

    /// Nothing is shown until Emacs has drawn for the new size.
    pub fn set_canvas(&mut self, number: Number, width: i32, height: i32) {
        let Some(frame) = self.frames.get_mut(&number) else { return };
        if (frame.canvas.width, frame.canvas.height) != (width, height) {
            frame.canvas = Canvas::new(width, height, frame.background);
        }
    }

    // Scroll bars.

    pub fn new_bar(&mut self, frame: Number, horizontal: bool, rect: Rect) -> Number {
        let number = self.new_number();
        self.bars.insert(number, ScrollBar { frame, rect, horizontal, range: 1, portion: 1, value: 0 });
        if let Some(frame) = self.frames.get_mut(&frame) {
            frame.bars.push(number);
        }
        number
    }

    pub fn delete_bar(&mut self, number: Number) {
        if matches!(self.grab, Grab::Bar(bar, _) if bar == number) {
            self.grab = Grab::None;
        }
        let Some(bar) = self.bars.remove(&number) else { return };
        if let Some(frame) = self.frames.get_mut(&bar.frame) {
            frame.bars.retain(|&other| other != number);
            frame.canvas.touch(&bar.rect);
        }
    }

    pub fn move_bar(&mut self, number: Number, rect: Rect) {
        let Some(bar) = self.bars.get_mut(&number) else { return };
        let old = std::mem::replace(&mut bar.rect, rect);
        if let Some(frame) = self.frames.get_mut(&bar.frame) {
            frame.canvas.touch(&old);
            frame.canvas.touch(&rect);
        }
    }

    pub fn update_bar(&mut self, number: Number, portion: i32, whole: i32, position: i32, dragging: i32) {
        // While it is held, the thumb is where the mouse is.
        let held = matches!(self.grab, Grab::Bar(bar, _) if bar == number);
        let Some(bar) = self.bars.get_mut(&number) else { return };
        if held || dragging == 1 {
            return;
        }
        (bar.portion, bar.range) = (portion, whole);
        if dragging == 0 {
            bar.value = position;
        }
        let (frame, rect) = (bar.frame, bar.rect);
        self.show(frame, Some(rect));
    }

    // The mouse.

    /// The frame there, and the place in it.
    fn frame_at(&self, x: i32, y: i32) -> Option<(Number, i32, i32)> {
        let there = |number: &&Number| self.frames[number].rect.contains(x, y);
        let &number = self.order.iter().rev().find(there)?;
        let rect = self.frames[&number].rect;
        Some((number, x - rect.x, y - rect.y))
    }

    fn bar_at(&self, frame: Number, x: i32, y: i32) -> Option<Number> {
        self.frames[&frame].bars.iter().copied().find(|bar| self.bars[bar].rect.contains(x, y))
    }

    pub fn menu_height(&self, frame: Number) -> i32 {
        if self.frames[&frame].menu_bar == 0 { 0 } else { Menu::bar_height(self.menu_font.as_ref()) }
    }

    pub fn inside_bar(&self, frame: Number, x: i32, y: i32) -> bool {
        self.frames.contains_key(&frame) && self.bar_at(frame, x, y).is_some()
    }

    pub fn on_mouse(&mut self, event: &Event) {
        match event.kind {
            Kind::Resize => {
                let whole = self.whole();
                for number in self.order.clone() {
                    let frame = self.frames.get_mut(&number).unwrap();
                    if frame.is_top() {
                        frame.rect = whole;
                        self.place(&self.frames[&number]);
                        self.tell_size(number);
                    }
                }
                return;
            }
            Kind::Move | Kind::Press | Kind::Release | Kind::Wheel => {}
            _ => return,
        }
        (self.mouse, self.buttons) = ((event.x, event.y), event.buttons);
        if Tracker::on_mouse(self, event) {
            return;
        }
        if let Grab::Bar(bar, offset) = self.grab {
            return self.drag_bar(bar, offset, event);
        }
        let grabbed = match self.grab {
            Grab::Frame(number) => self.frames.get(&number).map(|f| (number, event.x - f.rect.x, event.y - f.rect.y)),
            _ => None,
        };
        let there = grabbed.or_else(|| self.frame_at(event.x, event.y));
        let (number, x, y) = there.unwrap_or((0, 0, 0));
        self.cross(number);
        if number == 0 {
            return;
        }
        let window = pointer(number);
        let (time, modifiers) = (system_time(), self.modifiers);
        // Haiku numbers them from the left.
        let button = event.button.trailing_zeros() as c_int;
        match event.kind {
            Kind::Move => {
                let over = grabbed.is_none() && (y < self.menu_height(number) || self.bar_at(number, x, y).is_some());
                self.set_cursor(if over { 0 } else { self.frames[&number].cursor });
                if !over {
                    self.send(MOUSE_MOTION, Motion { window, left: false, x, y, time, dropping: false });
                }
            }
            Kind::Wheel => {
                let (along, y) = (0.0, event.wheel as f32);
                let (x, y) = if modifiers & keys::SHIFT != 0 { (y, along) } else { (along, y) };
                self.send(WHEEL_MOVE, Wheel { window, modifiers: modifiers & !keys::SHIFT, x, y });
            }
            Kind::Press => {
                let frame = &self.frames[&number];
                if !frame.shy && !frame.tooltip && self.active != number {
                    self.activate(number);
                }
                if grabbed.is_none() && y < self.menu_height(number) {
                    return self.send(MENU_BAR_CLICK, Pair { window, x, y });
                }
                if let Some(bar) = self.bar_at(number, x, y).filter(|_| grabbed.is_none()) {
                    return self.hold_bar(bar, x, y);
                }
                self.grab = Grab::Frame(number);
                self.send(BUTTON_DOWN, Button { window, bar: pointer(0), button, modifiers, x, y, time });
            }
            Kind::Release if grabbed.is_some() => {
                if event.buttons == 0 {
                    self.grab = Grab::None;
                }
                self.send(BUTTON_UP, Button { window, bar: pointer(0), button, modifiers, x, y, time });
            }
            _ => {}
        }
    }

    /// Tells the frame that the mouse left it.
    fn cross(&mut self, to: Number) {
        let from = std::mem::replace(&mut self.under, to);
        if from == to {
            return;
        }
        if let Some(frame) = self.frames.get(&from) {
            let (x, y) = (self.mouse.0 - frame.rect.x, self.mouse.1 - frame.rect.y);
            let window = pointer(from);
            self.send(MOUSE_MOTION, Motion { window, left: true, x, y, time: system_time(), dropping: false });
        }
    }

    /// The thumb goes to the mouse, unless it is there.
    fn hold_bar(&mut self, number: Number, x: i32, y: i32) {
        let bar = &self.bars[&number];
        let at = if bar.horizontal { x - bar.rect.x } else { y - bar.rect.y };
        let (start, size) = bar.thumb();
        let offset = if (start..start + size).contains(&at) { at - start } else { size / 2 };
        let window = pointer(bar.frame);
        self.grab = Grab::Bar(number, offset);
        self.send(SCROLL_BAR_DRAG, Scrolled { bar: pointer(number), window, value: 1 });
        self.move_thumb(number, offset);
    }

    fn move_thumb(&mut self, number: Number, offset: i32) {
        let Some(bar) = self.bars.get_mut(&number) else { return };
        let (frame, rect) = (bar.frame, bar.rect);
        let corner = self.frames[&frame].rect;
        let (x, y) = (self.mouse.0 - corner.x - rect.x, self.mouse.1 - corner.y - rect.y);
        let value = bar.value_at(if bar.horizontal { x } else { y } - offset);
        let changed = std::mem::replace(&mut bar.value, value) != value;
        self.show(frame, Some(rect));
        if changed {
            self.send(SCROLL_BAR_VALUE, Scrolled { bar: pointer(number), window: pointer(frame), value });
        }
    }

    fn drag_bar(&mut self, number: Number, offset: i32, event: &Event) {
        match event.kind {
            Kind::Move => self.move_thumb(number, offset),
            Kind::Release if event.buttons == 0 => {
                self.grab = Grab::None;
                if let Some(bar) = self.bars.get(&number) {
                    let (frame, rect) = (bar.frame, bar.rect);
                    self.show(frame, Some(rect));
                    self.send(SCROLL_BAR_DRAG, Scrolled { bar: pointer(number), window: pointer(frame), value: 0 });
                }
            }
            _ => {}
        }
    }

    pub fn clear_grab(&mut self) {
        self.grab = Grab::None;
    }

    pub fn set_cursor(&mut self, cursor: usize) {
        if std::mem::replace(&mut self.cursor, cursor) != cursor {
            display().set_cursor(crate::exports::cursor_shape(cursor).as_ref());
        }
    }

    pub fn set_frame_cursor(&mut self, number: Number, cursor: usize) {
        if let Some(frame) = self.frames.get_mut(&number) {
            frame.cursor = cursor;
            if self.under == number && self.tracker.is_none() {
                self.set_cursor(cursor);
            }
        }
    }

    // The keyboard.

    fn on_key(&mut self, key: Key) {
        if Tracker::on_key(self, &key) || !self.frames.contains_key(&self.active) {
            return;
        }
        let window = pointer(self.active);
        let Key { symbol, character, modifiers } = key;
        self.send(KEY_DOWN, Pressed { window, modifiers, symbol, character, time: system_time() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumb() {
        let mut bar = ScrollBar { frame: 0, rect: Rect::new(0, 0, 10, 100), horizontal: false, range: 1000, portion: 500, value: 250 };
        assert_eq!(bar.thumb(), (25, 50));
        assert_eq!(bar.value_at(25), 250);
        assert_eq!(bar.value_at(-9), 0);
        assert_eq!(bar.value_at(400), 500);
        // All of the text can be seen.
        (bar.portion, bar.value) = (1000, 0);
        assert_eq!(bar.thumb(), (0, 100));
        // It stays large enough to be hit.
        (bar.portion, bar.value) = (1, 999);
        assert_eq!(bar.thumb(), (92, 8));
    }
}
