//! Decides whose turn it is.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::hash::{BuildHasherDefault, Hasher};
use std::ptr::NonNull;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::{Object, neon_pause_flag};

/// How long a thread waits before it asks for its turn.
const TURN: Duration = Duration::from_millis(5);

/// How many nanoseconds pass at each call of [`pause`] if a seed decides about turns.
pub(crate) const STEP: u64 = 10_000;

/// The size of the native stack of each thread but the first.
const STACK_SIZE: usize = 2 << 20;

/// Identifies a thread. The first one is 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ThreadId(pub u32);

const MAIN: ThreadId = ThreadId(1);

/// What a thread does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// It runs, or would if it was its turn.
    Active,
    /// It waits for something, with or without a limit.
    Waiting {
        /// Whether it continues by itself at some time.
        has_limit: bool,
    },
    /// It waits for a lock.
    Blocked,
    /// It has ended, or there never was one.
    Ended,
}

/// Why a thread waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cause {
    Sleep,
    /// For the end of another thread.
    Join(ThreadId),
    /// For the end of all threads that the program has to wait for.
    Finish,
    /// For a lock, which it will hold this many times.
    Lock(Key, u32),
    /// For a message about an object.
    Notification(Key),
    /// For the end of the initialization of a class.
    Class(u32),
}

#[derive(Debug, Clone, Copy)]
enum Activity {
    Running,
    /// Waits for its turn.
    Ready,
    Blocked {
        cause: Cause,
        /// When to continue in any case, in nanoseconds.
        until: Option<u64>,
    },
    /// Does something that has nothing to do with the program's memory.
    Outside,
}

/// Identifies an object that is used as a lock, by its address. Objects do not move, and those
/// that a thread waits for or holds are not freed.
type Key = usize;

/// A fast hash for addresses, which are different enough by themselves.
#[derive(Default)]
struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_usize(byte.into());
        }
    }

    fn write_usize(&mut self, number: usize) {
        let mixed = (self.0 ^ number as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = mixed ^ mixed >> 32;
    }
}

struct Lock {
    owner: ThreadId,
    /// How many times the owner entered it.
    count: u32,
}

struct Thread {
    /// The object that represents the thread. The first element of the thread's stack of
    /// references keeps it alive.
    object: Option<usize>,
    activity: Activity,
    /// Signals that something changed for this thread.
    signal: Arc<Condvar>,
    is_interrupted: bool,
    is_daemon: bool,
    has_ended: bool,
    /// When it began to wait, compared with others.
    waiting_since: u64,
}

struct Threads {
    all: BTreeMap<ThreadId, Thread>,
    running: Option<ThreadId>,
    /// The threads that are ready, in the order in which they became that.
    ready: VecDeque<ThreadId>,
    last: ThreadId,
    /// The state of a generator of numbers that decides all turns, for tests. Then time passes
    /// in small steps, or until the next thread continues if all wait.
    random: Option<u64>,
    /// The time in that case.
    time: u64,
    /// How many calls of [`pause`] are left until the next change of turns in that case.
    pauses: u32,
    /// The locks that a thread holds.
    locks: HashMap<Key, Lock, BuildHasherDefault<KeyHasher>>,
    /// How many threads wait for one of them.
    waiting_for_locks: usize,
    /// The threads that initialize classes, by the numbers of these.
    classes: HashMap<u32, ThreadId>,
    /// The classes whose initialization failed.
    failed_classes: HashSet<u32>,
    /// How many times threads began to wait.
    waits: u64,
}

static THREADS: Mutex<Option<Threads>> = Mutex::new(None);

type Guard = MutexGuard<'static, Option<Threads>>;

/// Locks the threads. The first one always exists.
fn lock() -> Guard {
    let mut threads = THREADS.lock().unwrap_or_else(PoisonError::into_inner);
    threads.get_or_insert_with(|| {
        let mut all = BTreeMap::new();
        all.insert(MAIN, Thread::new(None, Activity::Running, false));
        Threads {
            all,
            running: Some(MAIN),
            ready: VecDeque::new(),
            last: MAIN,
            random: None,
            time: 0,
            pauses: 0,
            locks: HashMap::default(),
            waiting_for_locks: 0,
            classes: HashMap::new(),
            failed_classes: HashSet::new(),
            waits: 0,
        }
    });
    threads
}

fn threads(guard: &mut Guard) -> &mut Threads {
    guard.as_mut().expect("`lock` creates the threads")
}

/// Returns a number below `limit` that looks random, but only depends on the state.
pub(crate) fn next_random(state: &mut u64, limit: usize) -> usize {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    let limit = u64::try_from(limit.max(1)).unwrap_or(1);
    usize::try_from((*state >> 33) % limit).unwrap_or(0)
}

/// Decides how many calls of a function for pauses a turn lasts. Some turns are very short, and
/// some much longer.
pub(crate) fn turn_length(state: &mut u64) -> u32 {
    let longest = 1 << next_random(state, 14);
    u32::try_from(next_random(state, longest)).unwrap_or(0)
}

/// The state that decides about turns, if there is one. It is the seed until there are threads.
#[must_use]
pub fn seed() -> Option<u64> {
    threads(&mut lock()).random
}

impl Thread {
    fn new(object: Option<usize>, activity: Activity, is_daemon: bool) -> Self {
        Self {
            object,
            activity,
            signal: Arc::new(Condvar::new()),
            is_interrupted: false,
            is_daemon,
            has_ended: false,
            waiting_since: 0,
        }
    }
}

impl Threads {
    /// The thread whose turn it is. Only that one calls the functions of this crate.
    fn me(&self) -> ThreadId {
        self.running.unwrap_or(MAIN)
    }

    fn get(&mut self, id: ThreadId) -> &mut Thread {
        self.all.get_mut(&id).expect("the thread has not ended")
    }

    fn is_alive(&self, id: ThreadId) -> bool {
        self.all.get(&id).is_some_and(|thread| !thread.has_ended)
    }

    fn now(&self) -> u64 {
        static START: Mutex<Option<Instant>> = Mutex::new(None);
        if self.random.is_some() {
            return self.time;
        }
        let mut start = START.lock().unwrap_or_else(PoisonError::into_inner);
        let elapsed = start.get_or_insert_with(Instant::now).elapsed();
        u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX)
    }

    /// Returns a number below `limit` that looks random, but only depends on earlier ones.
    fn random(&mut self, limit: usize) -> usize {
        let state = self.random.as_mut();
        state.map_or(0, |state| next_random(state, limit))
    }

    fn make_ready(&mut self, id: ThreadId) {
        self.get(id).activity = Activity::Ready;
        self.ready.push_back(id);
        self.give_turn();
    }

    /// Lets the next thread run if no other does.
    fn give_turn(&mut self) {
        if self.running.is_some() {
            return;
        }
        if self.ready.is_empty() && self.random.is_some() {
            // Time passes until the first thread continues.
            let limits = self
                .all
                .iter()
                .filter_map(|(&id, thread)| match thread.activity {
                    Activity::Blocked { until, .. } => until.map(|until| (until, id)),
                    _ => None,
                });
            if let Some((until, id)) = limits.min() {
                self.time = self.time.max(until);
                self.get(id).activity = Activity::Ready;
                self.ready.push_back(id);
            }
        }
        let position = self.random(self.ready.len());
        if let Some(id) = self.ready.remove(position) {
            self.running = Some(id);
            self.get(id).signal.notify_one();
        } else if self.random.is_some() {
            // Tests should end instead of waiting forever.
            eprintln!("deadlock: all threads wait for each other");
            std::process::exit(1);
        }
    }

    /// Lets a little time pass, if that does not happen by itself.
    fn pass_time(&mut self) {
        self.time += STEP;
        let time = self.time;
        let is_over = |thread: &Thread| match thread.activity {
            Activity::Blocked { until, .. } => until.is_some_and(|until| until <= time),
            _ => false,
        };
        let threads = self.all.iter().filter(|(_, thread)| is_over(thread));
        for id in threads.map(|(&id, _)| id).collect::<Vec<_>>() {
            self.make_ready(id);
        }
    }

    /// Makes all threads continue that wait for something which has happened.
    fn wake(&mut self, has_happened: impl Fn(&Self, Cause) -> bool) {
        let waiting = self
            .all
            .iter()
            .filter_map(|(&id, thread)| match thread.activity {
                Activity::Blocked { cause, .. } if has_happened(self, cause) => Some(id),
                _ => None,
            });
        for id in waiting.collect::<Vec<_>>() {
            self.make_ready(id);
        }
    }

    /// Chooses one of the threads that wait for something: the one that did for the longest time,
    /// or any if a seed decides.
    fn choose(&mut self, is_suitable: impl Fn(Cause) -> bool) -> Option<ThreadId> {
        let suitable = self
            .all
            .iter()
            .filter_map(|(&id, thread)| match thread.activity {
                Activity::Blocked { cause, .. } if is_suitable(cause) => {
                    Some((thread.waiting_since, id))
                }
                _ => None,
            });
        let mut suitable: Vec<_> = suitable.collect();
        suitable.sort_unstable();
        let position = self.random(suitable.len());
        suitable.get(position).map(|&(_, id)| id)
    }

    /// Gives a lock up, and to the next thread that waits for it.
    fn unlock(&mut self, key: Key) {
        self.locks.remove(&key);
        if self.waiting_for_locks == 0 {
            return;
        }
        let next = self.choose(|cause| matches!(cause, Cause::Lock(other, _) if other == key));
        if let Some(owner) = next {
            if let Activity::Blocked {
                cause: Cause::Lock(_, count),
                ..
            } = self.get(owner).activity
            {
                self.locks.insert(key, Lock { owner, count });
                self.waiting_for_locks -= 1;
            }
            self.make_ready(owner);
        }
    }

    /// Whether the current thread holds a lock.
    fn holds(&self, key: Key) -> bool {
        let owner = self.locks.get(&key).map(|lock| lock.owner);
        owner == Some(self.me())
    }

    /// Whether the program has to wait for a thread other than the first.
    fn must_wait(&self) -> bool {
        let mut threads = self.all.iter();
        threads.any(|(&id, thread)| id != MAIN && !thread.is_daemon)
    }
}

/// Gives up the turn of the current thread, and returns when it has the next one.
fn give_up(mut guard: Guard, activity: Activity) -> Guard {
    let threads = threads(&mut guard);
    let me = threads.me();
    threads.waits += 1;
    threads.get(me).waiting_since = threads.waits;
    threads.get(me).activity = activity;
    if let Activity::Ready = activity {
        threads.ready.push_back(me);
    }
    neon_gc::suspend(me.0);
    threads.running = None;
    threads.give_turn();
    wait_for_turn(guard, me)
}

fn wait_for_turn(mut guard: Guard, me: ThreadId) -> Guard {
    let signal = Arc::clone(&threads(&mut guard).get(me).signal);
    loop {
        let threads = threads(&mut guard);
        if threads.running == Some(me) {
            break;
        }
        let activity = threads.get(me).activity;
        let limit = match activity {
            // Someone else decides about time.
            _ if threads.random.is_some() => None,
            Activity::Ready => Some(TURN),
            Activity::Blocked { until, .. } => {
                let now = threads.now();
                until.map(|until| Duration::from_nanos(until.saturating_sub(now)))
            }
            _ => None,
        };
        if limit == Some(Duration::ZERO) {
            threads.make_ready(me);
            continue;
        }
        let Some(limit) = limit else {
            guard = signal.wait(guard).unwrap_or_else(PoisonError::into_inner);
            continue;
        };
        let result = signal.wait_timeout(guard, limit);
        let (next, result) = result.unwrap_or_else(PoisonError::into_inner);
        guard = next;
        if result.timed_out() && matches!(activity, Activity::Ready) {
            neon_pause_flag.store(1, Ordering::Relaxed);
        }
    }
    threads(&mut guard).get(me).activity = Activity::Running;
    neon_gc::resume(me.0);
    guard
}

/// Lets the given number decide all changes of turns, after one or more calls of [`pause`]. The
/// same number always leads to the same order. For tests, before there are
/// other threads.
pub fn decide_turns(seed: u64) {
    threads(&mut lock()).random = Some(seed);
    neon_pause_flag.store(1, Ordering::Relaxed);
}

/// The time in nanoseconds if a seed decides about turns. Programs should see no other then.
#[must_use]
pub fn time() -> Option<u64> {
    let mut guard = lock();
    let threads = threads(&mut guard);
    threads.random.map(|_| threads.time)
}

/// Lets another thread have its turn if one is ready.
pub fn pause() {
    let mut guard = lock();
    let threads = threads(&mut guard);
    if threads.random.is_none() {
        neon_pause_flag.store(0, Ordering::Relaxed);
    } else {
        threads.pass_time();
        if let Some(pauses) = threads.pauses.checked_sub(1) {
            threads.pauses = pauses;
            return;
        }
        threads.pauses = threads.random.as_mut().map_or(0, turn_length);
    }
    if !threads.ready.is_empty() {
        drop(give_up(guard, Activity::Ready));
    }
}

/// Starts a thread that is represented by an object and calls a function. Returns `None` if the
/// system does not provide one. The program does not wait for daemons at its end.
///
/// # Safety
///
/// `object` must be a managed object. The function must be compiled code that follows the rules
/// of the garbage collector.
#[must_use]
pub unsafe fn start(object: Object, is_daemon: bool, run: extern "C" fn()) -> Option<ThreadId> {
    let mut guard = lock();
    let threads = threads(&mut guard);
    let id = ThreadId(threads.last.0.checked_add(1)?);
    let address = object.as_ptr().expose_provenance();
    let thread = std::thread::Builder::new().stack_size(STACK_SIZE);
    // It waits for the lock first, and for its turn then.
    thread.spawn(move || run_thread(id, run)).ok()?;
    threads.last = id;
    let thread = Thread::new(Some(address), Activity::Ready, is_daemon);
    threads.all.insert(id, thread);
    neon_gc::suspend_new(id.0, object);
    threads.make_ready(id);
    Some(id)
}

fn run_thread(id: ThreadId, run: extern "C" fn()) {
    drop(wait_for_turn(lock(), id));
    run();
    let mut guard = lock();
    let threads = threads(&mut guard);
    neon_gc::forget_roots();
    threads.all.remove(&id);
    threads.wake(|threads, cause| match cause {
        Cause::Join(other) => other == id,
        Cause::Finish => !threads.must_wait(),
        _ => false,
    });
    threads.running = None;
    threads.give_turn();
}

/// Waits, and returns whether the thread was interrupted. That only counts once.
fn block(cause: Cause, limit: Option<u64>) -> bool {
    let mut guard = lock();
    let state = threads(&mut guard);
    let me = state.me();
    if !std::mem::take(&mut state.get(me).is_interrupted) {
        let now = state.now();
        let until = limit.map(|limit| now.saturating_add(limit));
        guard = give_up(guard, Activity::Blocked { cause, until });
        return std::mem::take(&mut threads(&mut guard).get(me).is_interrupted);
    }
    true
}

/// Waits for some nanoseconds. Returns whether the thread was interrupted.
#[must_use]
pub fn sleep(nanoseconds: u64) -> bool {
    block(Cause::Sleep, Some(nanoseconds))
}

/// Waits for the end of a thread, but at most for some nanoseconds. Returns whether the current
/// thread was interrupted.
#[must_use]
pub fn join(id: ThreadId, nanoseconds: Option<u64>) -> bool {
    threads(&mut lock()).is_alive(id) && block(Cause::Join(id), nanoseconds)
}

/// Interrupts a thread. If it sleeps or waits for another, it continues.
pub fn interrupt(id: ThreadId) {
    let mut guard = lock();
    let threads = threads(&mut guard);
    let Some(thread) = threads.all.get_mut(&id) else {
        return;
    };
    thread.is_interrupted = true;
    if let Activity::Blocked {
        cause: Cause::Sleep | Cause::Join(_) | Cause::Notification(_),
        ..
    } = thread.activity
    {
        threads.make_ready(id);
    }
}

/// Returns whether a thread was interrupted, and forgets it if asked to.
#[must_use]
pub fn is_interrupted(id: ThreadId, is_forgotten: bool) -> bool {
    let mut guard = lock();
    let Some(thread) = threads(&mut guard).all.get_mut(&id) else {
        return false;
    };
    let is_interrupted = thread.is_interrupted;
    thread.is_interrupted &= !is_forgotten;
    is_interrupted
}

/// Returns what a thread does.
#[must_use]
pub fn state(id: ThreadId) -> State {
    let mut guard = lock();
    let threads = threads(&mut guard);
    if !threads.is_alive(id) {
        return State::Ended;
    }
    match threads.get(id).activity {
        Activity::Running | Activity::Ready | Activity::Outside => State::Active,
        Activity::Blocked {
            cause: Cause::Lock(..),
            ..
        } => State::Blocked,
        Activity::Blocked { until, .. } => State::Waiting {
            has_limit: until.is_some(),
        },
    }
}

/// Returns the current thread and the object that represents it. The first thread has none.
#[must_use]
pub fn current() -> (ThreadId, Option<Object>) {
    let mut guard = lock();
    let threads = threads(&mut guard);
    let me = threads.me();
    let object = threads.get(me).object;
    let object = object.map(std::ptr::with_exposed_provenance_mut);
    (me, object.and_then(NonNull::new))
}

/// Does something that can take long and does not touch managed objects, while other threads
/// have their turns.
pub fn outside<T>(action: impl FnOnce() -> T) -> T {
    let mut guard = lock();
    let state = threads(&mut guard);
    // Tests must not depend on how long it takes.
    if state.all.len() == 1 || state.random.is_some() {
        drop(guard);
        return action();
    }
    let me = state.me();
    state.get(me).activity = Activity::Outside;
    neon_gc::suspend(me.0);
    state.running = None;
    state.give_turn();
    drop(guard);
    let result = action();
    let mut guard = lock();
    threads(&mut guard).make_ready(me);
    drop(wait_for_turn(guard, me));
    result
}

/// Ends the first thread, and waits for all others except daemons.
pub fn finish() {
    let mut guard = lock();
    let threads = threads(&mut guard);
    threads.get(MAIN).has_ended = true;
    threads.wake(|_, cause| cause == Cause::Join(MAIN));
    if threads.must_wait() {
        let (cause, until) = (Cause::Finish, None);
        drop(give_up(guard, Activity::Blocked { cause, until }));
    }
}

fn key(object: Object) -> Key {
    object.as_ptr().addr()
}

/// Enters the lock of an object `count` times, waiting until no other thread holds it.
fn lock_object(mut guard: Guard, key: Key, count: u32) -> Guard {
    let state = threads(&mut guard);
    let owner = state.me();
    match state.locks.get_mut(&key) {
        None => {
            state.locks.insert(key, Lock { owner, count });
        }
        Some(lock) if lock.owner == owner => lock.count += count,
        Some(_) => {
            // The one that gives it up passes it on to this thread.
            state.waiting_for_locks += 1;
            let (cause, until) = (Cause::Lock(key, count), None);
            return give_up(guard, Activity::Blocked { cause, until });
        }
    }
    guard
}

/// Waits until no other thread holds the lock of an object, and takes it. A thread can do this
/// several times.
pub fn enter(object: Object) {
    drop(lock_object(lock(), key(object), 1));
}

/// Gives up the lock of an object, if done as often as entering it. Returns `false` if the
/// current thread does not hold it.
#[must_use]
pub fn exit(object: Object) -> bool {
    let mut guard = lock();
    let threads = threads(&mut guard);
    let key = key(object);
    if !threads.holds(key) {
        return false;
    }
    let is_free = threads.locks.get_mut(&key).is_none_or(|lock| {
        lock.count -= 1;
        lock.count == 0
    });
    if is_free {
        threads.unlock(key);
    }
    true
}

/// How a thread stopped waiting for a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waited {
    /// There was a message, or the time is over.
    Done,
    /// Another thread interrupted it.
    Interrupted,
    /// It did not wait, because it does not hold the lock.
    NotOwner,
}

/// Gives up the lock of an object and waits for a message about it, but at most for some
/// nanoseconds. Then takes the lock again.
#[must_use]
pub fn wait(object: Object, nanoseconds: Option<u64>) -> Waited {
    let mut guard = lock();
    let state = threads(&mut guard);
    let (me, key) = (state.me(), key(object));
    if !state.holds(key) {
        return Waited::NotOwner;
    }
    if std::mem::take(&mut state.get(me).is_interrupted) {
        return Waited::Interrupted;
    }
    let count = state.locks.get(&key).map_or(1, |lock| lock.count);
    state.unlock(key);
    let now = state.now();
    let until = nanoseconds.map(|limit| now.saturating_add(limit));
    let cause = Cause::Notification(key);
    let guard = give_up(guard, Activity::Blocked { cause, until });
    let mut guard = lock_object(guard, key, count);
    if std::mem::take(&mut threads(&mut guard).get(me).is_interrupted) {
        Waited::Interrupted
    } else {
        Waited::Done
    }
}

/// Sends a message about an object to one of the threads that wait for it, or to all. Returns
/// `false` if the current thread does not hold the lock.
#[must_use]
pub fn notify(object: Object, is_for_all: bool) -> bool {
    let mut guard = lock();
    let threads = threads(&mut guard);
    let key = key(object);
    if !threads.holds(key) {
        return false;
    }
    while let Some(id) = threads.choose(|cause| cause == Cause::Notification(key)) {
        threads.make_ready(id);
        if !is_for_all {
            break;
        }
    }
    true
}

/// Returns whether the current thread holds the lock of an object.
#[must_use]
pub fn holds(object: Object) -> bool {
    threads(&mut lock()).holds(key(object))
}

/// Notes that the current thread initializes a class, given its number.
pub fn begin_class(class: u32) {
    let mut guard = lock();
    let threads = threads(&mut guard);
    let me = threads.me();
    threads.classes.insert(class, me);
}

/// Notes that the initialization of a class has ended.
pub fn end_class(class: u32, has_failed: bool) {
    let mut guard = lock();
    let threads = threads(&mut guard);
    threads.classes.remove(&class);
    if has_failed {
        threads.failed_classes.insert(class);
    }
    threads.wake(|_, cause| cause == Cause::Class(class));
}

/// Waits while another thread initializes a class. Returns `false` if that failed.
#[must_use]
pub fn wait_for_class(class: u32) -> bool {
    let mut guard = lock();
    let state = threads(&mut guard);
    let me = state.me();
    if state.classes.get(&class).is_some_and(|&other| other != me) {
        let (cause, until) = (Cause::Class(class), None);
        guard = give_up(guard, Activity::Blocked { cause, until });
    }
    !threads(&mut guard).failed_classes.contains(&class)
}
