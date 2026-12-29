//! Plays the part of compiled code. All goroutines share one scheduler, so it is a single test.

#![cfg(windows)]
#![allow(unsafe_code, reason = "starts goroutines like compiled code")]

use std::ptr::{NonNull, null};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use neon_gc::{HeapType, HeapTypeKind, allocate, collect_at_every, neon_roots, protect};
use neon_scheduler::goroutines::{
    Error, current, function, give_turn, pause, sleep, start, wait, wake,
};
use neon_scheduler::neon_pause_flag;

static EVENTS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static ENDED: AtomicUsize = AtomicUsize::new(0);
static JOB: AtomicUsize = AtomicUsize::new(0);
static WAITING: Mutex<Vec<usize>> = Mutex::new(Vec::new());

/// Creates an object that holds a number.
fn number(value: u64) -> NonNull<u8> {
    let object = allocate(16, 0).expect("there is memory");
    // SAFETY: the object has room for this after its header.
    unsafe { object.cast::<u64>().add(1).write(value) };
    object
}

fn value_of(object: NonNull<u8>) -> u64 {
    // SAFETY: all objects come from `number`.
    unsafe { object.cast::<u64>().add(1).read() }
}

fn my_number() -> u64 {
    value_of(function().expect("this is not the first goroutine"))
}

fn events() -> Vec<u64> {
    std::mem::take(&mut EVENTS.lock().unwrap())
}

fn note() {
    let number = my_number();
    EVENTS.lock().unwrap().push(number);
}

extern "C" fn run() {
    match JOB.load(Ordering::Relaxed) {
        0 => {
            note();
            give_turn();
            note();
        }
        1 => {
            sleep((10 - my_number()) * 3_000_000);
            note();
        }
        // Objects stay alive while others create more. The stack has room for quite a lot.
        2 => {
            let mine = my_number();
            let _first = protect(number(mine + 1));
            let _second = protect(number(mine + 2));
            for _ in 0..5 {
                number(0);
                give_turn();
                let top = [1, 2].map(|index| neon_roots[index].load(Ordering::Relaxed));
                let values = top.map(|object| value_of(NonNull::new(object).unwrap()));
                assert_eq!(values, [mine + 1, mine + 2]);
                assert_eq!(my_number(), mine);
            }
            assert_eq!(use_stack(700), 700);
        }
        3 => {
            WAITING.lock().unwrap().push(current());
            assert_eq!(wait(), Ok(()));
            note();
        }
        _ => {
            while ENDED.load(Ordering::Relaxed) < 10 {
                if neon_pause_flag.load(Ordering::Relaxed) != 0 {
                    pause();
                }
            }
        }
    }
    ENDED.fetch_add(1, Ordering::Relaxed);
}

#[inline(never)]
fn use_stack(calls: usize) -> usize {
    let bytes = std::hint::black_box([1_u8; 1000]);
    if calls == 0 {
        0
    } else {
        use_stack(calls - 1) + usize::from(bytes[calls % 1000])
    }
}

fn begin(job: usize, numbers: std::ops::Range<u64>) {
    JOB.store(job, Ordering::Relaxed);
    ENDED.store(0, Ordering::Relaxed);
    for value in numbers {
        // SAFETY: the object is managed, and `run` keeps to the rules.
        assert_eq!(unsafe { start(number(value), run) }, Ok(()));
    }
}

fn wait_for(count: usize) {
    while ENDED.load(Ordering::Relaxed) < count {
        give_turn();
    }
}

#[test]
fn goroutines_take_turns() {
    let types = [HeapType {
        kind: HeapTypeKind::OBJECT,
        reference_count: 0,
        references: null(),
    }];
    let types = Box::leak(Box::new(types));
    // SAFETY: there is one type, and no global variables.
    unsafe { neon_gc::start(types.as_ptr(), 1, null(), 0) };
    assert_eq!(function(), None);
    assert_eq!(wait(), Err(Error::Deadlock));

    // They run in the order in which they were started.
    begin(0, 0..4);
    assert_eq!(events(), []);
    wait_for(4);
    assert_eq!(events(), [0, 1, 2, 3, 0, 1, 2, 3]);

    // The first to wake up continues first, and others wait without using the processor.
    let before = Instant::now();
    begin(1, 0..4);
    sleep(40_000_000);
    assert!(before.elapsed() >= Duration::from_millis(40));
    assert_eq!(events(), [3, 2, 1, 0]);

    // More than there are spare stacks, with a collection at each allocation.
    collect_at_every(1);
    for _ in 0..2 {
        begin(2, 0..400);
        wait_for(400);
    }

    // Each waits until it is woken, unless that happened before.
    begin(3, 0..3);
    give_turn();
    let waiting = std::mem::take(&mut *WAITING.lock().unwrap());
    assert_eq!(events(), []);
    for &goroutine in waiting.iter().rev() {
        wake(goroutine);
    }
    wait_for(3);
    assert_eq!(events(), [2, 1, 0]);
    wake(current());
    assert_eq!(wait(), Ok(()));

    // They do nothing but calculate, and get turns anyway.
    begin(4, 0..3);
    let before = Instant::now();
    sleep(1_000_000);
    ENDED.store(10, Ordering::Relaxed);
    assert!(before.elapsed() < Duration::from_secs(5));
    wait_for(13);
    assert_eq!(wait(), Err(Error::Deadlock));
}
