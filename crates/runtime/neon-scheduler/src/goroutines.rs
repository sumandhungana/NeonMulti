//! Goroutines, which are fibers that take turns on one thread.
//!
//! Only the thread that runs the program may call these functions. One goroutine changes directly
//! to the next, so there is none that only decides. The references that a goroutine needs are part
//! of its record while others run.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::Thread;
use std::time::{Duration, Instant};

use neon_platform::fiber::{self, Fiber};

use crate::turns::{STEP, next_random, seed, turn_length};
use crate::{Object, neon_pause_flag};

/// How long a goroutine runs before it has to let others continue.
const TURN: Duration = Duration::from_millis(10);

/// How much room the stack of each goroutine but the first has, in bytes.
const STACK_SIZE: usize = 1 << 20;

/// How many stacks of goroutines that have ended are kept for others.
const SPARE_STACKS: usize = 256;

/// How many references there is still room for in the record of a goroutine that has ended.
const SPARE_REFERENCES: usize = 64;

/// Why the program cannot go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// All goroutines wait, and nothing will wake them.
    Deadlock,
    /// The system does not provide another stack.
    NoStack,
}

#[derive(Default)]
struct Goroutine {
    /// `None` if its stack was freed after its end.
    fiber: Option<Fiber>,
    /// The function that it runs. The first of its references keeps that alive.
    function: Option<usize>,
    /// What the garbage collector must know while others run. Empty while it runs.
    references: Vec<usize>,
    /// Whether it waits for [`wake`].
    is_waiting: bool,
    /// Whether that was called before it waits.
    is_woken: bool,
}

/// The position of a goroutine in [`Goroutines::all`]. The first one is 0.
type Id = usize;

struct Goroutines {
    all: Vec<Goroutine>,
    running: Id,
    /// Those that can continue, in the order in which they became that.
    ready: VecDeque<Id>,
    /// Those that sleep: until when, and since when compared to others.
    sleeping: BinaryHeap<Reverse<(u64, u64, Id)>>,
    /// How many times goroutines went to sleep.
    sleeps: u64,
    /// Those that have ended, with a stack and without one.
    spare: Vec<Id>,
    free: Vec<Id>,
    /// A stack that must be freed after changing to another one.
    unused: Option<Fiber>,
    /// What each goroutine runs.
    entry: Option<extern "C" fn()>,
    /// The state of a generator of numbers that decides all turns, for tests.
    random: Option<u64>,
    /// The time in that case, in nanoseconds.
    time: u64,
    /// How many calls of [`pause`] are left until the next change of turns in that case.
    pauses: u32,
}

static GOROUTINES: Mutex<Option<Goroutines>> = Mutex::new(None);

/// How many times the turn has changed.
static TURNS: AtomicU64 = AtomicU64::new(0);

/// Whether other goroutines could need a turn, now or after some time.
static ARE_OTHERS_WAITING: AtomicBool = AtomicBool::new(false);

type Guard = MutexGuard<'static, Option<Goroutines>>;

/// Locks the goroutines. The first one always exists. Nothing may change to another stack in the
/// meantime.
fn lock() -> Guard {
    let mut goroutines = GOROUTINES.lock().unwrap_or_else(PoisonError::into_inner);
    goroutines.get_or_insert_with(|| {
        neon_gc::add_others(visit_references);
        let main = Goroutine {
            fiber: fiber::enter(),
            ..Goroutine::default()
        };
        Goroutines {
            all: vec![main],
            running: 0,
            ready: VecDeque::new(),
            sleeping: BinaryHeap::new(),
            sleeps: 0,
            spare: Vec::new(),
            free: Vec::new(),
            unused: None,
            entry: None,
            random: seed(),
            time: 0,
            pauses: 0,
        }
    });
    goroutines
}

fn goroutines(guard: &mut Guard) -> &mut Goroutines {
    guard.as_mut().expect("`lock` creates the goroutines")
}

fn visit_references(visit: &mut dyn FnMut(usize)) {
    for goroutine in &goroutines(&mut lock()).all {
        for &reference in &goroutine.references {
            visit(reference);
        }
    }
}

impl Goroutines {
    fn now(&self) -> u64 {
        static START: OnceLock<Instant> = OnceLock::new();
        if self.random.is_some() {
            return self.time;
        }
        let elapsed = START.get_or_init(Instant::now).elapsed();
        u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX)
    }

    /// Makes those ready that have slept for long enough.
    fn wake_sleeping(&mut self) {
        if self.sleeping.is_empty() {
            return;
        }
        let now = self.now();
        while let Some(&Reverse((until, _, id))) = self.sleeping.peek() {
            if until > now {
                break;
            }
            self.sleeping.pop();
            self.ready.push_back(id);
        }
    }

    /// Takes the next goroutine that can continue. Waits if all others sleep.
    fn next(&mut self) -> Result<Id, Error> {
        loop {
            self.wake_sleeping();
            let position = match &mut self.random {
                Some(state) => next_random(state, self.ready.len()),
                None => 0,
            };
            if let Some(id) = self.ready.remove(position) {
                return Ok(id);
            }
            let Some(&Reverse((until, ..))) = self.sleeping.peek() else {
                return Err(Error::Deadlock);
            };
            if self.random.is_some() {
                self.time = self.time.max(until);
            } else {
                ARE_OTHERS_WAITING.store(false, Ordering::SeqCst);
                let limit = Duration::from_nanos(until.saturating_sub(self.now()));
                std::thread::sleep(limit);
            }
        }
    }
}

/// Lets the next goroutine continue. Returns when the current one has its turn again, which must
/// be ready, sleep or wait for something.
fn change(mut guard: Guard) -> Result<(), Error> {
    let state = goroutines(&mut guard);
    let next = state.next()?;
    let me = state.running;
    if next == me {
        return Ok(());
    }
    neon_gc::take_roots(&mut state.all[me].references);
    state.running = next;
    TURNS.fetch_add(1, Ordering::Relaxed);
    watch_others(state);
    let fiber = state.all[next].fiber.ok_or(Error::NoStack)?;
    drop(guard);
    // SAFETY: `lock` made this thread able to do this, and is not in use. The fiber belongs to
    // a goroutine that is not the current one and has not ended.
    unsafe { fiber::switch(fiber) };
    arrive();
    Ok(())
}

/// What a goroutine does first whenever it gets its turn.
fn arrive() {
    let mut guard = lock();
    let state = goroutines(&mut guard);
    if let Some(unused) = state.unused.take() {
        // SAFETY: the goroutine that had it has ended, and changed to this one.
        unsafe { fiber::delete(unused) };
    }
    let me = &mut state.all[state.running];
    neon_gc::restore_roots(&me.references);
    me.references.clear();
}

/// Makes loops call [`pause`] after a while if others wait.
fn watch_others(state: &Goroutines) {
    static WATCH: OnceLock<Option<Thread>> = OnceLock::new();
    if state.random.is_some() {
        return;
    }
    let are_waiting = !state.ready.is_empty() || !state.sleeping.is_empty();
    if ARE_OTHERS_WAITING.swap(are_waiting, Ordering::SeqCst) || !are_waiting {
        return;
    }
    let watch = WATCH.get_or_init(|| {
        let thread = std::thread::Builder::new().spawn(|| watch());
        // Without it, goroutines only change where they wait.
        thread.ok().map(|thread| thread.thread().clone())
    });
    if let Some(watch) = watch {
        watch.unpark();
    }
}

fn watch() -> ! {
    loop {
        while !ARE_OTHERS_WAITING.load(Ordering::SeqCst) {
            std::thread::park();
        }
        let turn = TURNS.load(Ordering::Relaxed);
        std::thread::sleep(TURN);
        if ARE_OTHERS_WAITING.load(Ordering::SeqCst) && TURNS.load(Ordering::Relaxed) == turn {
            neon_pause_flag.store(1, Ordering::Relaxed);
        }
    }
}

/// Starts a goroutine, which calls `entry`. That finds out what to do with [`function`].
///
/// # Safety
///
/// `function` must be a managed object, and `entry` compiled code that follows the rules of the
/// garbage collector. It must be the same for all goroutines.
///
/// # Errors
///
/// Fails if there is not enough memory for a stack.
pub unsafe fn start(function: Object, entry: extern "C" fn()) -> Result<(), Error> {
    let mut guard = lock();
    let state = goroutines(&mut guard);
    state.entry = Some(entry);
    let id = match state.spare.pop() {
        Some(id) => id,
        None => {
            if state.all[0].fiber.is_none() {
                return Err(Error::NoStack);
            }
            let fiber = fiber::create(STACK_SIZE, run).ok_or(Error::NoStack)?;
            let id = state.free.pop().unwrap_or_else(|| {
                state.all.push(Goroutine::default());
                state.all.len() - 1
            });
            state.all[id].fiber = Some(fiber);
            id
        }
    };
    let address = function.as_ptr().expose_provenance();
    let goroutine = &mut state.all[id];
    goroutine.function = Some(address);
    goroutine.references.push(address);
    state.ready.push_back(id);
    watch_others(state);
    Ok(())
}

/// What runs on each stack: one goroutine after another.
extern "C" fn run() {
    arrive();
    loop {
        let entry = goroutines(&mut lock()).entry;
        if let Some(entry) = entry {
            entry();
        }
        finish();
    }
}

/// Ends the current goroutine. Returns when its stack belongs to another one.
fn finish() {
    let mut guard = lock();
    let state = goroutines(&mut guard);
    let me = state.running;
    neon_gc::forget_roots();
    let goroutine = &mut state.all[me];
    goroutine.function = None;
    goroutine.references.shrink_to(SPARE_REFERENCES);
    if state.spare.len() < SPARE_STACKS {
        state.spare.push(me);
    } else {
        state.unused = goroutine.fiber.take();
        state.free.push(me);
    }
    if let Err(error) = change(guard) {
        fail(error);
    }
}

/// What to do when the program cannot go on after the end of a goroutine.
static FAIL: OnceLock<fn(Error) -> !> = OnceLock::new();

fn fail(error: Error) -> ! {
    match FAIL.get() {
        Some(fail) => fail(error),
        None => std::process::abort(),
    }
}

/// Decides what happens if the program cannot go on after the end of a goroutine, where nobody
/// can get an error. Only the first call counts.
pub fn on_failure(fail: fn(Error) -> !) {
    let _ = FAIL.set(fail);
}

/// Returns the function that the current goroutine was started with, or `None` for the first.
#[must_use]
pub fn function() -> Option<Object> {
    let mut guard = lock();
    let state = goroutines(&mut guard);
    let address = state.all[state.running].function?;
    Object::new(std::ptr::with_exposed_provenance_mut(address))
}

/// Lets others continue if the turn of the current goroutine has been long enough. Loops call
/// this once [`neon_pause_flag`] is set.
pub fn pause() {
    let mut guard = lock();
    let state = goroutines(&mut guard);
    if let Some(random) = &mut state.random {
        state.time += STEP;
        if let Some(pauses) = state.pauses.checked_sub(1) {
            state.pauses = pauses;
            return;
        }
        state.pauses = turn_length(random);
    } else {
        neon_pause_flag.store(0, Ordering::Relaxed);
    }
    give_way(guard);
}

/// Lets all others continue that can.
pub fn give_turn() {
    let mut guard = lock();
    let state = goroutines(&mut guard);
    if state.random.is_some() {
        state.time += STEP;
    }
    give_way(guard);
}

fn give_way(mut guard: Guard) {
    let state = goroutines(&mut guard);
    state.wake_sleeping();
    if state.ready.is_empty() {
        return;
    }
    let me = state.running;
    state.ready.push_back(me);
    if let Err(error) = change(guard) {
        fail(error);
    }
}

/// Lets others continue for at least some nanoseconds.
pub fn sleep(nanoseconds: u64) {
    let mut guard = lock();
    let state = goroutines(&mut guard);
    let until = state.now().saturating_add(nanoseconds);
    state.sleeps += 1;
    let entry = (until, state.sleeps, state.running);
    state.sleeping.push(Reverse(entry));
    if let Err(error) = change(guard) {
        fail(error);
    }
}

/// Returns the number of the current goroutine. Another one can have it later.
#[must_use]
pub fn current() -> usize {
    goroutines(&mut lock()).running
}

/// Waits until another goroutine calls [`wake`] for this one, unless one already did.
///
/// # Errors
///
/// Fails if no other goroutine can ever continue.
pub fn wait() -> Result<(), Error> {
    let mut guard = lock();
    let state = goroutines(&mut guard);
    let me = &mut state.all[state.running];
    if std::mem::take(&mut me.is_woken) {
        return Ok(());
    }
    me.is_waiting = true;
    change(guard)
}

/// Lets a goroutine continue that waits, or makes sure that it does not wait next time. It must not
/// have ended.
pub fn wake(goroutine: usize) {
    let mut guard = lock();
    let state = goroutines(&mut guard);
    let Some(other) = state.all.get_mut(goroutine) else {
        return;
    };
    if std::mem::take(&mut other.is_waiting) {
        state.ready.push_back(goroutine);
        watch_others(state);
    } else {
        other.is_woken = true;
    }
}
