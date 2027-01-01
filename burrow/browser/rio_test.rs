//! Tries Firefox's drawing and input without Firefox: draws two layers and prints what the mouse and
//! the keyboard do, until q is typed.

use rio::{Display, Event, Kind, Layer, Rect};
use std::sync::{mpsc, Arc};

fn paint(display: &Display, layer: &Layer, width: i32, height: i32, color: impl Fn(i32, i32) -> u32) {
    layer.draw(width, height, |pixels| {
        for (row, y) in pixels.chunks_mut(width as usize).zip(0..) {
            row.iter_mut().zip(0..).for_each(|(pixel, x)| *pixel = color(x, y));
        }
    });
    display.update(layer, &[Rect::new(0, 0, width, height)]);
}

#[no_mangle]
extern "C" fn main() -> i32 {
    let Some(display) = Display::get() else {
        println!("no window");
        return 1;
    };
    rio::set_title("rio_test");
    rio::write_snarf("cut ünd paste".as_bytes());
    println!("snarf: {}", String::from_utf8_lossy(&rio::read_snarf()));

    let (back, menu) = (Arc::new(Layer::default()), Arc::new(Layer::default()));
    display.raise(&back);
    display.raise(&menu);
    let draw = |(width, height): (i32, i32)| {
        display.place(&back, Rect::new(0, 0, width, height), true, true);
        paint(display, &back, width, height, |x, y| {
            0xFF00_0000 | ((x * 255 / width) << 16 | (y * 255 / height) << 8) as u32
        });
        display.place(&menu, Rect::new(100, 100, 300, 200), true, false);
        paint(display, &menu, 300, 200, |_, _| 0x8000_0080);
        println!("drawn {width} {height}");
    };
    draw(display.size());

    let (sender, events) = mpsc::channel::<Event>();
    display.listen(move |event| sender.send(event).unwrap());
    for event in events {
        match event.kind {
            Kind::Move => continue,
            Kind::Resize => draw((event.x, event.y)),
            _ => println!("{event:?}"),
        }
        let menu_hit = display.at(event.x, event.y).is_some_and(|layer| Arc::ptr_eq(&layer, &menu));
        if event.kind == Kind::Press {
            println!("menu: {menu_hit}");
        }
        if event.text == 'q' as u32 || event.kind == Kind::Close {
            break;
        }
    }
    println!("bye");
    0
}
