// Part of emacs9, GNU Emacs for 9front.
// Copyright (C) 2027 Artem Khramov
// SPDX-License-Identifier: GPL-3.0-or-later

//! Menus, the bar that they hang from, and dialogs, which are menus too. They look like rio's own.

use crate::canvas::Canvas;
use crate::fonts::Font;
use crate::keys::{self, Key};
use crate::window::events::*;
use crate::window::{display, pointer, wake, Number, Windows};
use rio::{Event, Kind, Layer, Rect};
use std::sync::Arc;
use std::time::{Duration, Instant};

const BACKGROUND: u32 = 0xE9_FFE9;
const BORDER: u32 = 0x88_CC88;
const HOT: u32 = 0x44_8844;
const DISABLED: u32 = 0x8C_A88C;
const BAR: u32 = 0xEA_FFFF;
const BAR_LINE: u32 = 0x99_994C;

/// Left and right of a title in the bar.
const PAD: i32 = 8;
/// Left and right of an item, where there may be marks.
const MARGIN: i32 = 18;
const EDGE: i32 = 2;
const SEPARATOR: i32 = 7;

#[derive(Clone, Copy, PartialEq)]
pub enum What {
    Item,
    Separator,
    Title,
}

#[derive(Clone)]
pub struct Item {
    pub what: What,
    pub label: String,
    /// The keys that do the same.
    pub key: String,
    /// The menu that it opens.
    pub sub: Number,
    /// What Emacs knows it by. Zero if it does nothing.
    pub data: Number,
    pub enabled: bool,
    pub marked: bool,
}

impl Item {
    pub fn new(what: What, label: String) -> Item {
        Item { what, label, key: String::new(), sub: 0, data: 0, enabled: what == What::Item, marked: false }
    }

    /// The mouse or the arrows can go there.
    fn can_be_hot(&self) -> bool {
        self.what == What::Item && self.enabled && (self.sub != 0 || self.data != 0)
    }

    fn height(&self, font: &Font) -> i32 {
        if self.what == What::Separator { SEPARATOR } else { font.ascent + font.descent + 4 }
    }
}

#[derive(Default)]
pub struct Menu {
    pub items: Vec<Item>,
}

fn write(canvas: &mut Canvas, font: &mut Font, x: i32, y: i32, color: u32, text: &str) {
    canvas.set_high(color);
    canvas.move_pen(x, y);
    canvas.text(font, text.as_bytes());
}

impl Menu {
    pub fn bar_height(font: Option<&Font>) -> i32 {
        font.map_or(0, |font| font.ascent + font.descent + 7)
    }

    /// Where each title of the bar begins, and its width.
    fn titles(&self, font: &mut Font) -> Vec<(i32, i32)> {
        let mut x = 0;
        let place = |item: &Item| {
            let width = font.text_width(&item.label) + 2 * PAD;
            x += width;
            (x - width, width)
        };
        self.items.iter().map(place).collect()
    }

    /// The menu bar, with one of its menus open or not.
    pub fn draw_bar(&self, width: i32, font: &mut Font, open: Option<usize>) -> Canvas {
        let height = Menu::bar_height(Some(font));
        let mut canvas = Canvas::new(width, height, BAR);
        for (i, (x, width)) in self.titles(font).into_iter().enumerate() {
            let hot = open == Some(i);
            if hot {
                canvas.fill_with(&Rect::new(x, 0, width, height), HOT);
            }
            let color = if hot { BACKGROUND } else { 0 };
            write(&mut canvas, font, x + PAD, 3 + font.ascent, color, &self.items[i].label);
        }
        canvas.fill_with(&Rect::new(0, height - 1, width, 1), BAR_LINE);
        canvas
    }
}

/// One menu that can be seen.
struct Open {
    menu: Number,
    rect: Rect,
    layer: Arc<Layer>,
    hot: Option<usize>,
    /// Where each item begins, as if all could be seen, and how far down the menu was moved.
    tops: Vec<i32>,
    offset: i32,
}

impl Open {
    /// Beside a place, or as near as there is room.
    fn new(w: &mut Windows, menu: Number, x: i32, y: i32, other_x: i32) -> Option<Open> {
        let items = &w.menus.get(&menu)?.items;
        let font = w.menu_font.as_mut()?;
        let (mut tops, mut height) = (Vec::new(), EDGE);
        let (mut labels, mut keys) = (60, 0);
        for item in items {
            tops.push(height);
            height += item.height(font);
            labels = labels.max(font.text_width(&item.label));
            keys = keys.max(font.text_width(&item.key));
        }
        let width = labels + 2 * MARGIN + 2 * EDGE + if keys > 0 { keys + 16 } else { 0 };
        let size = display().size();
        let (width, height) = (width.min(size.0), (height + EDGE).min(size.1));
        // On the other side of the menu that it belongs to, if it does not fit on this one.
        let x = if x + width <= size.0 { x } else { other_x - width }.clamp(0, size.0 - width);
        let rect = Rect::new(x, y.clamp(0, size.1 - height), width, height);
        let open = Open { menu, rect, layer: Arc::default(), hot: None, tops, offset: 0 };
        open.draw(w);
        display().place(&open.layer, rect, true, true);
        display().raise(&open.layer);
        Some(open)
    }

    fn draw(&self, w: &mut Windows) {
        let (Some(menu), Some(font)) = (w.menus.get(&self.menu), &mut w.menu_font) else { return };
        let Rect { width, height, .. } = self.rect;
        let mut canvas = Canvas::new(width, height, BACKGROUND);
        for (i, (item, top)) in menu.items.iter().zip(&self.tops).enumerate() {
            let (y, tall) = (top - self.offset, item.height(font));
            let hot = self.hot == Some(i);
            let color = match item.what {
                What::Separator => {
                    canvas.fill_with(&Rect::new(EDGE, y + SEPARATOR / 2, width - 2 * EDGE, 1), BORDER);
                    continue;
                }
                _ if hot => BACKGROUND,
                What::Item if !item.enabled => DISABLED,
                _ => 0,
            };
            if hot {
                canvas.fill_with(&Rect::new(EDGE, y, width - 2 * EDGE, tall), HOT);
            }
            let line = y + 2 + font.ascent;
            write(&mut canvas, font, EDGE + MARGIN, line, color, &item.label);
            if item.marked {
                write(&mut canvas, font, EDGE + 4, line, color, "✓");
            }
            if item.sub != 0 {
                write(&mut canvas, font, width - EDGE - 14, line, color, "▸");
            }
            let key = font.text_width(&item.key);
            write(&mut canvas, font, width - EDGE - MARGIN - key, line, color, &item.key);
        }
        canvas.set_high(BORDER);
        canvas.stroke(&Rect::new(0, 0, width, height));
        canvas.stroke(&Rect::new(1, 1, width - 2, height - 2));
        self.layer.draw(width, height, |to| to.copy_from_slice(&canvas.pixels));
        display().update(&self.layer, &[canvas.all()]);
    }

    fn item_at(&self, w: &Windows, y: i32) -> Option<usize> {
        let at = y - self.rect.y + self.offset;
        let i = self.tops.partition_point(|&top| top <= at).checked_sub(1)?;
        w.menus.get(&self.menu)?.items.get(i).filter(|item| item.can_be_hot()).map(|_| i)
    }

    /// Moves what can be seen of a menu that is higher than the window.
    fn scroll(&mut self, w: &mut Windows, by: i32) {
        let (Some(menu), Some(font)) = (w.menus.get(&self.menu), &w.menu_font) else { return };
        let all = self.tops.last().map_or(0, |top| top + menu.items.last().unwrap().height(font)) + EDGE;
        let offset = (self.offset + by).clamp(0, (all - self.rect.height).max(0));
        if std::mem::replace(&mut self.offset, offset) != offset {
            self.draw(w);
        }
    }

    fn show_item(&mut self, w: &mut Windows, i: usize) {
        let row = w.menu_font.as_ref().map_or(0, |font| font.ascent + font.descent + 4);
        let (top, bottom) = (self.tops[i] - self.offset, self.tops[i] - self.offset + row);
        if top < EDGE {
            self.scroll(w, top - EDGE);
        } else if bottom > self.rect.height - EDGE {
            self.scroll(w, bottom - self.rect.height + EDGE);
        }
    }

    fn close(&self) {
        display().remove(&self.layer);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Root {
    /// A menu of this frame's bar, by its place there.
    Bar(Number, usize),
    Popup,
    Dialog,
}

/// Follows the mouse and the keyboard as long as a menu is open.
pub struct Tracker {
    kind: Root,
    /// Each one belongs to an item of the one before.
    open: Vec<Open>,
    since: Instant,
    moved: bool,
    /// What was chosen in the end, or zero.
    done: Option<Number>,
}

impl Tracker {
    fn new(kind: Root) -> Tracker {
        Tracker { kind, open: Vec::new(), since: Instant::now(), moved: false, done: None }
    }

    pub fn raise(&self) {
        self.open.iter().for_each(|open| display().raise(&open.layer));
    }

    /// The title of this frame's bar whose menu is open.
    pub fn open_title(&self, frame: Number) -> Option<usize> {
        match self.kind {
            Root::Bar(number, title) if number == frame => Some(title),
            _ => None,
        }
    }

    /// Opens the menu of the bar whose title is at `x`, or the first one. Returns whether there is one.
    pub fn start_bar(w: &mut Windows, frame: Number, x: Option<i32>) -> bool {
        let Some(title) = (match x {
            Some(x) => Tracker::title_at(w, frame, x),
            None => Some(0),
        }) else {
            return false;
        };
        let mut tracker = Tracker::new(Root::Bar(frame, title));
        tracker.open_from_bar(w, frame, title);
        if tracker.open.is_empty() {
            return false;
        }
        if x.is_none() {
            tracker.step(w, 1);
        }
        w.set_cursor(0);
        w.tracker = Some(tracker);
        Tracker::show_bar(w, frame);
        true
    }

    pub fn start_popup(w: &mut Windows, menu: Number, x: i32, y: i32) -> bool {
        // So that the mouse is beside the menu, and letting go of the button chooses nothing.
        Tracker::start(w, Root::Popup, menu, x + 1, y + 1)
    }

    pub fn start_dialog(w: &mut Windows, menu: Number) -> bool {
        let (width, height) = display().size();
        if !Tracker::start(w, Root::Dialog, menu, 0, 0) {
            return false;
        }
        if let Some(open) = w.tracker.as_mut().and_then(|tracker| tracker.open.first_mut()) {
            open.rect.x = (width - open.rect.width) / 2;
            open.rect.y = (height - open.rect.height) / 3;
            display().place(&open.layer, open.rect, true, true);
        }
        true
    }

    fn start(w: &mut Windows, kind: Root, menu: Number, x: i32, y: i32) -> bool {
        let mut tracker = Tracker::new(kind);
        tracker.open.extend(Open::new(w, menu, x, y, x));
        let there = !tracker.open.is_empty();
        if there {
            w.set_cursor(0);
            w.tracker = Some(tracker);
            (w.result, w.help) = (None, None);
        }
        there
    }

    fn title_at(w: &mut Windows, frame: Number, x: i32) -> Option<usize> {
        let menu = w.menus.get(&w.frames.get(&frame)?.menu_bar)?;
        menu.titles(w.menu_font.as_mut()?).iter().position(|&(left, width)| (left..left + width).contains(&x))
    }

    fn show_bar(w: &mut Windows, frame: Number) {
        let Some(width) = w.frames.get(&frame).map(|frame| frame.rect.width) else { return };
        let height = w.menu_height(frame);
        w.show(frame, Some(Rect::new(0, 0, width, height)));
    }

    fn open_from_bar(&mut self, w: &mut Windows, frame: Number, title: usize) {
        self.open.drain(..).for_each(|open| open.close());
        self.kind = Root::Bar(frame, title);
        let Some((Rect { x, y, .. }, bar)) = w.frames.get(&frame).map(|frame| (frame.rect, frame.menu_bar)) else { return };
        let Some((menu, font)) = w.menus.get(&bar).zip(w.menu_font.as_mut()) else { return };
        let Some((&(left, width), item)) = menu.titles(font).get(title).zip(menu.items.get(title)) else { return };
        let (sub, below) = (item.sub, y + w.menu_height(frame));
        self.open.extend(Open::new(w, sub, x + left, below, x + left + width));
    }

    /// Makes an item the one that the mouse is over, and opens its menu.
    fn set_hot(&mut self, w: &mut Windows, level: usize, hot: Option<usize>, open_sub: bool) {
        if self.open[level].hot != hot {
            self.open.drain(level + 1..).for_each(|open| open.close());
            self.open[level].hot = hot;
            self.open[level].draw(w);
            self.tell_help(w, level, hot);
        }
        let Some(i) = hot.filter(|_| open_sub && self.open.len() == level + 1) else { return };
        let open = &self.open[level];
        let sub = w.menus.get(&open.menu).map_or(0, |menu| menu.items[i].sub);
        if sub != 0 {
            let (rect, y) = (open.rect, open.rect.y + open.tops[i] - open.offset - EDGE);
            self.open.extend(Open::new(w, sub, rect.right() - 2, y, rect.x + 2));
        }
    }

    fn tell_help(&self, w: &mut Windows, level: usize, hot: Option<usize>) {
        let item = hot.and_then(|i| w.menus.get(&self.open[level].menu)?.items.get(i));
        let data = item.map_or(0, |item| item.data);
        match self.kind {
            Root::Bar(frame, _) => {
                let index = if data == 0 { -1 } else { data as i32 };
                let help = Help { window: pointer(frame), index, data: pointer(data), highlighted: data != 0 };
                w.send(MENU_BAR_HELP, help);
            }
            Root::Popup => {
                w.help = Some(data);
                wake();
            }
            Root::Dialog => {}
        }
    }

    /// Goes to the next item that there is, or the one before.
    fn step(&mut self, w: &mut Windows, by: isize) {
        let Some(level) = self.open.len().checked_sub(1) else { return };
        let open = &self.open[level];
        let Some(menu) = w.menus.get(&open.menu) else { return };
        let count = menu.items.len() as isize;
        let from = open.hot.map_or(if by > 0 { -1 } else { count }, |hot| hot as isize);
        let places = (1..=count).map(|i| (from + i * by).rem_euclid(count) as usize);
        let Some(next) = places.into_iter().find(|&i| menu.items[i].can_be_hot()) else { return };
        self.set_hot(w, level, Some(next), false);
        self.open[level].show_item(w, next);
    }

    fn step_title(&mut self, w: &mut Windows, by: isize) {
        let Root::Bar(frame, title) = self.kind else { return };
        let bar = w.frames.get(&frame).map_or(0, |frame| frame.menu_bar);
        let count = w.menus.get(&bar).map_or(0, |menu| menu.items.len()) as isize;
        if count > 0 {
            self.open_from_bar(w, frame, (title as isize + by).rem_euclid(count) as usize);
            self.step(w, 1);
        }
    }

    /// Opens the menu of the item, or chooses it.
    fn enter(&mut self, w: &mut Windows) {
        let Some(level) = self.open.len().checked_sub(1) else { return };
        let Some(i) = self.open[level].hot else { return };
        let Some(item) = w.menus.get(&self.open[level].menu).map(|menu| menu.items[i].clone()) else { return };
        if item.sub != 0 {
            self.set_hot(w, level, Some(i), true);
            self.step(w, 1);
        } else {
            self.done = Some(item.data);
        }
    }

    fn mouse(&mut self, w: &mut Windows, event: &Event) {
        let (x, y) = (event.x, event.y);
        let level = self.open.iter().rposition(|open| open.rect.contains(x, y));
        let mut title = None;
        if let (None, Root::Bar(frame, _)) = (level, self.kind) {
            let corner = w.frames.get(&frame).map_or((0, 0), |frame| (frame.rect.x, frame.rect.y));
            if (corner.1..corner.1 + w.menu_height(frame)).contains(&y) {
                title = Tracker::title_at(w, frame, x - corner.0);
            }
        }
        match event.kind {
            Kind::Wheel => {
                if let Some(level) = level {
                    self.open[level].scroll(w, event.wheel * 40);
                }
            }
            Kind::Move => {
                self.moved = true;
                if let Some(level) = level {
                    let hot = self.open[level].item_at(w, y);
                    self.set_hot(w, level, hot, true);
                    let Rect { y: top, height, .. } = self.open[level].rect;
                    if y < top + 10 {
                        self.open[level].scroll(w, -20);
                    } else if y >= top + height - 10 {
                        self.open[level].scroll(w, 20);
                    }
                } else if let (Some(new), Root::Bar(frame, old)) = (title, self.kind) {
                    if new != old {
                        self.open_from_bar(w, frame, new);
                        // The menu may be empty, and nothing would be open then.
                        if self.open.is_empty() {
                            self.done = Some(0);
                        }
                        Tracker::show_title(self, w);
                    }
                } else if let Some(last) = self.open.len().checked_sub(1) {
                    self.set_hot(w, last, None, false);
                }
            }
            Kind::Press => {
                if level.is_none() && self.kind != Root::Dialog {
                    self.done = Some(0);
                }
            }
            Kind::Release => {
                let held = self.since.elapsed() > Duration::from_millis(300);
                let Some(level) = level else {
                    // Let go outside after holding the button all the time.
                    if held && self.moved && title.is_none() && self.kind == Root::Popup {
                        self.done = Some(0);
                    }
                    return;
                };
                if !held && !self.moved {
                    return;
                }
                let hot = self.open[level].item_at(w, y);
                self.set_hot(w, level, hot, true);
                let item = hot.and_then(|i| w.menus.get(&self.open[level].menu)?.items.get(i));
                if let Some(item) = item.filter(|item| item.sub == 0) {
                    self.done = Some(item.data);
                }
            }
            _ => {}
        }
    }

    /// The bar with another title open. It is drawn from what is in `w`, where this is not now.
    fn show_title(&self, w: &mut Windows) {
        if let Root::Bar(frame, _) = self.kind {
            w.tracker = Some(Tracker::new(self.kind));
            Tracker::show_bar(w, frame);
            w.tracker = None;
        }
    }

    fn key(&mut self, w: &mut Windows, key: &Key) {
        let control = key.modifiers & keys::CONTROL != 0;
        let letter = char::from_u32(key.character).filter(|_| control);
        match (key.symbol, letter) {
            (0xFF54, _) | (_, Some('n')) => self.step(w, 1),
            (0xFF52, _) | (_, Some('p')) => self.step(w, -1),
            (0xFF0D, _) => self.enter(w),
            (0xFF1B, _) | (_, Some('g')) => self.done = Some(0),
            (0xFF53, _) | (_, Some('f')) => {
                let depth = self.open.len();
                let sub = self.open.last().and_then(|open| Some(w.menus.get(&open.menu)?.items[open.hot?].sub));
                if sub.is_some_and(|sub| sub != 0) {
                    self.enter(w);
                }
                if self.open.len() == depth {
                    self.step_title(w, 1);
                    self.show_title(w);
                }
            }
            (0xFF51, _) | (_, Some('b')) => {
                if self.open.len() > 1 {
                    self.open.pop().unwrap().close();
                } else {
                    self.step_title(w, -1);
                    self.show_title(w);
                }
            }
            _ => {
                // The next item that begins so.
                let Some(c) = char::from_u32(key.character).filter(|c| !control && c.is_alphanumeric()) else { return };
                let Some(level) = self.open.len().checked_sub(1) else { return };
                let Some(menu) = w.menus.get(&self.open[level].menu) else { return };
                let (count, from) = (menu.items.len(), self.open[level].hot.map_or(0, |hot| hot + 1));
                let begins = |i: &usize| {
                    let item = &menu.items[*i];
                    item.can_be_hot() && item.label.to_lowercase().starts_with(c.to_ascii_lowercase())
                };
                if let Some(next) = (0..count).map(|i| (from + i) % count).find(begins) {
                    self.set_hot(w, level, Some(next), false);
                    self.open[level].show_item(w, next);
                }
            }
        }
    }

    /// Returns whether a menu is open, and has taken what happened.
    fn handle(w: &mut Windows, f: impl FnOnce(&mut Tracker, &mut Windows)) -> bool {
        let Some(mut tracker) = w.tracker.take() else { return false };
        f(&mut tracker, w);
        match tracker.done {
            Some(chosen) => {
                tracker.finish(w, chosen);
                // Emacs was told nothing of the mouse in the meantime.
                let ((x, y), buttons) = (w.mouse, w.buttons);
                w.on_mouse(&Event { x, y, buttons, ..Event::new(Kind::Move) });
            }
            None => w.tracker = Some(tracker),
        }
        true
    }

    pub fn on_mouse(w: &mut Windows, event: &Event) -> bool {
        Tracker::handle(w, |tracker, w| tracker.mouse(w, event))
    }

    pub fn on_key(w: &mut Windows, key: &Key) -> bool {
        Tracker::handle(w, |tracker, w| tracker.key(w, key))
    }

    fn finish(self, w: &mut Windows, chosen: Number) {
        self.open.iter().for_each(|open| open.close());
        match self.kind {
            Root::Bar(frame, _) => {
                Tracker::show_bar(w, frame);
                let window = pointer(frame);
                if chosen != 0 {
                    w.send(MENU_BAR_SELECT, Selected { window, item: pointer(chosen) });
                }
                w.send(MENU_BAR_CLOSE, Closed { window });
            }
            Root::Popup | Root::Dialog => {
                w.result = Some(chosen);
                wake();
            }
        }
    }
}
