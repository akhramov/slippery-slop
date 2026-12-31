//! Does Rust's standard library work on 9front? One line for each thing, and a status that is empty
//! when all are fine.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{mpsc, Arc, Barrier, Condvar, Mutex, Once, OnceLock, RwLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const THREADS: usize = 8;

static DROPPED: AtomicUsize = AtomicUsize::new(0);

struct Guard;

impl Drop for Guard {
    fn drop(&mut self) {
        DROPPED.fetch_add(1, SeqCst);
    }
}

thread_local! {
    static PLAIN: Cell<usize> = const { Cell::new(5) };
    static OWNED: RefCell<Vec<Guard>> = const { RefCell::new(Vec::new()) };
}

#[inline(never)]
fn dive(depth: usize) -> usize {
    let _guard = Guard;
    if depth == 0 {
        std::panic::panic_any(1234usize);
    }
    dive(depth - 1) + 1
}

fn on_threads<T: Send>(body: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let body = &body;
    thread::scope(|s| {
        let all: Vec<_> = (0..THREADS).map(|i| s.spawn(move || body(i))).collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    })
}

fn unwinds() -> bool {
    let before = DROPPED.load(SeqCst);
    let caught = catch_unwind(|| dive(100)).unwrap_err();
    caught.downcast_ref() == Some(&1234usize) && DROPPED.load(SeqCst) - before == 101
}

fn mutex_and_condvar() -> bool {
    let turn = (Mutex::new((0, 0)), Condvar::new());
    on_threads(|i| {
        for _ in 0..500 {
            let mut t = turn.1.wait_while(turn.0.lock().unwrap(), |t| t.0 != i).unwrap();
            *t = ((t.0 + 1) % THREADS, t.1 + 1);
            turn.1.notify_all();
        }
    });
    let done = turn.0.lock().unwrap().1;
    done == 500 * THREADS
}

fn rwlock_and_once() -> bool {
    static ONCE: Once = Once::new();
    static CELL: OnceLock<usize> = OnceLock::new();
    static RUNS: AtomicUsize = AtomicUsize::new(0);
    let sum = RwLock::new(0);
    let barrier = Barrier::new(THREADS);
    on_threads(|i| {
        barrier.wait();
        ONCE.call_once(|| {
            RUNS.fetch_add(1, SeqCst);
        });
        CELL.get_or_init(|| RUNS.fetch_add(1, SeqCst));
        for _ in 0..1000 {
            *sum.write().unwrap() += i;
            assert!(*sum.read().unwrap() >= i);
        }
    });
    let sum = *sum.read().unwrap();
    RUNS.load(SeqCst) == 2 && sum == 1000 * THREADS * (THREADS - 1) / 2
}

fn channel() -> bool {
    let (send, receive) = mpsc::channel();
    let threads: Vec<_> = (0..THREADS)
        .map(|_| {
            let send = send.clone();
            thread::spawn(move || (0..1000).for_each(|n| send.send(n).unwrap()))
        })
        .collect();
    drop(send);
    let sum: usize = receive.iter().sum();
    threads.into_iter().all(|t| t.join().is_ok()) && sum == THREADS * 999 * 500
}

fn locals_are_separate() -> bool {
    PLAIN.set(100);
    on_threads(|i| {
        let fresh = PLAIN.get() == 5;
        PLAIN.set(i);
        (0..50).for_each(|_| thread::yield_now());
        fresh && PLAIN.get() == i
    })
    .into_iter()
    .all(|ok| ok)
        && PLAIN.get() == 100
}

fn locals_are_dropped() -> bool {
    let before = DROPPED.load(SeqCst);
    let threads: Vec<_> =
        (0..THREADS).map(|_| thread::spawn(|| OWNED.with_borrow_mut(|v| v.push(Guard)))).collect();
    threads.into_iter().for_each(|t| t.join().unwrap());
    DROPPED.load(SeqCst) - before == THREADS
}

fn time_passes() -> bool {
    let start = Instant::now();
    thread::sleep(Duration::from_millis(50));
    let year = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs() / 31_556_952 + 1970;
    start.elapsed() >= Duration::from_millis(45) && (2025..2100).contains(&year)
}

fn hash_map() -> bool {
    let map: HashMap<String, usize> = (0..10_000).map(|i| (format!("key {i}"), i)).collect();
    (0..10_000).all(|i| map[&format!("key {i}")] == i)
}

fn files() -> std::io::Result<bool> {
    let path = "/tmp/firefox9-rust";
    let mut f = std::fs::File::create(path)?;
    f.write_all(b"hello from Rust")?;
    drop(f);
    let mut f = std::fs::File::open(path)?;
    let mut text = String::new();
    f.seek(SeekFrom::Start(6))?;
    f.read_to_string(&mut text)?;
    std::fs::remove_file(path)?;
    Ok(text == "from Rust" && std::fs::File::open(path).is_err())
}

#[no_mangle]
pub extern "C" fn main() -> i32 {
    std::panic::set_hook(Box::new(|_| ()));
    let mut failures = 0;
    let mut check = |what: &str, f: &dyn Fn() -> bool| {
        let ok = catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|e| {
            println!("     panic: {}", e.downcast_ref::<String>().map_or("?", |s| s));
            false
        });
        println!("{} {what}", if ok { "PASS" } else { "FAIL" });
        failures += !ok as i32;
    };
    check("panic across 100 frames, dropping what is on the way", &unwinds);
    check("8 threads taking turns with a condition variable", &mutex_and_condvar);
    check("RwLock, Once, OnceLock and Barrier", &rwlock_and_once);
    check("channel from 8 threads", &channel);
    check("panic in a thread is handed to join", &|| thread::spawn(|| dive(3)).join().is_err());
    check("thread_local is separate", &locals_are_separate);
    check("thread_local is dropped with its thread", &locals_are_dropped);
    check("sleeping, and what year it is", &time_passes);
    check("HashMap with random keys", &hash_map);
    check("Arc between threads", &|| {
        let a = Arc::new(7);
        on_threads(|_| *a.clone()).iter().sum::<i32>() == 56 && Arc::strong_count(&a) == 1
    });
    check("files", &|| files().unwrap_or_else(|e| {
        println!("     {e}");
        false
    }));
    println!("{}", if failures == 0 { "all passed" } else { "some FAILED" });
    failures
}
