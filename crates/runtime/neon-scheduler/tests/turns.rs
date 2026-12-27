//! Plays the part of compiled code. All threads share one scheduler, so it is a single test.

#![allow(unsafe_code, reason = "starts threads like compiled code")]

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use neon_scheduler::{
    State, ThreadId, Waited, begin_class, current, decide_turns, end_class, enter, exit, finish,
    holds, interrupt, is_interrupted, join, notify, pause, sleep, start, state, wait,
    wait_for_class,
};

static EVENTS: Mutex<Vec<(u32, &str)>> = Mutex::new(Vec::new());
static INSIDE: AtomicU32 = AtomicU32::new(0);

fn note(event: &'static str) {
    EVENTS.lock().unwrap().push((current().0.0, event));
}

extern "C" fn run() {
    let (id, object) = current();
    assert!(object.is_some());
    // No other thread may be here at the same time, except during the calls below.
    for _ in 0..100 {
        assert_eq!(INSIDE.fetch_add(1, Ordering::SeqCst), 0);
        std::thread::yield_now();
        assert_eq!(INSIDE.fetch_sub(1, Ordering::SeqCst), 1);
        pause();
    }
    assert_eq!(current().0, id);
    let was_interrupted = sleep(u64::from(10 - id.0) * 1_000_000_000);
    note(if was_interrupted {
        "interrupted"
    } else {
        "slept"
    });
}

#[test]
fn threads_take_turns_and_wait_for_each_other() {
    decide_turns(5);
    let start = |is_daemon| {
        let object = neon_gc::allocate(16, 0).unwrap();
        // SAFETY: nothing collects garbage here.
        unsafe { start(object, is_daemon, run) }.unwrap()
    };
    let [a, b, c, daemon] = [start(false), start(false), start(false), start(true)];
    assert_eq!([a, b, c, daemon].map(|id| id.0), [2, 3, 4, 5]);
    assert!(current().1.is_none());

    // Waits for less time than any of them.
    assert!(!join(a, Some(1_000_000_000)));
    assert_eq!(state(a), State::Waiting { has_limit: true });
    interrupt(c);
    assert!(is_interrupted(c, false));
    assert!(!join(c, None));
    assert_eq!(state(c), State::Ended);
    assert!(!is_interrupted(c, false));
    // An interrupted thread does not wait at all, but only once.
    interrupt(ThreadId(1));
    assert!(sleep(1));
    assert!(!sleep(1));

    // Locks count how often a thread entered them.
    let object = neon_gc::allocate(16, 0).unwrap();
    assert!(!holds(object) && !exit(object) && !notify(object, true));
    assert_eq!(wait(object, Some(1)), Waited::NotOwner);
    enter(object);
    enter(object);
    assert!(exit(object) && holds(object));
    // Nobody sends a message, but the time passes. The lock is held again then.
    assert_eq!(wait(object, Some(5)), Waited::Done);
    assert!(holds(object));
    interrupt(ThreadId(1));
    assert_eq!(wait(object, None), Waited::Interrupted);
    assert!(notify(object, false) && exit(object) && !holds(object));

    // The thread that initializes a class does not wait for itself.
    begin_class(7);
    assert!(wait_for_class(7));
    end_class(7, false);
    assert!(wait_for_class(7));
    begin_class(8);
    end_class(8, true);
    assert!(!wait_for_class(8));

    finish();
    assert_eq!(state(ThreadId(1)), State::Ended);
    // The times decide about the order. Nobody waits for the daemon, which was faster here.
    let events = EVENTS.lock().unwrap();
    assert_eq!(
        *events,
        [(4, "interrupted"), (5, "slept"), (3, "slept"), (2, "slept")]
    );
}
