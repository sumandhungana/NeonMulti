// Threads. The runtime decides whose turn it is. What belongs to a thread in Java and is not
// known to the runtime are the calls for stack traces. Each method here that gives up the
// turn puts them back afterwards.

class Thread implements Runnable {
    static final int MIN_PRIORITY = 1, NORM_PRIORITY = 5, MAX_PRIORITY = 10;

    enum State { NEW, RUNNABLE, BLOCKED, WAITING, TIMED_WAITING, TERMINATED }
    interface UncaughtExceptionHandler { void uncaughtException(Thread thread, Throwable exception); }

    // The object for the first thread, once a program asks for it.
    private static Thread $first;
    private static int $named;
    private static long $created;
    private static UncaughtExceptionHandler $handlerForAll;

    private final Runnable $action;
    private final long $identifier;
    private String $name;
    // The number of the thread in the runtime, or 0 before it starts.
    private int $number;
    private int $priority = NORM_PRIORITY;
    private boolean $isDaemon, $isVirtual;
    private UncaughtExceptionHandler $handler;
    // The values of variables that each thread has for itself.
    HashMap<ThreadLocal<?>, Object> $locals;

    public Thread() { this(null, "Thread-" + $named++); }
    public Thread(Runnable action) { this(action, "Thread-" + $named++); }
    public Thread(String name) { this(null, name); }
    public Thread(Runnable action, String name) {
        $action = action;
        $name = Objects.requireNonNull(name, "'name' cannot be null");
        $identifier = ++$created;
        // New threads are like the one that creates them.
        if ($first != null || thread_current() != null) {
            Thread creator = currentThread();
            $isDaemon = creator.$isDaemon;
            $priority = creator.$priority;
        }
    }
    // A virtual one. Here, those are threads of the system as well.
    Thread(Runnable action, String name, boolean isVirtual) {
        this(Objects.requireNonNull(action), name);
        $isVirtual = $isDaemon = isVirtual;
        if (isVirtual) $priority = NORM_PRIORITY;
    }

    interface Builder {
        Builder name(String name);
        Builder name(String prefix, long start);
        Thread unstarted(Runnable action);
        Thread start(Runnable action);
        ThreadFactory factory();
        interface OfVirtual extends Builder {
            OfVirtual name(String name);
            OfVirtual name(String prefix, long start);
        }
        interface OfPlatform extends Builder {
            OfPlatform name(String name);
            OfPlatform name(String prefix, long start);
            OfPlatform daemon(boolean isDaemon);
            default OfPlatform daemon() { return daemon(true); }
            OfPlatform priority(int priority);
        }
    }
    static Builder.OfVirtual ofVirtual() { return new $VirtualBuilder(); }
    static Builder.OfPlatform ofPlatform() { return new $PlatformBuilder(); }
    static Thread startVirtualThread(Runnable action) { return ofVirtual().start(action); }
    static String $newName() { return "Thread-" + $named++; }
    public final boolean isVirtual() { return $isVirtual; }

    // The first thread.
    private Thread(int number) {
        $action = null;
        $name = "main";
        $identifier = 1;
        $number = number;
    }

    private static native int thread_start(Thread thread, int isDaemon);
    private static native Thread thread_current();
    private static native void thread_pause();
    private static native int thread_sleep(long nanoseconds);
    private static native int thread_join(int number, long nanoseconds);
    private static native void thread_interrupt(int number);
    private static native int thread_interrupted(int number, int isForgotten);
    private static native int thread_state(int number);
    private static native void thread_finish();
    private static native void monitor_enter(Object object);
    private static native int monitor_exit(Object object);
    private static native int monitor_wait(Object object, long nanoseconds);
    private static native int monitor_notify(Object object, int isForAll);
    private static native int monitor_held(Object object);

    // What a new thread does. The compiler gives it to the runtime.
    static void $main() {
        // Each call takes at least 16 bytes of the native stack.
        $Trace.frames = new long[1 << 17];
        $Trace.depth = 0;
        Thread thread = currentThread();
        try {
            thread.run();
        } catch (Throwable e) {
            thread.$fail(e);
        }
    }
    // Lets other threads run. The compiler adds calls of this to loops.
    static void $pause() {
        long[] frames = $Trace.frames;
        int depth = $Trace.depth;
        thread_pause();
        $Trace.frames = frames;
        $Trace.depth = depth;
    }
    // What the first thread does at its end, perhaps because of an exception.
    static void $finish(Throwable exception) {
        if (exception != null) currentThread().$fail(exception);
        thread_finish();
        if (exception != null) System.exit(1);
    }
    private void $fail(Throwable exception) {
        UncaughtExceptionHandler handler = $handler != null ? $handler : $handlerForAll;
        if (handler == null) {
            $Trace.print_error("Exception in thread \"" + $name + "\" " + $Trace.text(exception) + $Trace.line_separator());
            return;
        }
        try {
            handler.uncaughtException(this, exception);
        } catch (Throwable e) {
            // Java ignores this as well.
        }
    }

    public void run() { if ($action != null) $action.run(); }
    public void start() {
        if ($number != 0) throw new IllegalThreadStateException();
        $number = thread_start(this, $isDaemon ? 1 : 0);
        if ($number == 0) throw new OutOfMemoryError("unable to create native thread: possibly out of memory or process/resource limits reached");
    }

    static Thread currentThread() {
        Thread thread = thread_current();
        if (thread != null) return thread;
        if ($first == null) $first = new Thread(1);
        return $first;
    }
    static void yield() { $pause(); }
    static void onSpinWait() { $pause(); }

    static void sleep(long milliseconds) throws InterruptedException { sleep(milliseconds, 0); }
    static void sleep(long milliseconds, int nanoseconds) throws InterruptedException {
        if (milliseconds < 0) throw new IllegalArgumentException("timeout value is negative");
        if (nanoseconds < 0 || nanoseconds > 999999) throw new IllegalArgumentException("nanosecond timeout value out of range");
        $sleep($nanoseconds(milliseconds) + nanoseconds);
    }
    static void $sleep(long nanoseconds) throws InterruptedException {
        long[] frames = $Trace.frames;
        int depth = $Trace.depth;
        int isInterrupted = thread_sleep(nanoseconds);
        $Trace.frames = frames;
        $Trace.depth = depth;
        if (isInterrupted != 0) throw new InterruptedException("sleep interrupted");
    }
    static long $nanoseconds(long milliseconds) { return Math.min(milliseconds, Long.MAX_VALUE / 2000000) * 1000000; }

    public final void join() throws InterruptedException { join(0); }
    public final void join(long milliseconds) throws InterruptedException {
        if (milliseconds < 0) throw new IllegalArgumentException("timeout value is negative");
        if ($number == 0) return;
        long[] frames = $Trace.frames;
        int depth = $Trace.depth;
        int isInterrupted = thread_join($number, milliseconds == 0 ? -1 : $nanoseconds(milliseconds));
        $Trace.frames = frames;
        $Trace.depth = depth;
        if (isInterrupted != 0) throw new InterruptedException();
    }

    // What `synchronized` does at its start and end.
    static void $enter(Object object) {
        Objects.requireNonNull(object);
        long[] frames = $Trace.frames;
        int depth = $Trace.depth;
        monitor_enter(object);
        $Trace.frames = frames;
        $Trace.depth = depth;
    }
    static void $exit(Object object) { monitor_exit(object); }
    static void $wait(Object object, long nanoseconds) throws InterruptedException {
        long[] frames = $Trace.frames;
        int depth = $Trace.depth;
        int result = monitor_wait(object, nanoseconds);
        $Trace.frames = frames;
        $Trace.depth = depth;
        if (result == 1) throw new InterruptedException();
        if (result == 2) throw new IllegalMonitorStateException("current thread is not owner");
    }
    static void $notify(Object object, int isForAll) {
        if (monitor_notify(object, isForAll) == 0) throw new IllegalMonitorStateException("current thread is not owner");
    }
    static boolean holdsLock(Object object) { return monitor_held(Objects.requireNonNull(object)) != 0; }

    public void interrupt() { thread_interrupt($number); }
    public boolean isInterrupted() { return thread_interrupted($number, 0) != 0; }
    static boolean interrupted() { return thread_interrupted(currentThread().$number, 1) != 0; }

    public final boolean isAlive() { return $number != 0 && thread_state($number) != 0; }
    public State getState() {
        if ($number == 0) return State.NEW;
        switch (thread_state($number)) {
            case 0: return State.TERMINATED;
            case 1: return State.RUNNABLE;
            case 2: return State.WAITING;
            case 3: return State.TIMED_WAITING;
            default: return State.BLOCKED;
        }
    }
    public final String getName() { return $name; }
    public final void setName(String name) { $name = Objects.requireNonNull(name, "name cannot be null"); }
    public long getId() { return $identifier; }
    public final long threadId() { return $identifier; }
    public final int getPriority() { return $priority; }
    // Turns do not depend on it, which Java permits.
    public final void setPriority(int priority) {
        if (priority < MIN_PRIORITY || priority > MAX_PRIORITY) throw new IllegalArgumentException();
        if (!$isVirtual) $priority = priority;
    }
    public final boolean isDaemon() { return $isDaemon; }
    public final void setDaemon(boolean isDaemon) {
        if ($isVirtual && !isDaemon) throw new IllegalArgumentException("'false' not legal for virtual threads");
        if (isAlive()) throw new IllegalThreadStateException();
        $isDaemon = isDaemon;
    }
    public UncaughtExceptionHandler getUncaughtExceptionHandler() { return $handler; }
    public void setUncaughtExceptionHandler(UncaughtExceptionHandler handler) { $handler = handler; }
    static UncaughtExceptionHandler getDefaultUncaughtExceptionHandler() { return $handlerForAll; }
    static void setDefaultUncaughtExceptionHandler(UncaughtExceptionHandler handler) { $handlerForAll = handler; }
    public String toString() {
        if ($isVirtual) return "VirtualThread[#" + $identifier + ($name.isEmpty() ? "" : "," + $name) + "]/runnable";
        return "Thread[#" + $identifier + "," + $name + "," + $priority + ",main]";
    }
}

class ThreadLocal<T> {
    public ThreadLocal() { }
    static <S> ThreadLocal<S> withInitial(Supplier<? extends S> create) {
        Objects.requireNonNull(create);
        return new ThreadLocal<S>() {
            protected S initialValue() { return create.get(); }
        };
    }
    protected T initialValue() { return null; }
    private static HashMap<ThreadLocal<?>, Object> $values() {
        Thread thread = Thread.currentThread();
        if (thread.$locals == null) thread.$locals = new HashMap<ThreadLocal<?>, Object>();
        return thread.$locals;
    }
    @SuppressWarnings("unchecked")
    public T get() {
        HashMap<ThreadLocal<?>, Object> values = $values();
        if (values.containsKey(this)) return (T) values.get(this);
        T value = initialValue();
        values.put(this, value);
        return value;
    }
    public void set(T value) { $values().put(this, value); }
    public void remove() { $values().remove(this); }
}

class IllegalThreadStateException extends IllegalArgumentException {
    public IllegalThreadStateException() { }
    public IllegalThreadStateException(String message) { super(message); }
}


abstract class $AnyBuilder implements Thread.Builder {
    String $prefix;
    // The number after the name, or -1.
    private long next = -1;
    void $name(String name, long start) {
        if (start < -1) throw new IllegalArgumentException("'start' is negative");
        $prefix = Objects.requireNonNull(name);
        next = start;
    }
    String $next() { return next < 0 ? $prefix : $prefix + next++; }
    public Thread start(Runnable action) {
        Thread thread = unstarted(action);
        thread.start();
        return thread;
    }
    public ThreadFactory factory() { return action -> unstarted(action); }
}
class $VirtualBuilder extends $AnyBuilder implements Thread.Builder.OfVirtual {
    public Thread.Builder.OfVirtual name(String name) {
        $name(name, -1);
        return this;
    }
    public Thread.Builder.OfVirtual name(String prefix, long start) {
        if (start < 0) throw new IllegalArgumentException("'start' is negative");
        $name(prefix, start);
        return this;
    }
    public Thread unstarted(Runnable action) { return new Thread(action, $prefix == null ? "" : $next(), true); }
}
class $PlatformBuilder extends $AnyBuilder implements Thread.Builder.OfPlatform {
    // 0 if it is like that of the creator.
    private int priority, daemon;
    public Thread.Builder.OfPlatform name(String name) {
        $name(name, -1);
        return this;
    }
    public Thread.Builder.OfPlatform name(String prefix, long start) {
        if (start < 0) throw new IllegalArgumentException("'start' is negative");
        $name(prefix, start);
        return this;
    }
    public Thread.Builder.OfPlatform daemon(boolean isDaemon) {
        daemon = isDaemon ? 1 : 2;
        return this;
    }
    public Thread.Builder.OfPlatform priority(int priority) {
        if (priority < Thread.MIN_PRIORITY || priority > Thread.MAX_PRIORITY) throw new IllegalArgumentException();
        this.priority = priority;
        return this;
    }
    public Thread unstarted(Runnable action) {
        Thread thread = new Thread(Objects.requireNonNull(action), $prefix == null ? Thread.$newName() : $next());
        if (daemon != 0) thread.setDaemon(daemon == 1);
        if (priority != 0) thread.setPriority(priority);
        return thread;
    }
}
