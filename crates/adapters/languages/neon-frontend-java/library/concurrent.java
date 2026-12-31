// The part of java.util.concurrent that NeonMulti provides. This is our own code. Other threads
// only run in loops and during calls that wait, so a method without either needs no lock to
// change several variables at once. That holds as long as threads take turns; see ADR 18.

// Must stay the first class. The compiler takes those from here on to be in java.util.concurrent.
interface Executor { void execute(Runnable task); }

interface ThreadFactory { Thread newThread(Runnable task); }

enum TimeUnit {
    NANOSECONDS(1L), MICROSECONDS(1000L), MILLISECONDS(1000000L), SECONDS(1000000000L),
    MINUTES(60000000000L), HOURS(3600000000000L), DAYS(86400000000000L);

    private final long scale;
    TimeUnit(long scale) { this.scale = scale; }
    public long convert(long duration, TimeUnit unit) {
        if (unit.scale <= scale) return duration / (scale / unit.scale);
        long ratio = unit.scale / scale;
        if (duration > Long.MAX_VALUE / ratio) return Long.MAX_VALUE;
        if (duration < Long.MIN_VALUE / ratio) return Long.MIN_VALUE;
        return duration * ratio;
    }
    public long toNanos(long duration) { return NANOSECONDS.convert(duration, this); }
    public long toMicros(long duration) { return MICROSECONDS.convert(duration, this); }
    public long toMillis(long duration) { return MILLISECONDS.convert(duration, this); }
    public long toSeconds(long duration) { return SECONDS.convert(duration, this); }
    public long toMinutes(long duration) { return MINUTES.convert(duration, this); }
    public long toHours(long duration) { return HOURS.convert(duration, this); }
    public long toDays(long duration) { return DAYS.convert(duration, this); }
    public void sleep(long duration) throws InterruptedException {
        if (duration > 0) Thread.$sleep(toNanos(duration));
    }
}

// Waits for a message about an object, whose lock the thread holds.
class $Waiting {
    // Returns how many nanoseconds are left. There is no message about 0 nanoseconds.
    static long nanoseconds(Object lock, long limit) throws InterruptedException {
        if (limit <= 0) return 0;
        long start = System.nanoTime();
        Thread.$wait(lock, limit);
        return limit - (System.nanoTime() - start);
    }
}

class ExecutionException extends Exception {
    public ExecutionException(Throwable cause) { super(cause); }
    public ExecutionException(String message, Throwable cause) { super(message, cause); }
}
class CompletionException extends RuntimeException {
    public CompletionException(Throwable cause) { super(cause); }
    public CompletionException(String message, Throwable cause) { super(message, cause); }
}
class TimeoutException extends Exception {
    public TimeoutException() { }
    public TimeoutException(String message) { super(message); }
}
class CancellationException extends IllegalStateException {
    public CancellationException() { }
    public CancellationException(String message) { super(message); }
}
class RejectedExecutionException extends RuntimeException {
    public RejectedExecutionException() { }
    public RejectedExecutionException(String message) { super(message); }
}
class BrokenBarrierException extends Exception {
    public BrokenBarrierException() { }
    public BrokenBarrierException(String message) { super(message); }
}

// Results of tasks

interface Future<V> {
    boolean cancel(boolean mayInterrupt);
    boolean isCancelled();
    boolean isDone();
    V get() throws InterruptedException, ExecutionException;
    V get(long limit, TimeUnit unit) throws InterruptedException, ExecutionException, TimeoutException;
}
interface RunnableFuture<V> extends Runnable, Future<V> { void run(); }

class FutureTask<V> implements RunnableFuture<V> {
    private static final int NEW = 0, DONE = 1, FAILED = 2, CANCELLED = 3;
    private final Callable<V> action;
    private int state;
    private V result;
    private Throwable problem;
    private Thread runner;

    public FutureTask(Callable<V> action) { this.action = Objects.requireNonNull(action); }
    public FutureTask(Runnable action, V result) { this(Executors.<V>callable(action, result)); }

    public void run() {
        if (state != NEW || runner != null) return;
        runner = Thread.currentThread();
        try {
            V value = action.call();
            $end(DONE, value, null);
        } catch (Throwable e) {
            $end(FAILED, null, e);
        }
    }
    // Runs without keeping the result, so that it can run again. Returns whether it can.
    boolean $runAgain() {
        if (state != NEW) return false;
        runner = Thread.currentThread();
        try {
            action.call();
            runner = null;
            return state == NEW;
        } catch (Throwable e) {
            $end(FAILED, null, e);
            return false;
        }
    }
    private synchronized boolean $end(int state, V result, Throwable problem) {
        if (this.state != NEW) return false;
        this.state = state;
        this.result = result;
        this.problem = problem;
        notifyAll();
        done();
        return true;
    }
    protected void done() { }
    public boolean cancel(boolean mayInterrupt) {
        if (!$end(CANCELLED, null, null)) return false;
        if (mayInterrupt && runner != null) runner.interrupt();
        return true;
    }
    public boolean isCancelled() { return state == CANCELLED; }
    public boolean isDone() { return state != NEW; }
    private V $report() throws ExecutionException {
        if (state == CANCELLED) throw new CancellationException();
        if (state == FAILED) throw new ExecutionException(problem);
        return result;
    }
    public synchronized V get() throws InterruptedException, ExecutionException {
        while (state == NEW) wait();
        return $report();
    }
    public synchronized V get(long limit, TimeUnit unit) throws InterruptedException, ExecutionException, TimeoutException {
        long left = unit.toNanos(limit);
        while (state == NEW) {
            if (left <= 0) throw new TimeoutException();
            left = $Waiting.nanoseconds(this, left);
        }
        return $report();
    }
}

// Executors

interface ExecutorService extends Executor, AutoCloseable {
    void shutdown();
    List<Runnable> shutdownNow();
    boolean isShutdown();
    boolean isTerminated();
    boolean awaitTermination(long limit, TimeUnit unit) throws InterruptedException;
    <T> Future<T> submit(Callable<T> task);
    <T> Future<T> submit(Runnable task, T result);
    Future<?> submit(Runnable task);
    <T> List<Future<T>> invokeAll(Collection<? extends Callable<T>> tasks) throws InterruptedException;
    <T> T invokeAny(Collection<? extends Callable<T>> tasks) throws InterruptedException, ExecutionException;
    default void close() {
        boolean isInterrupted = false;
        shutdown();
        while (!isTerminated()) {
            try {
                awaitTermination(1, TimeUnit.DAYS);
            } catch (InterruptedException e) {
                if (!isInterrupted) shutdownNow();
                isInterrupted = true;
            }
        }
        if (isInterrupted) Thread.currentThread().interrupt();
    }
}

abstract class AbstractExecutorService implements ExecutorService {
    public <T> Future<T> submit(Callable<T> task) {
        FutureTask<T> future = new FutureTask<T>(task);
        execute(future);
        return future;
    }
    public <T> Future<T> submit(Runnable task, T result) {
        FutureTask<T> future = new FutureTask<T>(task, result);
        execute(future);
        return future;
    }
    public Future<?> submit(Runnable task) { return this.<Object>submit(task, (Object) null); }
    public <T> List<Future<T>> invokeAll(Collection<? extends Callable<T>> tasks) throws InterruptedException {
        List<Future<T>> futures = new ArrayList<Future<T>>();
        for (Callable<T> task : tasks) futures.add(this.<T>submit(task));
        for (Future<T> future : futures) {
            try {
                future.get();
            } catch (ExecutionException | CancellationException e) {
                // The caller finds out from the future.
            }
        }
        return futures;
    }
    public <T> T invokeAny(Collection<? extends Callable<T>> tasks) throws InterruptedException, ExecutionException {
        if (tasks.isEmpty()) throw new IllegalArgumentException();
        LinkedBlockingQueue<Future<T>> ended = new LinkedBlockingQueue<Future<T>>();
        List<Future<T>> futures = new ArrayList<Future<T>>();
        for (Callable<T> task : tasks) {
            FutureTask<T> future = new FutureTask<T>(task) {
                protected void done() { ended.add(this); }
            };
            futures.add(future);
            execute(future);
        }
        ExecutionException problem = null;
        try {
            for (int i = 0; i < futures.size(); i++) {
                try {
                    return ended.take().get();
                } catch (ExecutionException e) {
                    problem = e;
                }
            }
            throw problem;
        } finally {
            for (Future<T> future : futures) future.cancel(true);
        }
    }
}

interface RejectedExecutionHandler { void rejectedExecution(Runnable task, ThreadPoolExecutor executor); }

class ThreadPoolExecutor extends AbstractExecutorService {
    static class AbortPolicy implements RejectedExecutionHandler {
        public AbortPolicy() { }
        public void rejectedExecution(Runnable task, ThreadPoolExecutor executor) {
            throw new RejectedExecutionException("Task " + task + " rejected from " + executor);
        }
    }
    static class CallerRunsPolicy implements RejectedExecutionHandler {
        public CallerRunsPolicy() { }
        public void rejectedExecution(Runnable task, ThreadPoolExecutor executor) { if (!executor.isShutdown()) task.run(); }
    }
    static class DiscardPolicy implements RejectedExecutionHandler {
        public DiscardPolicy() { }
        public void rejectedExecution(Runnable task, ThreadPoolExecutor executor) { }
    }

    private class Worker implements Runnable {
        Runnable first;
        Thread thread;
        boolean isBusy;
        Worker(Runnable first) { this.first = first; }
        public void run() { $work(this); }
    }

    private final int core, most;
    private final long patience;
    private final BlockingQueue<Runnable> queue;
    private final ThreadFactory factory;
    private final RejectedExecutionHandler handler;
    private final List<Worker> workers = new ArrayList<Worker>();
    private final Object lock = new Object();
    private boolean isShutdown, isStopped;
    private long completed;

    public ThreadPoolExecutor(int core, int most, long patience, TimeUnit unit, BlockingQueue<Runnable> queue) {
        this(core, most, patience, unit, queue, Executors.defaultThreadFactory(), new AbortPolicy());
    }
    public ThreadPoolExecutor(int core, int most, long patience, TimeUnit unit, BlockingQueue<Runnable> queue, ThreadFactory factory) {
        this(core, most, patience, unit, queue, factory, new AbortPolicy());
    }
    public ThreadPoolExecutor(int core, int most, long patience, TimeUnit unit, BlockingQueue<Runnable> queue, RejectedExecutionHandler handler) {
        this(core, most, patience, unit, queue, Executors.defaultThreadFactory(), handler);
    }
    public ThreadPoolExecutor(int core, int most, long patience, TimeUnit unit, BlockingQueue<Runnable> queue, ThreadFactory factory, RejectedExecutionHandler handler) {
        if (core < 0 || most <= 0 || most < core || patience < 0) throw new IllegalArgumentException();
        this.core = core;
        this.most = most;
        this.patience = unit.toNanos(patience);
        this.queue = Objects.requireNonNull(queue);
        this.factory = Objects.requireNonNull(factory);
        this.handler = Objects.requireNonNull(handler);
    }

    public void execute(Runnable task) {
        Objects.requireNonNull(task);
        synchronized (lock) {
            if (!isShutdown) {
                if (workers.size() < core) {
                    $add(task);
                    return;
                }
                if (queue.offer(task)) {
                    if (workers.isEmpty()) $add(null);
                    return;
                }
                if (workers.size() < most) {
                    $add(task);
                    return;
                }
            }
        }
        handler.rejectedExecution(task, this);
    }
    // Makes sure that there is a thread for a task that is in the queue already.
    void $prepare() {
        synchronized (lock) {
            if (workers.size() < Math.max(core, 1)) $add(null);
        }
    }
    private void $add(Runnable first) {
        Worker worker = new Worker(first);
        worker.thread = factory.newThread(worker);
        workers.add(worker);
        worker.thread.start();
    }
    private void $work(Worker worker) {
        boolean hasFailed = true;
        try {
            Runnable task = worker.first;
            worker.first = null;
            while (task != null || (task = $next()) != null) {
                worker.isBusy = true;
                // Only stopping the executor interrupts tasks.
                if (!isStopped) Thread.interrupted();
                beforeExecute(worker.thread, task);
                Throwable problem = null;
                try {
                    task.run();
                } catch (Throwable e) {
                    problem = e;
                    throw e;
                } finally {
                    completed++;
                    worker.isBusy = false;
                    afterExecute(task, problem);
                }
                task = null;
            }
            hasFailed = false;
        } finally {
            synchronized (lock) {
                workers.remove(worker);
                if (hasFailed && !isStopped && (!isShutdown || !queue.isEmpty())) $add(null);
                if (isShutdown && queue.isEmpty()) $wakeIdle();
                $checkEnd();
            }
        }
    }
    // The next task, or null if the thread is not needed any more.
    private Runnable $next() {
        while (true) {
            if (isStopped || isShutdown && queue.isEmpty()) return null;
            try {
                if (workers.size() <= core) return queue.take();
                Runnable task = queue.poll(patience, TimeUnit.NANOSECONDS);
                if (task != null || workers.size() > 1 || queue.isEmpty()) return task;
            } catch (InterruptedException e) {
                // The executor may have been shut down.
            }
        }
    }
    // Threads that wait for tasks find out that there are none any more.
    private void $wakeIdle() { for (Worker worker : workers) if (!worker.isBusy) worker.thread.interrupt(); }
    private void $checkEnd() {
        if (isTerminated()) {
            terminated();
            lock.notifyAll();
        }
    }
    protected void beforeExecute(Thread thread, Runnable task) { }
    protected void afterExecute(Runnable task, Throwable problem) { }
    protected void terminated() { }
    // What to do with tasks for later.
    void $onShutdown() { }

    public void shutdown() {
        synchronized (lock) {
            if (isShutdown) return;
            isShutdown = true;
            $onShutdown();
            $wakeIdle();
            $checkEnd();
        }
    }
    public List<Runnable> shutdownNow() {
        List<Runnable> tasks = new ArrayList<Runnable>();
        synchronized (lock) {
            isShutdown = true;
            isStopped = true;
            queue.drainTo(tasks);
            for (Worker worker : workers) worker.thread.interrupt();
            $checkEnd();
        }
        return tasks;
    }
    public boolean isShutdown() { return isShutdown; }
    public boolean isTerminated() { return isShutdown && workers.isEmpty() && queue.isEmpty(); }
    public boolean awaitTermination(long limit, TimeUnit unit) throws InterruptedException {
        long left = unit.toNanos(limit);
        synchronized (lock) {
            while (!isTerminated()) {
                if (left <= 0) return false;
                left = $Waiting.nanoseconds(lock, left);
            }
        }
        return true;
    }
    public BlockingQueue<Runnable> getQueue() { return queue; }
    public int getPoolSize() { return workers.size(); }
    public int getCorePoolSize() { return core; }
    public int getMaximumPoolSize() { return most; }
    public int getActiveCount() {
        int count = 0;
        synchronized (lock) {
            for (Worker worker : workers) if (worker.isBusy) count++;
        }
        return count;
    }
    public long getCompletedTaskCount() { return completed; }
    public String toString() {
        String state = !isShutdown ? "Running" : isTerminated() ? "Terminated" : "Shutting down";
        return super.toString() + "[" + state + ", pool size = " + workers.size() + ", active threads = " + getActiveCount()
            + ", queued tasks = " + queue.size() + ", completed tasks = " + completed + "]";
    }
}

class Executors {
    private static int $pools;

    static ExecutorService newFixedThreadPool(int count) { return newFixedThreadPool(count, defaultThreadFactory()); }
    static ExecutorService newFixedThreadPool(int count, ThreadFactory factory) {
        return new ThreadPoolExecutor(count, count, 0, TimeUnit.SECONDS, new LinkedBlockingQueue<Runnable>(), factory);
    }
    static ExecutorService newSingleThreadExecutor() { return newFixedThreadPool(1); }
    static ExecutorService newSingleThreadExecutor(ThreadFactory factory) { return newFixedThreadPool(1, factory); }
    static ExecutorService newCachedThreadPool() { return newCachedThreadPool(defaultThreadFactory()); }
    static ExecutorService newCachedThreadPool(ThreadFactory factory) {
        return new ThreadPoolExecutor(0, Integer.MAX_VALUE, 60, TimeUnit.SECONDS, new SynchronousQueue<Runnable>(), factory);
    }
    static ExecutorService newWorkStealingPool() { return new ForkJoinPool(); }
    static ExecutorService newWorkStealingPool(int count) { return new ForkJoinPool(count); }
    static ScheduledExecutorService newScheduledThreadPool(int count) { return new ScheduledThreadPoolExecutor(count); }
    static ScheduledExecutorService newScheduledThreadPool(int count, ThreadFactory factory) { return new ScheduledThreadPoolExecutor(count, factory); }
    static ScheduledExecutorService newSingleThreadScheduledExecutor() { return new ScheduledThreadPoolExecutor(1); }
    static ScheduledExecutorService newSingleThreadScheduledExecutor(ThreadFactory factory) { return new ScheduledThreadPoolExecutor(1, factory); }

    static ExecutorService newVirtualThreadPerTaskExecutor() { return new $TaskExecutor(Thread.ofVirtual().factory()); }
    static ExecutorService newThreadPerTaskExecutor(ThreadFactory factory) { return new $TaskExecutor(factory); }

    static ThreadFactory defaultThreadFactory() {
        String prefix = "pool-" + ++$pools + "-thread-";
        int[] count = new int[1];
        return task -> {
            Thread thread = new Thread(task, prefix + ++count[0]);
            thread.setDaemon(false);
            thread.setPriority(Thread.NORM_PRIORITY);
            return thread;
        };
    }
    static <T> Callable<T> callable(Runnable task, T result) {
        Objects.requireNonNull(task);
        return () -> {
            task.run();
            return result;
        };
    }
    static Callable<Object> callable(Runnable task) { return Executors.<Object>callable(task, null); }
}

// Starts a thread for each task.
class $TaskExecutor extends AbstractExecutorService {
    private final ThreadFactory factory;
    private final Set<Thread> threads = new HashSet<Thread>();
    private boolean isShutdown;

    $TaskExecutor(ThreadFactory factory) { this.factory = Objects.requireNonNull(factory); }
    public void execute(Runnable task) {
        Objects.requireNonNull(task);
        Thread thread = factory.newThread(() -> {
            try {
                task.run();
            } finally {
                end(Thread.currentThread());
            }
        });
        if (thread == null) throw new RejectedExecutionException();
        synchronized (this) {
            if (isShutdown) throw new RejectedExecutionException();
            threads.add(thread);
        }
        thread.start();
    }
    private synchronized void end(Thread thread) {
        threads.remove(thread);
        notifyAll();
    }
    public synchronized void shutdown() {
        isShutdown = true;
        notifyAll();
    }
    public synchronized List<Runnable> shutdownNow() {
        shutdown();
        for (Thread thread : threads) thread.interrupt();
        return new ArrayList<Runnable>();
    }
    public synchronized boolean isShutdown() { return isShutdown; }
    public synchronized boolean isTerminated() { return isShutdown && threads.isEmpty(); }
    public synchronized boolean awaitTermination(long limit, TimeUnit unit) throws InterruptedException {
        long end = System.nanoTime() + unit.toNanos(limit);
        while (!isTerminated()) {
            long left = end - System.nanoTime();
            if (left <= 0) return false;
            wait(left / 1000000 + 1);
        }
        return true;
    }
}

interface Delayed extends Comparable<Delayed> { long getDelay(TimeUnit unit); }
interface ScheduledFuture<V> extends Delayed, Future<V> { }
interface ScheduledExecutorService extends ExecutorService {
    ScheduledFuture<?> schedule(Runnable task, long delay, TimeUnit unit);
    <V> ScheduledFuture<V> schedule(Callable<V> task, long delay, TimeUnit unit);
    ScheduledFuture<?> scheduleAtFixedRate(Runnable task, long delay, long period, TimeUnit unit);
    ScheduledFuture<?> scheduleWithFixedDelay(Runnable task, long delay, long pause, TimeUnit unit);
}

class ScheduledThreadPoolExecutor extends ThreadPoolExecutor implements ScheduledExecutorService {
    private static long $created;

    private class Task<V> extends FutureTask<V> implements ScheduledFuture<V> {
        private long time;
        // Between starts if positive, or from the end to the next start if negative.
        private final long period;
        private final long number = $created++;
        Task(Callable<V> action, long delay, long period) {
            super(action);
            time = System.nanoTime() + Math.max(delay, 0);
            this.period = period;
        }
        public long getDelay(TimeUnit unit) { return unit.convert(time - System.nanoTime(), TimeUnit.NANOSECONDS); }
        public int compareTo(Delayed other) {
            if (other instanceof Task<?> task) {
                int order = Long.compare(time, task.time);
                return order != 0 ? order : Long.compare(number, task.number);
            }
            return Long.compare(getDelay(TimeUnit.NANOSECONDS), other.getDelay(TimeUnit.NANOSECONDS));
        }
        public void run() {
            if (period == 0) {
                super.run();
            } else if ($runAgain() && !isShutdown()) {
                time = period > 0 ? time + period : System.nanoTime() - period;
                getQueue().add(this);
                $prepare();
            }
        }
        public boolean cancel(boolean mayInterrupt) {
            boolean isCancelled = super.cancel(mayInterrupt);
            if (isCancelled) getQueue().remove(this);
            return isCancelled;
        }
    }

    public ScheduledThreadPoolExecutor(int count) { this(count, Executors.defaultThreadFactory()); }
    public ScheduledThreadPoolExecutor(int count, ThreadFactory factory) {
        super(count, Integer.MAX_VALUE, 10, TimeUnit.MILLISECONDS, new $LaterQueue(), factory);
    }
    private <V> Task<V> $schedule(Task<V> task) {
        if (isShutdown()) throw new RejectedExecutionException("Task " + task + " rejected from " + this);
        getQueue().add(task);
        $prepare();
        return task;
    }
    public ScheduledFuture<?> schedule(Runnable task, long delay, TimeUnit unit) {
        return $schedule(new Task<Object>(Executors.callable(task), unit.toNanos(delay), 0));
    }
    public <V> ScheduledFuture<V> schedule(Callable<V> task, long delay, TimeUnit unit) {
        return $schedule(new Task<V>(Objects.requireNonNull(task), unit.toNanos(delay), 0));
    }
    public ScheduledFuture<?> scheduleAtFixedRate(Runnable task, long delay, long period, TimeUnit unit) {
        if (period <= 0) throw new IllegalArgumentException();
        return $schedule(new Task<Object>(Executors.callable(task), unit.toNanos(delay), unit.toNanos(period)));
    }
    public ScheduledFuture<?> scheduleWithFixedDelay(Runnable task, long delay, long pause, TimeUnit unit) {
        if (pause <= 0) throw new IllegalArgumentException();
        return $schedule(new Task<Object>(Executors.callable(task), unit.toNanos(delay), -unit.toNanos(pause)));
    }
    public void execute(Runnable task) { schedule(task, 0, TimeUnit.NANOSECONDS); }
    public <T> Future<T> submit(Callable<T> task) { return this.<T>schedule(task, 0, TimeUnit.NANOSECONDS); }
    public Future<?> submit(Runnable task) { return schedule(task, 0, TimeUnit.NANOSECONDS); }
    void $onShutdown() {
        // Tasks that run once still do.
        for (Runnable task : new ArrayList<Runnable>(getQueue())) {
            if (task instanceof Task<?> t && t.period != 0) t.cancel(false);
        }
    }
}

// Fork and join. A thread that needs the result of a task which nobody has begun runs it itself.

abstract class ForkJoinTask<V> implements Future<V>, Runnable {
    private boolean isStarted, isDone;
    private Throwable problem;

    abstract void $compute();
    abstract V getRawResult();
    public void run() {
        if (isStarted) return;
        isStarted = true;
        try {
            $compute();
        } catch (Throwable e) {
            problem = e;
        }
        synchronized (this) {
            isDone = true;
            notifyAll();
        }
    }
    public final ForkJoinTask<V> fork() {
        ForkJoinPool.commonPool().execute((Runnable) this);
        return this;
    }
    private void $wait() {
        run();
        boolean isInterrupted = false;
        synchronized (this) {
            while (!isDone) {
                try {
                    wait();
                } catch (InterruptedException e) {
                    isInterrupted = true;
                }
            }
        }
        if (isInterrupted) Thread.currentThread().interrupt();
    }
    public final V join() {
        $wait();
        if (problem instanceof RuntimeException e) throw e;
        if (problem instanceof Error e) throw e;
        return getRawResult();
    }
    public final V invoke() { return join(); }
    public final V get() throws InterruptedException, ExecutionException {
        $wait();
        if (problem instanceof CancellationException e) throw e;
        if (problem != null) throw new ExecutionException(problem);
        return getRawResult();
    }
    public final V get(long limit, TimeUnit unit) throws InterruptedException, ExecutionException, TimeoutException { return get(); }
    public boolean cancel(boolean mayInterrupt) {
        if (isStarted) return isCancelled();
        isStarted = true;
        isDone = true;
        problem = new CancellationException();
        return true;
    }
    public final boolean isDone() { return isDone; }
    public final boolean isCancelled() { return problem instanceof CancellationException; }
    public final boolean isCompletedNormally() { return isDone && problem == null; }
    static void invokeAll(ForkJoinTask<?> first, ForkJoinTask<?> second) {
        second.fork();
        first.join();
        second.join();
    }
    static void invokeAll(ForkJoinTask<?>... tasks) {
        for (int i = 1; i < tasks.length; i++) tasks[i].fork();
        for (ForkJoinTask<?> task : tasks) task.join();
    }
    static <T extends ForkJoinTask<?>> Collection<T> invokeAll(Collection<T> tasks) {
        for (T task : tasks) task.fork();
        for (T task : tasks) task.join();
        return tasks;
    }
}
abstract class RecursiveTask<V> extends ForkJoinTask<V> {
    private V $result;
    protected abstract V compute();
    void $compute() { $result = compute(); }
    public final V getRawResult() { return $result; }
}
abstract class RecursiveAction extends ForkJoinTask<Void> {
    protected abstract void compute();
    void $compute() { compute(); }
    public final Void getRawResult() { return null; }
}

class ForkJoinPool extends AbstractExecutorService {
    private static ForkJoinPool $common;
    private static int $pools;
    private final int count;
    private final ThreadPoolExecutor pool;

    public ForkJoinPool() { this(Runtime.getRuntime().availableProcessors()); }
    public ForkJoinPool(int count) { this(count, "ForkJoinPool-" + ++$pools + "-worker-"); }
    private ForkJoinPool(int count, String prefix) {
        if (count <= 0) throw new IllegalArgumentException();
        this.count = count;
        int[] threads = new int[1];
        // The program does not wait for these threads.
        pool = new ThreadPoolExecutor(count, count, 60, TimeUnit.SECONDS, new LinkedBlockingQueue<Runnable>(), task -> {
            Thread thread = new Thread(task, prefix + ++threads[0]);
            thread.setDaemon(true);
            return thread;
        });
    }
    static ForkJoinPool commonPool() {
        if ($common == null) $common = new ForkJoinPool(getCommonPoolParallelism(), "ForkJoinPool.commonPool-worker-");
        return $common;
    }
    static int getCommonPoolParallelism() { return Math.max(1, Runtime.getRuntime().availableProcessors() - 1); }
    public int getParallelism() { return count; }
    public void execute(Runnable task) { pool.execute(task); }
    public <T> T invoke(ForkJoinTask<T> task) {
        pool.execute(task);
        return task.join();
    }
    public <T> ForkJoinTask<T> submit(ForkJoinTask<T> task) {
        pool.execute(task);
        return task;
    }
    public void shutdown() { if (this != $common) pool.shutdown(); }
    public List<Runnable> shutdownNow() { return this != $common ? pool.shutdownNow() : new ArrayList<Runnable>(); }
    public boolean isShutdown() { return pool.isShutdown(); }
    public boolean isTerminated() { return pool.isTerminated(); }
    public boolean awaitTermination(long limit, TimeUnit unit) throws InterruptedException { return pool.awaitTermination(limit, unit); }
    public void close() { if (this != $common) super.close(); }
}

interface CompletionStage<T> { CompletableFuture<T> toCompletableFuture(); }

class CompletableFuture<T> implements Future<T>, CompletionStage<T> {
    private T result;
    private Throwable problem;
    private boolean isDone;
    // What to do at the end, last one first as in Java.
    private $Action actions;

    private static class $Action {
        final Runnable action;
        final $Action next;
        $Action(Runnable action, $Action next) {
            this.action = action;
            this.next = next;
        }
    }

    public CompletableFuture() { }

    private boolean $end(T result, Throwable problem) {
        $Action action;
        synchronized (this) {
            if (isDone) return false;
            this.result = result;
            this.problem = problem;
            isDone = true;
            action = actions;
            actions = null;
            notifyAll();
        }
        for (; action != null; action = action.next) action.action.run();
        return true;
    }
    // What stages that depend on one with this problem get.
    private static Throwable $passedOn(Throwable e) { return e instanceof CompletionException ? e : new CompletionException(e); }

    // Does something at the end of this stage, or now if that has happened.
    private void $then(Executor executor, Runnable action) {
        Runnable all = executor == null ? action : () -> executor.execute(action);
        if (isDone) all.run(); else actions = new $Action(all, actions);
    }
    private static Executor $pool() { return ForkJoinPool.commonPool(); }

    static <U> CompletableFuture<U> supplyAsync(Supplier<U> create) { return CompletableFuture.<U>supplyAsync(create, $pool()); }
    static <U> CompletableFuture<U> supplyAsync(Supplier<U> create, Executor executor) {
        Objects.requireNonNull(create);
        CompletableFuture<U> future = new CompletableFuture<U>();
        executor.execute(() -> {
            try {
                future.$end(create.get(), null);
            } catch (Throwable e) {
                future.$end(null, $passedOn(e));
            }
        });
        return future;
    }
    static CompletableFuture<Void> runAsync(Runnable task) { return runAsync(task, $pool()); }
    static CompletableFuture<Void> runAsync(Runnable task, Executor executor) {
        Objects.requireNonNull(task);
        return CompletableFuture.<Void>supplyAsync(() -> {
            task.run();
            return null;
        }, executor);
    }
    static <U> CompletableFuture<U> completedFuture(U value) {
        CompletableFuture<U> future = new CompletableFuture<U>();
        future.$end(value, null);
        return future;
    }
    static <U> CompletableFuture<U> failedFuture(Throwable problem) {
        CompletableFuture<U> future = new CompletableFuture<U>();
        future.$end(null, Objects.requireNonNull(problem));
        return future;
    }

    public boolean complete(T value) { return $end(value, null); }
    public boolean completeExceptionally(Throwable problem) { return $end(null, Objects.requireNonNull(problem)); }
    public boolean cancel(boolean mayInterrupt) { return $end(null, new CancellationException()) || isCancelled(); }
    public boolean isDone() { return isDone; }
    public boolean isCancelled() { return problem instanceof CancellationException; }
    public boolean isCompletedExceptionally() { return problem != null; }
    public CompletableFuture<T> toCompletableFuture() { return this; }

    public T getNow(T other) { return isDone ? $joined() : other; }
    private T $joined() {
        if (problem instanceof CancellationException e) throw e;
        if (problem instanceof CompletionException e) throw e;
        if (problem != null) throw new CompletionException(problem);
        return result;
    }
    private T $reported() throws ExecutionException {
        if (problem instanceof CancellationException e) throw e;
        Throwable cause = problem instanceof CompletionException && problem.getCause() != null ? problem.getCause() : problem;
        if (cause != null) throw new ExecutionException(cause);
        return result;
    }
    public T join() {
        boolean isInterrupted = false;
        synchronized (this) {
            while (!isDone) {
                try {
                    wait();
                } catch (InterruptedException e) {
                    isInterrupted = true;
                }
            }
        }
        if (isInterrupted) Thread.currentThread().interrupt();
        return $joined();
    }
    public synchronized T get() throws InterruptedException, ExecutionException {
        while (!isDone) wait();
        return $reported();
    }
    public synchronized T get(long limit, TimeUnit unit) throws InterruptedException, ExecutionException, TimeoutException {
        long left = unit.toNanos(limit);
        while (!isDone) {
            if (left <= 0) throw new TimeoutException();
            left = $Waiting.nanoseconds(this, left);
        }
        return $reported();
    }

    // The next stage if this one has a result. `change` can end it itself.
    private <U> CompletableFuture<U> $next(Executor executor, BiConsumer<T, CompletableFuture<U>> change) {
        CompletableFuture<U> next = new CompletableFuture<U>();
        $then(problem == null ? executor : null, () -> {
            if (problem != null) {
                next.$end(null, $passedOn(problem));
                return;
            }
            try {
                change.accept(result, next);
            } catch (Throwable e) {
                next.$end(null, $passedOn(e));
            }
        });
        return next;
    }
    // The next stage in any case.
    private <U> CompletableFuture<U> $always(Executor executor, BiFunction<? super T, Throwable, ? extends U> change) {
        Objects.requireNonNull(change);
        CompletableFuture<U> next = new CompletableFuture<U>();
        $then(executor, () -> {
            try {
                next.$end(change.apply(result, problem), null);
            } catch (Throwable e) {
                next.$end(null, $passedOn(e));
            }
        });
        return next;
    }

    public <U> CompletableFuture<U> thenApply(Function<? super T, ? extends U> change) { return this.<U>$apply(null, change); }
    public <U> CompletableFuture<U> thenApplyAsync(Function<? super T, ? extends U> change) { return this.<U>$apply($pool(), change); }
    public <U> CompletableFuture<U> thenApplyAsync(Function<? super T, ? extends U> change, Executor executor) { return this.<U>$apply(executor, change); }
    private <U> CompletableFuture<U> $apply(Executor executor, Function<? super T, ? extends U> change) {
        Objects.requireNonNull(change);
        return this.<U>$next(executor, (value, next) -> next.$end(change.apply(value), null));
    }
    public CompletableFuture<Void> thenAccept(Consumer<? super T> action) { return $accept(null, action); }
    public CompletableFuture<Void> thenAcceptAsync(Consumer<? super T> action) { return $accept($pool(), action); }
    public CompletableFuture<Void> thenAcceptAsync(Consumer<? super T> action, Executor executor) { return $accept(executor, action); }
    private CompletableFuture<Void> $accept(Executor executor, Consumer<? super T> action) {
        Objects.requireNonNull(action);
        return this.<Void>$next(executor, (value, next) -> {
            action.accept(value);
            next.$end(null, null);
        });
    }
    public CompletableFuture<Void> thenRun(Runnable action) { return $accept(null, value -> action.run()); }
    public CompletableFuture<Void> thenRunAsync(Runnable action) { return $accept($pool(), value -> action.run()); }
    public CompletableFuture<Void> thenRunAsync(Runnable action, Executor executor) { return $accept(executor, value -> action.run()); }
    public <U> CompletableFuture<U> thenCompose(Function<? super T, ? extends CompletionStage<U>> change) { return this.<U>$compose(null, change); }
    public <U> CompletableFuture<U> thenComposeAsync(Function<? super T, ? extends CompletionStage<U>> change) { return this.<U>$compose($pool(), change); }
    private <U> CompletableFuture<U> $compose(Executor executor, Function<? super T, ? extends CompletionStage<U>> change) {
        Objects.requireNonNull(change);
        return this.<U>$next(executor, (value, next) -> {
            CompletableFuture<U> inner = change.apply(value).toCompletableFuture();
            inner.$then(null, () -> next.$end(inner.result, inner.problem == null ? null : $passedOn(inner.problem)));
        });
    }
    public <U, V> CompletableFuture<V> thenCombine(CompletionStage<? extends U> other, BiFunction<? super T, ? super U, ? extends V> join) {
        Objects.requireNonNull(join);
        CompletableFuture<U> second = (CompletableFuture<U>) (Object) other.toCompletableFuture();
        return this.<V>$next(null, (value, next) -> second.$then(null, () -> {
            if (second.problem != null) {
                next.$end(null, $passedOn(second.problem));
                return;
            }
            try {
                next.$end(join.apply(value, second.result), null);
            } catch (Throwable e) {
                next.$end(null, $passedOn(e));
            }
        }));
    }
    public <U> CompletableFuture<Void> thenAcceptBoth(CompletionStage<? extends U> other, BiConsumer<? super T, ? super U> action) {
        return this.<U, Void>thenCombine(other, (a, b) -> {
            action.accept(a, b);
            return null;
        });
    }
    public <U> CompletableFuture<U> applyToEither(CompletionStage<? extends T> other, Function<? super T, U> change) {
        CompletableFuture<T> first = new CompletableFuture<T>();
        CompletableFuture<T> second = (CompletableFuture<T>) (Object) other.toCompletableFuture();
        $then(null, () -> first.$end(result, problem));
        second.$then(null, () -> first.$end(second.result, second.problem));
        return first.<U>thenApply(change);
    }
    public CompletableFuture<Void> acceptEither(CompletionStage<? extends T> other, Consumer<? super T> action) {
        return this.<Void>applyToEither(other, value -> {
            action.accept(value);
            return null;
        });
    }
    public <U> CompletableFuture<U> handle(BiFunction<? super T, Throwable, ? extends U> change) { return this.<U>$always(null, change); }
    public <U> CompletableFuture<U> handleAsync(BiFunction<? super T, Throwable, ? extends U> change) { return this.<U>$always($pool(), change); }
    public CompletableFuture<T> exceptionally(Function<Throwable, ? extends T> change) {
        Objects.requireNonNull(change);
        return this.<T>$always(null, (value, e) -> e == null ? value : change.apply(e));
    }
    public CompletableFuture<T> whenComplete(BiConsumer<? super T, ? super Throwable> action) {
        Objects.requireNonNull(action);
        CompletableFuture<T> next = new CompletableFuture<T>();
        $then(null, () -> {
            Throwable e = problem == null ? null : $passedOn(problem);
            try {
                action.accept(result, problem);
            } catch (Throwable other) {
                if (e == null) e = $passedOn(other);
            }
            next.$end(result, e);
        });
        return next;
    }
    public CompletableFuture<T> orTimeout(long limit, TimeUnit unit) {
        $later(limit, unit, () -> completeExceptionally(new TimeoutException()));
        return this;
    }
    public CompletableFuture<T> completeOnTimeout(T value, long limit, TimeUnit unit) {
        $later(limit, unit, () -> complete(value));
        return this;
    }
    private void $later(long limit, TimeUnit unit, Runnable action) {
        Thread thread = new Thread(() -> {
            try {
                get(limit, unit);
            } catch (TimeoutException e) {
                action.run();
            } catch (InterruptedException | ExecutionException | CancellationException e) {
                // It has ended.
            }
        }, "CompletableFutureDelayScheduler");
        thread.setDaemon(true);
        thread.start();
    }

    static CompletableFuture<Void> allOf(CompletableFuture<?>... futures) {
        CompletableFuture<Void> all = new CompletableFuture<Void>();
        int[] left = {futures.length};
        Throwable[] problem = new Throwable[1];
        if (futures.length == 0) all.$end(null, null);
        for (CompletableFuture<?> future : futures) {
            future.$then(null, () -> {
                if (problem[0] == null) problem[0] = future.problem;
                if (--left[0] == 0) all.$end(null, problem[0] == null ? null : $passedOn(problem[0]));
            });
        }
        return all;
    }
    static CompletableFuture<Object> anyOf(CompletableFuture<?>... futures) {
        CompletableFuture<Object> any = new CompletableFuture<Object>();
        for (CompletableFuture<?> future : futures) {
            future.$then(null, () -> any.$end(future.result, future.problem == null ? null : $passedOn(future.problem)));
        }
        return any;
    }
}

// Waiting for others

class CountDownLatch {
    private long count;
    public CountDownLatch(int count) {
        if (count < 0) throw new IllegalArgumentException("count < 0");
        this.count = count;
    }
    public synchronized void countDown() { if (count > 0 && --count == 0) notifyAll(); }
    public long getCount() { return count; }
    public synchronized void await() throws InterruptedException { while (count > 0) wait(); }
    public synchronized boolean await(long limit, TimeUnit unit) throws InterruptedException {
        long left = unit.toNanos(limit);
        while (count > 0) {
            if (left <= 0) return false;
            left = $Waiting.nanoseconds(this, left);
        }
        return true;
    }
}

class CyclicBarrier {
    private final int parties;
    private final Runnable action;
    private int missing;
    // Changes each time that all have arrived.
    private boolean[] isBroken = new boolean[1];

    public CyclicBarrier(int parties) { this(parties, null); }
    public CyclicBarrier(int parties, Runnable action) {
        if (parties <= 0) throw new IllegalArgumentException();
        this.parties = parties;
        this.action = action;
        missing = parties;
    }
    private void $next() {
        missing = parties;
        isBroken = new boolean[1];
        notifyAll();
    }
    private void $break() {
        isBroken[0] = true;
        missing = parties;
        notifyAll();
    }
    public int await() throws InterruptedException, BrokenBarrierException {
        try {
            return $await(Long.MAX_VALUE);
        } catch (TimeoutException e) {
            throw new Error(e);
        }
    }
    public int await(long limit, TimeUnit unit) throws InterruptedException, BrokenBarrierException, TimeoutException { return $await(unit.toNanos(limit)); }
    private synchronized int $await(long left) throws InterruptedException, BrokenBarrierException, TimeoutException {
        boolean[] isBroken = this.isBroken;
        if (isBroken[0]) throw new BrokenBarrierException();
        if (Thread.interrupted()) {
            $break();
            throw new InterruptedException();
        }
        int index = --missing;
        if (index == 0) {
            boolean hasRun = false;
            try {
                if (action != null) action.run();
                hasRun = true;
            } finally {
                if (hasRun) $next(); else $break();
            }
            return 0;
        }
        while (true) {
            try {
                left = $Waiting.nanoseconds(this, left);
            } catch (InterruptedException e) {
                if (isBroken == this.isBroken && !isBroken[0]) {
                    $break();
                    throw e;
                }
                Thread.currentThread().interrupt();
            }
            if (isBroken[0]) throw new BrokenBarrierException();
            if (isBroken != this.isBroken) return index;
            if (left <= 0) {
                $break();
                throw new TimeoutException();
            }
        }
    }
    public synchronized void reset() {
        if (missing < parties) $break();
        $next();
    }
    public boolean isBroken() { return isBroken[0]; }
    public int getParties() { return parties; }
    public int getNumberWaiting() { return parties - missing; }
}

class Semaphore {
    private int permits;
    public Semaphore(int permits) { this.permits = permits; }
    public Semaphore(int permits, boolean isFair) { this.permits = permits; }
    public void acquire() throws InterruptedException { acquire(1); }
    public synchronized void acquire(int count) throws InterruptedException {
        if (count < 0) throw new IllegalArgumentException();
        if (Thread.interrupted()) throw new InterruptedException();
        while (permits < count) wait();
        permits -= count;
    }
    public void acquireUninterruptibly() {
        boolean isInterrupted = false;
        while (true) {
            try {
                acquire(1);
                break;
            } catch (InterruptedException e) {
                isInterrupted = true;
            }
        }
        if (isInterrupted) Thread.currentThread().interrupt();
    }
    public boolean tryAcquire() { return tryAcquire(1); }
    public boolean tryAcquire(int count) {
        if (count < 0) throw new IllegalArgumentException();
        if (permits < count) return false;
        permits -= count;
        return true;
    }
    public boolean tryAcquire(long limit, TimeUnit unit) throws InterruptedException { return tryAcquire(1, limit, unit); }
    public synchronized boolean tryAcquire(int count, long limit, TimeUnit unit) throws InterruptedException {
        long left = unit.toNanos(limit);
        while (permits < count) {
            if (left <= 0) return false;
            left = $Waiting.nanoseconds(this, left);
        }
        permits -= count;
        return true;
    }
    public void release() { release(1); }
    public synchronized void release(int count) {
        if (count < 0) throw new IllegalArgumentException();
        permits += count;
        notifyAll();
    }
    public int availablePermits() { return permits; }
    public int drainPermits() {
        int drained = permits;
        permits = 0;
        return drained;
    }
}

// java.util.concurrent.locks

interface Condition {
    void await() throws InterruptedException;
    boolean await(long limit, TimeUnit unit) throws InterruptedException;
    long awaitNanos(long limit) throws InterruptedException;
    void awaitUninterruptibly();
    void signal();
    void signalAll();
}
interface Lock {
    void lock();
    void lockInterruptibly() throws InterruptedException;
    boolean tryLock();
    boolean tryLock(long limit, TimeUnit unit) throws InterruptedException;
    void unlock();
    Condition newCondition();
}
interface ReadWriteLock {
    Lock readLock();
    Lock writeLock();
}

// A lock that is taken if `$take` permits it.
abstract class $AnyLock implements Lock {
    // The object that threads wait for.
    abstract Object $monitor();
    abstract boolean $take();
    abstract boolean $isMine();
    // Gives the lock up completely, and returns how often it has to be taken again.
    abstract int $leave();

    public boolean tryLock() { return $take(); }
    public void lock() {
        if ($take()) return;
        boolean isInterrupted = false;
        synchronized ($monitor()) {
            while (!$take()) {
                try {
                    $monitor().wait();
                } catch (InterruptedException e) {
                    isInterrupted = true;
                }
            }
        }
        if (isInterrupted) Thread.currentThread().interrupt();
    }
    public void lockInterruptibly() throws InterruptedException {
        if (Thread.interrupted()) throw new InterruptedException();
        synchronized ($monitor()) {
            while (!$take()) $monitor().wait();
        }
    }
    public boolean tryLock(long limit, TimeUnit unit) throws InterruptedException {
        if (Thread.interrupted()) throw new InterruptedException();
        long left = unit.toNanos(limit);
        synchronized ($monitor()) {
            while (!$take()) {
                if (left <= 0) return false;
                left = $Waiting.nanoseconds($monitor(), left);
            }
        }
        return true;
    }
    void $wake() {
        synchronized ($monitor()) {
            $monitor().notifyAll();
        }
    }
    public Condition newCondition() { return new $Condition(this); }
}

class $Condition implements Condition {
    private static class Waiter { boolean isSignalled; }
    private final $AnyLock lock;
    private final LinkedList<Waiter> waiters = new LinkedList<Waiter>();
    $Condition($AnyLock lock) { this.lock = lock; }

    // Returns how many nanoseconds are left.
    private long $await(long left, boolean mayInterrupt) throws InterruptedException {
        if (mayInterrupt && Thread.interrupted()) throw new InterruptedException();
        Waiter waiter = new Waiter();
        waiters.add(waiter);
        int count = lock.$leave();
        InterruptedException problem = null;
        boolean isInterrupted = false;
        synchronized (waiter) {
            while (!waiter.isSignalled && left > 0) {
                try {
                    left = $Waiting.nanoseconds(waiter, left);
                } catch (InterruptedException e) {
                    isInterrupted = true;
                    if (mayInterrupt) {
                        problem = e;
                        break;
                    }
                }
            }
        }
        waiters.remove(waiter);
        for (; count > 0; count--) lock.lock();
        // A signal that came first counts.
        if (problem != null && !waiter.isSignalled) throw problem;
        if (isInterrupted) Thread.currentThread().interrupt();
        return waiter.isSignalled ? Math.max(left, 1) : 0;
    }
    public void await() throws InterruptedException { $await(Long.MAX_VALUE, true); }
    public boolean await(long limit, TimeUnit unit) throws InterruptedException { return $await(unit.toNanos(limit), true) > 0; }
    public long awaitNanos(long limit) throws InterruptedException { return $await(limit, true); }
    public void awaitUninterruptibly() {
        try {
            $await(Long.MAX_VALUE, false);
        } catch (InterruptedException e) {
            throw new Error(e);
        }
    }
    private void $signal(boolean isForAll) {
        if (!lock.$isMine()) throw new IllegalMonitorStateException();
        while (!waiters.isEmpty()) {
            Waiter waiter = waiters.removeFirst();
            synchronized (waiter) {
                waiter.isSignalled = true;
                waiter.notify();
            }
            if (!isForAll) break;
        }
    }
    public void signal() { $signal(false); }
    public void signalAll() { $signal(true); }
}

class ReentrantLock extends $AnyLock {
    private final Object monitor = new Object();
    private Thread owner;
    private int count;
    private final boolean isFair;

    public ReentrantLock() { this(false); }
    public ReentrantLock(boolean isFair) { this.isFair = isFair; }
    Object $monitor() { return monitor; }
    boolean $isMine() { return owner == Thread.currentThread(); }
    boolean $take() {
        Thread thread = Thread.currentThread();
        if (owner != null && owner != thread) return false;
        owner = thread;
        count++;
        return true;
    }
    int $leave() {
        if (!$isMine()) throw new IllegalMonitorStateException();
        int left = count;
        count = 0;
        owner = null;
        $wake();
        return left;
    }
    public void unlock() {
        if (!$isMine()) throw new IllegalMonitorStateException();
        if (--count == 0) {
            owner = null;
            $wake();
        }
    }
    public boolean isLocked() { return owner != null; }
    public boolean isHeldByCurrentThread() { return $isMine(); }
    public int getHoldCount() { return $isMine() ? count : 0; }
    public final boolean isFair() { return isFair; }
    public String toString() { return super.toString() + (owner == null ? "[Unlocked]" : "[Locked by thread " + owner.getName() + "]"); }
}

class ReentrantReadWriteLock implements ReadWriteLock {
    private final Object monitor = new Object();
    private Thread writer;
    private int writes, reads;
    private final ReadLock readLock = new ReadLock(this);
    private final WriteLock writeLock = new WriteLock(this);

    public ReentrantReadWriteLock() { }
    public ReentrantReadWriteLock(boolean isFair) { }
    public ReadLock readLock() { return readLock; }
    public WriteLock writeLock() { return writeLock; }
    public int getReadLockCount() { return reads; }
    public boolean isWriteLocked() { return writer != null; }
    public boolean isWriteLockedByCurrentThread() { return writer == Thread.currentThread(); }

    static class ReadLock extends $AnyLock {
        private final ReentrantReadWriteLock lock;
        ReadLock(ReentrantReadWriteLock lock) { this.lock = lock; }
        Object $monitor() { return lock.monitor; }
        boolean $isMine() { return false; }
        boolean $take() {
            if (lock.writer != null && lock.writer != Thread.currentThread()) return false;
            lock.reads++;
            return true;
        }
        int $leave() { throw new UnsupportedOperationException(); }
        public void unlock() {
            if (lock.reads == 0) throw new IllegalMonitorStateException("attempt to unlock read lock, not locked by current thread");
            if (--lock.reads == 0) $wake();
        }
        public Condition newCondition() { throw new UnsupportedOperationException(); }
    }
    static class WriteLock extends $AnyLock {
        private final ReentrantReadWriteLock lock;
        WriteLock(ReentrantReadWriteLock lock) { this.lock = lock; }
        Object $monitor() { return lock.monitor; }
        boolean $isMine() { return lock.writer == Thread.currentThread(); }
        boolean $take() {
            Thread thread = Thread.currentThread();
            if (lock.writer != thread && (lock.writer != null || lock.reads > 0)) return false;
            lock.writer = thread;
            lock.writes++;
            return true;
        }
        int $leave() {
            if (!$isMine()) throw new IllegalMonitorStateException();
            int left = lock.writes;
            lock.writes = 0;
            lock.writer = null;
            $wake();
            return left;
        }
        public void unlock() {
            if (!$isMine()) throw new IllegalMonitorStateException();
            if (--lock.writes == 0) {
                lock.writer = null;
                $wake();
            }
        }
        public boolean isHeldByCurrentThread() { return $isMine(); }
        public int getHoldCount() { return $isMine() ? lock.writes : 0; }
    }
}

// java.util.concurrent.atomic. A function that decides about a value can take long, so the
// value may have changed in the meantime, and the function runs again.

class AtomicBoolean {
    private volatile boolean value;
    public AtomicBoolean() { }
    public AtomicBoolean(boolean value) { this.value = value; }
    public final boolean get() { return value; }
    public final void set(boolean value) { this.value = value; }
    public final void lazySet(boolean value) { this.value = value; }
    public final boolean getAndSet(boolean value) {
        boolean previous = this.value;
        this.value = value;
        return previous;
    }
    public final boolean compareAndSet(boolean expected, boolean value) {
        if (this.value != expected) return false;
        this.value = value;
        return true;
    }
    public String toString() { return "" + value; }
}

class AtomicReference<V> {
    private volatile V value;
    public AtomicReference() { }
    public AtomicReference(V value) { this.value = value; }
    public final V get() { return value; }
    public final void set(V value) { this.value = value; }
    public final void lazySet(V value) { this.value = value; }
    public final V getAndSet(V value) {
        V previous = this.value;
        this.value = value;
        return previous;
    }
    public final boolean compareAndSet(V expected, V value) {
        if (this.value != expected) return false;
        this.value = value;
        return true;
    }
    public final V getAndUpdate(UnaryOperator<V> change) {
        while (true) {
            V previous = value;
            if (compareAndSet(previous, change.apply(previous))) return previous;
        }
    }
    public final V updateAndGet(UnaryOperator<V> change) {
        while (true) {
            V previous = value, next = change.apply(previous);
            if (compareAndSet(previous, next)) return next;
        }
    }
    public final V getAndAccumulate(V other, BinaryOperator<V> join) { return getAndUpdate(value -> join.apply(value, other)); }
    public final V accumulateAndGet(V other, BinaryOperator<V> join) { return updateAndGet(value -> join.apply(value, other)); }
    public String toString() { return "" + value; }
}

class AtomicInteger extends Number {
    private volatile int value;
    public AtomicInteger() { }
    public AtomicInteger(int value) { this.value = value; }
    public final int get() { return value; }
    public final void set(int value) { this.value = value; }
    public final void lazySet(int value) { this.value = value; }
    public final int getAndSet(int value) {
        int previous = this.value;
        this.value = value;
        return previous;
    }
    public final boolean compareAndSet(int expected, int value) {
        if (this.value != expected) return false;
        this.value = value;
        return true;
    }
    public final int getAndIncrement() { return value++; }
    public final int getAndDecrement() { return value--; }
    public final int getAndAdd(int other) { return (value += other) - other; }
    public final int incrementAndGet() { return ++value; }
    public final int decrementAndGet() { return --value; }
    public final int addAndGet(int other) { return value += other; }
    public final int getAndUpdate(IntUnaryOperator change) {
        while (true) {
            int previous = value;
            if (compareAndSet(previous, change.applyAsInt(previous))) return previous;
        }
    }
    public final int updateAndGet(IntUnaryOperator change) {
        while (true) {
            int previous = value, next = change.applyAsInt(previous);
            if (compareAndSet(previous, next)) return next;
        }
    }
    public final int getAndAccumulate(int other, IntBinaryOperator join) { return getAndUpdate(value -> join.applyAsInt(value, other)); }
    public final int accumulateAndGet(int other, IntBinaryOperator join) { return updateAndGet(value -> join.applyAsInt(value, other)); }
    public int intValue() { return (int) value; }
    public long longValue() { return value; }
    public float floatValue() { return value; }
    public double doubleValue() { return value; }
    public String toString() { return "" + value; }
}

class AtomicIntegerArray {
    private final int[] values;
    public AtomicIntegerArray(int length) { values = new int[length]; }
    public AtomicIntegerArray(int[] values) { this.values = values.clone(); }
    public final int length() { return values.length; }
    public final int get(int i) { return values[i]; }
    public final void set(int i, int value) { values[i] = value; }
    public final int getAndSet(int i, int value) {
        int previous = values[i];
        values[i] = value;
        return previous;
    }
    public final boolean compareAndSet(int i, int expected, int value) {
        if (values[i] != expected) return false;
        values[i] = value;
        return true;
    }
    public final int getAndIncrement(int i) { return values[i]++; }
    public final int getAndDecrement(int i) { return values[i]--; }
    public final int getAndAdd(int i, int other) { return (values[i] += other) - other; }
    public final int incrementAndGet(int i) { return ++values[i]; }
    public final int decrementAndGet(int i) { return --values[i]; }
    public final int addAndGet(int i, int other) { return values[i] += other; }
    public String toString() { return Arrays.toString(values); }
}

class AtomicLong extends Number {
    private volatile long value;
    public AtomicLong() { }
    public AtomicLong(long value) { this.value = value; }
    public final long get() { return value; }
    public final void set(long value) { this.value = value; }
    public final void lazySet(long value) { this.value = value; }
    public final long getAndSet(long value) {
        long previous = this.value;
        this.value = value;
        return previous;
    }
    public final boolean compareAndSet(long expected, long value) {
        if (this.value != expected) return false;
        this.value = value;
        return true;
    }
    public final long getAndIncrement() { return value++; }
    public final long getAndDecrement() { return value--; }
    public final long getAndAdd(long other) { return (value += other) - other; }
    public final long incrementAndGet() { return ++value; }
    public final long decrementAndGet() { return --value; }
    public final long addAndGet(long other) { return value += other; }
    public final long getAndUpdate(LongUnaryOperator change) {
        while (true) {
            long previous = value;
            if (compareAndSet(previous, change.applyAsLong(previous))) return previous;
        }
    }
    public final long updateAndGet(LongUnaryOperator change) {
        while (true) {
            long previous = value, next = change.applyAsLong(previous);
            if (compareAndSet(previous, next)) return next;
        }
    }
    public final long getAndAccumulate(long other, LongBinaryOperator join) { return getAndUpdate(value -> join.applyAsLong(value, other)); }
    public final long accumulateAndGet(long other, LongBinaryOperator join) { return updateAndGet(value -> join.applyAsLong(value, other)); }
    public int intValue() { return (int) value; }
    public long longValue() { return value; }
    public float floatValue() { return value; }
    public double doubleValue() { return value; }
    public String toString() { return "" + value; }
}

class AtomicLongArray {
    private final long[] values;
    public AtomicLongArray(int length) { values = new long[length]; }
    public AtomicLongArray(long[] values) { this.values = values.clone(); }
    public final int length() { return values.length; }
    public final long get(int i) { return values[i]; }
    public final void set(int i, long value) { values[i] = value; }
    public final long getAndSet(int i, long value) {
        long previous = values[i];
        values[i] = value;
        return previous;
    }
    public final boolean compareAndSet(int i, long expected, long value) {
        if (values[i] != expected) return false;
        values[i] = value;
        return true;
    }
    public final long getAndIncrement(int i) { return values[i]++; }
    public final long getAndDecrement(int i) { return values[i]--; }
    public final long getAndAdd(int i, long other) { return (values[i] += other) - other; }
    public final long incrementAndGet(int i) { return ++values[i]; }
    public final long decrementAndGet(int i) { return --values[i]; }
    public final long addAndGet(int i, long other) { return values[i] += other; }
    public String toString() { return Arrays.toString(values); }
}

class LongAdder extends Number {
    private long sum;
    public LongAdder() { }
    public void add(long value) { sum += value; }
    public void increment() { sum++; }
    public void decrement() { sum--; }
    public long sum() { return sum; }
    public void reset() { sum = 0; }
    public long sumThenReset() {
        long previous = sum;
        sum = 0;
        return previous;
    }
    public int intValue() { return (int) sum; }
    public long longValue() { return sum; }
    public float floatValue() { return sum; }
    public double doubleValue() { return sum; }
    public String toString() { return "" + sum; }
}

// Collections

interface BlockingQueue<E> extends Queue<E> {
    void put(E element) throws InterruptedException;
    E take() throws InterruptedException;
    boolean offer(E element, long limit, TimeUnit unit) throws InterruptedException;
    E poll(long limit, TimeUnit unit) throws InterruptedException;
    int remainingCapacity();
    int drainTo(Collection<? super E> target);
    int drainTo(Collection<? super E> target, int most);
}

// Iterates over the elements at the time of its creation.
class $Snapshot<E> implements Iterator<E> {
    private final Object[] elements;
    private final Collection<E> source;
    private int next;
    $Snapshot(Object[] elements, Collection<E> source) {
        this.elements = elements;
        this.source = source;
    }
    public boolean hasNext() { return next < elements.length; }
    @SuppressWarnings("unchecked")
    public E next() {
        if (next == elements.length) throw new NoSuchElementException();
        return (E) elements[next++];
    }
    public void remove() {
        if (next == 0) throw new IllegalStateException();
        source.remove(elements[next - 1]);
    }
}

// A queue that threads share.
abstract class $SharedQueue<E> extends AbstractCollection<E> implements Queue<E> {
    final Queue<E> $items;
    final int $capacity;
    $SharedQueue(Queue<E> items, int capacity) {
        if (capacity <= 0) throw new IllegalArgumentException();
        $items = items;
        $capacity = capacity;
    }
    public synchronized boolean offer(E element) {
        Objects.requireNonNull(element);
        if ($items.size() >= $capacity) return false;
        $items.add(element);
        notifyAll();
        return true;
    }
    public boolean add(E element) {
        if (offer(element)) return true;
        throw new IllegalStateException("Queue full");
    }
    public synchronized E poll() {
        if ($items.isEmpty()) return null;
        E element = $items.remove();
        notifyAll();
        return element;
    }
    public synchronized E peek() { return $items.peek(); }
    public E remove() {
        E element = poll();
        if (element == null) throw new NoSuchElementException();
        return element;
    }
    public E element() {
        E element = peek();
        if (element == null) throw new NoSuchElementException();
        return element;
    }
    public synchronized boolean remove(Object element) {
        boolean isChanged = $items.remove(element);
        if (isChanged) notifyAll();
        return isChanged;
    }
    public synchronized boolean contains(Object element) { return $items.contains(element); }
    public synchronized void clear() {
        $items.clear();
        notifyAll();
    }
    public int size() { return $items.size(); }
    public synchronized Object[] toArray() { return $items.toArray(); }
    public Iterator<E> iterator() { return new $Snapshot<E>(toArray(), this); }
}
abstract class $BlockingQueue<E> extends $SharedQueue<E> implements BlockingQueue<E> {
    $BlockingQueue(Queue<E> items, int capacity) { super(items, capacity); }
    public synchronized void put(E element) throws InterruptedException {
        Objects.requireNonNull(element);
        if (Thread.interrupted()) throw new InterruptedException();
        while (!offer(element)) wait();
    }
    public synchronized E take() throws InterruptedException {
        if (Thread.interrupted()) throw new InterruptedException();
        while (true) {
            E element = poll();
            if (element != null) return element;
            wait();
        }
    }
    public synchronized boolean offer(E element, long limit, TimeUnit unit) throws InterruptedException {
        long left = unit.toNanos(limit);
        while (!offer(element)) {
            if (left <= 0) return false;
            left = $Waiting.nanoseconds(this, left);
        }
        return true;
    }
    public synchronized E poll(long limit, TimeUnit unit) throws InterruptedException {
        if (Thread.interrupted()) throw new InterruptedException();
        long left = unit.toNanos(limit);
        while (true) {
            E element = poll();
            if (element != null || left <= 0) return element;
            left = $Waiting.nanoseconds(this, left);
        }
    }
    public int remainingCapacity() { return $capacity == Integer.MAX_VALUE ? $capacity : $capacity - size(); }
    public int drainTo(Collection<? super E> target) { return drainTo(target, Integer.MAX_VALUE); }
    public synchronized int drainTo(Collection<? super E> target, int most) {
        if (target == this) throw new IllegalArgumentException();
        int count = 0;
        for (; count < most && !$items.isEmpty(); count++) target.add($items.remove());
        notifyAll();
        return count;
    }
}
class LinkedBlockingQueue<E> extends $BlockingQueue<E> {
    public LinkedBlockingQueue() { this(Integer.MAX_VALUE); }
    public LinkedBlockingQueue(int capacity) { super(new LinkedList<E>(), capacity); }
    public LinkedBlockingQueue(Collection<? extends E> other) {
        this();
        addAll(other);
    }
}
class ArrayBlockingQueue<E> extends $BlockingQueue<E> {
    public ArrayBlockingQueue(int capacity) { super(new ArrayDeque<E>(), capacity); }
    public ArrayBlockingQueue(int capacity, boolean isFair) { this(capacity); }
}
class PriorityBlockingQueue<E> extends $BlockingQueue<E> {
    public PriorityBlockingQueue() { super(new PriorityQueue<E>(), Integer.MAX_VALUE); }
    public PriorityBlockingQueue(int capacity) { this(); }
    public PriorityBlockingQueue(int capacity, Comparator<? super E> order) { super(new PriorityQueue<E>(order), Integer.MAX_VALUE); }
    public PriorityBlockingQueue(Collection<? extends E> other) {
        this();
        addAll(other);
    }
}
// Passes elements on to threads that wait for them, without keeping any.
class SynchronousQueue<E> extends $BlockingQueue<E> {
    private int waiting;
    public SynchronousQueue() { super(new LinkedList<E>(), Integer.MAX_VALUE); }
    public SynchronousQueue(boolean isFair) { this(); }
    public synchronized boolean offer(E element) { return waiting > $items.size() && super.offer(element); }
    public synchronized void put(E element) throws InterruptedException {
        while (!offer(element)) wait();
    }
    public synchronized E take() throws InterruptedException {
        waiting++;
        notifyAll();
        try {
            return super.take();
        } finally {
            waiting--;
        }
    }
    public synchronized E poll(long limit, TimeUnit unit) throws InterruptedException {
        waiting++;
        notifyAll();
        try {
            return super.poll(limit, unit);
        } finally {
            waiting--;
        }
    }
    public int size() { return 0; }
    public boolean isEmpty() { return true; }
    public E peek() { return null; }
    public int remainingCapacity() { return 0; }
}
// Tasks for later. The first one is only available at its time.
class $LaterQueue extends $BlockingQueue<Runnable> {
    $LaterQueue() { super(new PriorityQueue<Runnable>(), Integer.MAX_VALUE); }
    private long $delay() {
        Runnable first = $items.peek();
        return first == null ? Long.MAX_VALUE : ((Delayed) (Object) first).getDelay(TimeUnit.NANOSECONDS);
    }
    public synchronized Runnable poll() { return $delay() > 0 ? null : super.poll(); }
    public Runnable take() throws InterruptedException { return poll(Long.MAX_VALUE, TimeUnit.NANOSECONDS); }
    public synchronized Runnable poll(long limit, TimeUnit unit) throws InterruptedException {
        long left = unit.toNanos(limit);
        while (true) {
            Runnable task = poll();
            if (task != null || left <= 0) return task;
            long delay = $delay(), next = $Waiting.nanoseconds(this, Math.min(left, delay));
            if (left != Long.MAX_VALUE) left -= Math.min(left, delay) - next;
        }
    }
}
class ConcurrentLinkedQueue<E> extends $SharedQueue<E> {
    public ConcurrentLinkedQueue() { super(new ArrayDeque<E>(), Integer.MAX_VALUE); }
    public ConcurrentLinkedQueue(Collection<? extends E> other) {
        this();
        addAll(other);
    }
}
class ConcurrentLinkedDeque<E> extends $SharedQueue<E> implements Deque<E> {
    private final ArrayDeque<E> items;
    public ConcurrentLinkedDeque() { this(new ArrayDeque<E>()); }
    private ConcurrentLinkedDeque(ArrayDeque<E> items) {
        super(items, Integer.MAX_VALUE);
        this.items = items;
    }
    public synchronized void addFirst(E element) { items.addFirst(element); }
    public synchronized void addLast(E element) { items.addLast(element); }
    public synchronized boolean offerFirst(E element) { return items.offerFirst(element); }
    public synchronized boolean offerLast(E element) { return items.offerLast(element); }
    public synchronized E removeFirst() { return items.removeFirst(); }
    public synchronized E removeLast() { return items.removeLast(); }
    public synchronized E pollFirst() { return items.pollFirst(); }
    public synchronized E pollLast() { return items.pollLast(); }
    public synchronized E getFirst() { return items.getFirst(); }
    public synchronized E getLast() { return items.getLast(); }
    public synchronized E peekFirst() { return items.peekFirst(); }
    public synchronized E peekLast() { return items.peekLast(); }
    public synchronized boolean removeFirstOccurrence(Object element) { return items.removeFirstOccurrence(element); }
    public synchronized boolean removeLastOccurrence(Object element) { return items.removeLastOccurrence(element); }
    public void push(E element) { addFirst(element); }
    public E pop() { return removeFirst(); }
    public synchronized Iterator<E> descendingIterator() {
        List<E> elements = new ArrayList<E>(items);
        Collections.reverse(elements);
        return new $Snapshot<E>(elements.toArray(), this);
    }
}

class CopyOnWriteArrayList<E> extends AbstractList<E> {
    private volatile Object[] elements;
    public CopyOnWriteArrayList() { elements = new Object[0]; }
    public CopyOnWriteArrayList(Collection<? extends E> other) { elements = other.toArray(); }
    public CopyOnWriteArrayList(E[] other) { elements = Arrays.asList(other).toArray(); }
    public int size() { return elements.length; }
    @SuppressWarnings("unchecked")
    public E get(int index) {
        Object[] elements = this.elements;
        if (index < 0 || index >= elements.length) throw new ArrayIndexOutOfBoundsException("Index " + index + " out of bounds for length " + elements.length);
        return (E) elements[index];
    }
    public synchronized E set(int index, E element) {
        E previous = get(index);
        Object[] changed = Arrays.<Object>copyOf(elements, elements.length);
        changed[index] = element;
        elements = changed;
        return previous;
    }
    public synchronized void add(int index, E element) {
        int size = elements.length;
        if (index < 0 || index > size) throw new IndexOutOfBoundsException("Index: " + index + ", Size: " + size);
        Object[] changed = new Object[size + 1];
        System.arraycopy(elements, 0, changed, 0, index);
        System.arraycopy(elements, index, changed, index + 1, size - index);
        changed[index] = element;
        elements = changed;
    }
    public synchronized boolean add(E element) {
        add(elements.length, element);
        return true;
    }
    public synchronized E remove(int index) {
        E previous = get(index);
        Object[] changed = new Object[elements.length - 1];
        System.arraycopy(elements, 0, changed, 0, index);
        System.arraycopy(elements, index + 1, changed, index, changed.length - index);
        elements = changed;
        return previous;
    }
    public synchronized boolean remove(Object element) {
        int index = indexOf(element);
        if (index < 0) return false;
        remove(index);
        return true;
    }
    public synchronized boolean addIfAbsent(E element) { return !contains(element) && add(element); }
    public synchronized boolean addAll(Collection<? extends E> other) {
        boolean isChanged = false;
        for (Object e : other.toArray()) isChanged = add((E) e);
        return isChanged;
    }
    public synchronized void clear() { elements = new Object[0]; }
    public synchronized boolean removeIf(Predicate<? super E> condition) {
        List<E> kept = new ArrayList<E>();
        for (E e : this) if (!condition.test(e)) kept.add(e);
        return $replace(kept);
    }
    synchronized boolean $keep(Collection<?> other, boolean isKept) {
        List<E> kept = new ArrayList<E>();
        for (E e : this) if (other.contains(e) == isKept) kept.add(e);
        return $replace(kept);
    }
    private boolean $replace(List<E> kept) {
        boolean isChanged = kept.size() != elements.length;
        if (isChanged) elements = kept.toArray();
        return isChanged;
    }
    public synchronized void sort(Comparator<? super E> order) {
        Object[] changed = Arrays.<Object>copyOf(elements, elements.length);
        Arrays.<E>sort((E[]) changed, order);
        elements = changed;
    }
    public Object[] toArray() { return Arrays.<Object>copyOf(elements, elements.length); }
    public Iterator<E> iterator() {
        Iterator<E> snapshot = new $Snapshot<E>(elements, this);
        return new Iterator<E>() {
            public boolean hasNext() { return snapshot.hasNext(); }
            public E next() { return snapshot.next(); }
            public void remove() { throw new UnsupportedOperationException(); }
        };
    }
}
class CopyOnWriteArraySet<E> extends AbstractSet<E> {
    private final CopyOnWriteArrayList<E> elements = new CopyOnWriteArrayList<E>();
    public CopyOnWriteArraySet() { }
    public CopyOnWriteArraySet(Collection<? extends E> other) { addAll(other); }
    public int size() { return elements.size(); }
    public boolean contains(Object element) { return elements.contains(element); }
    public boolean add(E element) { return elements.addIfAbsent(element); }
    public boolean remove(Object element) { return elements.remove(element); }
    public void clear() { elements.clear(); }
    public boolean removeIf(Predicate<? super E> condition) { return elements.removeIf(condition); }
    boolean $keep(Collection<?> other, boolean isKept) { return elements.$keep(other, isKept); }
    public Iterator<E> iterator() { return elements.iterator(); }
}

interface ConcurrentMap<K, V> extends Map<K, V> { }

// Elements are where Java puts them, so that they have the same order.
class ConcurrentHashMap<K, V> extends AbstractMap<K, V> implements ConcurrentMap<K, V> {
    private static class Node<K, V> {
        final int hash;
        final K key;
        V value;
        Node<K, V> next;
        Node(int hash, K key, V value, Node<K, V> next) {
            this.hash = hash;
            this.key = key;
            this.value = value;
            this.next = next;
        }
    }
    private Node<K, V>[] table;
    // Which elements of the table Java would turn into trees. New nodes come first there.
    private boolean[] trees;
    private int count;
    // The length of the table before there is one, and then when it grows.
    private int limit;

    public ConcurrentHashMap() { }
    public ConcurrentHashMap(int capacity) { this(capacity, 0.75f, 1); }
    public ConcurrentHashMap(int capacity, float load) { this(capacity, load, 1); }
    public ConcurrentHashMap(int capacity, float load, int threads) {
        if (!(load > 0) || capacity < 0 || threads <= 0) throw new IllegalArgumentException();
        limit = $length((int) Math.min(1 << 30, (long) (1.0 + (long) Math.max(capacity, threads) / load)));
    }
    public ConcurrentHashMap(Map<? extends K, ? extends V> other) {
        limit = 16;
        putAll(other);
    }
    // The next power of two.
    private static int $length(int capacity) {
        int length = 1;
        while (length < capacity) length <<= 1;
        return length;
    }
    private static int $hash(Object key) {
        int hash = key.hashCode();
        return (hash ^ hash >>> 16) & 0x7fffffff;
    }
    @SuppressWarnings("unchecked")
    private void $create(int length) {
        table = (Node<K, V>[]) new Node[length];
        trees = new boolean[length];
        limit = length - (length >>> 2);
    }
    @SuppressWarnings("unchecked")
    private void $grow() {
        Node<K, V>[] from = table;
        int n = from.length;
        Node<K, V>[] to = (Node<K, V>[]) new Node[n * 2];
        boolean[] trees = new boolean[n * 2];
        for (int i = 0; i < n; i++) {
            Node<K, V> first = from[i];
            if (first == null) continue;
            if (this.trees[i]) {
                // Trees keep the order, unless they become too small.
                for (int part = 0; part <= n; part += n) {
                    Node<K, V> last = null;
                    int length = 0;
                    for (Node<K, V> node = first; node != null; node = node.next) {
                        if ((node.hash & n) != part) continue;
                        Node<K, V> copy = new Node<K, V>(node.hash, node.key, node.value, null);
                        if (last == null) to[i + part] = copy; else last.next = copy;
                        last = copy;
                        length++;
                    }
                    trees[i + part] = length > 6;
                }
                continue;
            }
            // The last nodes that stay together are used again. The others change their order.
            Node<K, V> last = first;
            for (Node<K, V> node = first.next; node != null; node = node.next) if ((node.hash & n) != (last.hash & n)) last = node;
            Node<K, V> low = (last.hash & n) == 0 ? last : null, high = low == null ? last : null;
            for (Node<K, V> node = first; node != last; node = node.next) {
                if ((node.hash & n) == 0) low = new Node<K, V>(node.hash, node.key, node.value, low);
                else high = new Node<K, V>(node.hash, node.key, node.value, high);
            }
            to[i] = low;
            to[i + n] = high;
        }
        table = to;
        this.trees = trees;
        limit = 2 * n - (n >>> 1);
    }
    private void $reserve(int size) {
        int length = $length(size + (size >>> 1) + 1);
        if (table == null) $create(Math.max(limit, length));
        while (length > limit && table.length < 1 << 30) $grow();
    }
    private Node<K, V> $node(Object key) {
        int hash = $hash(key);
        Node<K, V>[] table = this.table;
        if (table == null) return null;
        for (Node<K, V> node = table[hash & table.length - 1]; node != null; node = node.next) {
            if (node.hash == hash && (node.key == key || key.equals(node.key))) return node;
        }
        return null;
    }
    // Adds a node for a key that has none.
    private void $insert(K key, V value) {
        int hash = $hash(key);
        if (table == null) $create(limit > 0 ? limit : 16);
        int index = hash & table.length - 1, length = 1;
        Node<K, V> created = new Node<K, V>(hash, key, value, null), last = table[index];
        if (last == null) {
            table[index] = created;
        } else if (trees[index]) {
            created.next = last;
            table[index] = created;
        } else {
            for (; last.next != null; last = last.next) length++;
            last.next = created;
            if (length >= 8) {
                if (table.length < 64) $reserve(table.length * 2); else trees[index] = true;
            }
        }
        count++;
        while (count >= limit && table.length < 1 << 30) $grow();
    }
    private void $delete(Node<K, V> deleted) {
        int index = deleted.hash & table.length - 1;
        Node<K, V> node = table[index];
        if (node == deleted) {
            table[index] = deleted.next;
        } else {
            while (node.next != deleted) node = node.next;
            node.next = deleted.next;
        }
        count--;
    }
    // Changes the value for a key, or removes it for null.
    private V $change(K key, V value) {
        Node<K, V> node = $node(key);
        if (node == null) {
            if (value != null) $insert(key, value);
        } else if (value == null) {
            $delete(node);
        } else {
            node.value = value;
        }
        return value;
    }

    public int size() { return count; }
    public long mappingCount() { return count; }
    public boolean isEmpty() { return count == 0; }
    public V get(Object key) {
        Node<K, V> node = $node(Objects.requireNonNull(key));
        return node == null ? null : node.value;
    }
    public V getOrDefault(Object key, V other) {
        V value = get(key);
        return value == null ? other : value;
    }
    public boolean containsKey(Object key) { return get(key) != null; }
    public boolean containsValue(Object value) { return super.containsValue(Objects.requireNonNull(value)); }
    public boolean contains(Object value) { return containsValue(value); }
    public synchronized V put(K key, V value) {
        Objects.requireNonNull(value);
        V previous = get(key);
        $change(key, value);
        return previous;
    }
    public synchronized V putIfAbsent(K key, V value) {
        Objects.requireNonNull(value);
        V previous = get(key);
        if (previous == null) $insert(key, value);
        return previous;
    }
    public synchronized void putAll(Map<? extends K, ? extends V> other) {
        $reserve(other.size());
        for (Map.Entry<? extends K, ? extends V> e : other.entrySet()) put(e.getKey(), e.getValue());
    }
    public synchronized V remove(Object key) {
        Node<K, V> node = $node(Objects.requireNonNull(key));
        if (node == null) return null;
        $delete(node);
        return node.value;
    }
    public synchronized boolean remove(Object key, Object value) {
        Node<K, V> node = $node(Objects.requireNonNull(key));
        if (node == null || !node.value.equals(value)) return false;
        $delete(node);
        return true;
    }
    public synchronized V replace(K key, V value) {
        Objects.requireNonNull(value);
        V previous = get(key);
        if (previous != null) $change(key, value);
        return previous;
    }
    public synchronized boolean replace(K key, V previous, V value) {
        Objects.requireNonNull(previous);
        Objects.requireNonNull(value);
        if (!previous.equals(get(key))) return false;
        $change(key, value);
        return true;
    }
    public synchronized void clear() {
        if (table != null) $create(table.length);
        count = 0;
    }
    // Other threads that change the map wait until the function has decided.
    public V computeIfAbsent(K key, Function<? super K, ? extends V> create) {
        Objects.requireNonNull(create);
        V value = get(key);
        if (value != null) return value;
        synchronized (this) {
            value = get(key);
            return value != null ? value : $change(key, create.apply(key));
        }
    }
    public synchronized V computeIfPresent(K key, BiFunction<? super K, ? super V, ? extends V> change) {
        Objects.requireNonNull(change);
        V previous = get(key);
        return previous == null ? null : $change(key, change.apply(key, previous));
    }
    public synchronized V compute(K key, BiFunction<? super K, ? super V, ? extends V> change) {
        Objects.requireNonNull(change);
        return $change(key, change.apply(key, get(key)));
    }
    public synchronized V merge(K key, V value, BiFunction<? super V, ? super V, ? extends V> join) {
        Objects.requireNonNull(join);
        Objects.requireNonNull(value);
        V previous = get(key);
        return $change(key, previous == null ? value : join.apply(previous, value));
    }
    public void replaceAll(BiFunction<? super K, ? super V, ? extends V> change) {
        Objects.requireNonNull(change);
        for (Map.Entry<K, V> e : entrySet()) compute(e.getKey(), (k, v) -> v == null ? null : Objects.requireNonNull(change.apply(k, v)));
    }
    public void forEach(long threshold, BiConsumer<? super K, ? super V> action) { forEach(action); }

    // Changes of the map can be seen by iterators, but do not have to be.
    public Set<Map.Entry<K, V>> entrySet() {
        return new AbstractSet<Map.Entry<K, V>>() {
            public int size() { return count; }
            public void clear() { ConcurrentHashMap.this.clear(); }
            public boolean contains(Object element) {
                return element instanceof Map.Entry<?, ?> e && e.getKey() != null && e.getValue() != null && e.getValue().equals(ConcurrentHashMap.this.get(e.getKey()));
            }
            public Iterator<Map.Entry<K, V>> iterator() {
                Node<K, V>[] table = ConcurrentHashMap.this.table;
                return new Iterator<Map.Entry<K, V>>() {
                    private int index;
                    private Node<K, V> next = $find(null), last;
                    private Node<K, V> $find(Node<K, V> node) {
                        while (node == null && table != null && index < table.length) node = table[index++];
                        return node;
                    }
                    public boolean hasNext() { return next != null; }
                    public Map.Entry<K, V> next() {
                        if (next == null) throw new NoSuchElementException();
                        last = next;
                        next = $find(next.next);
                        return new AbstractMap.SimpleEntry<K, V>(last.key, last.value) {
                            public V setValue(V value) {
                                put(getKey(), value);
                                return super.setValue(value);
                            }
                        };
                    }
                    public void remove() {
                        if (last == null) throw new IllegalStateException();
                        ConcurrentHashMap.this.remove(last.key);
                        last = null;
                    }
                };
            }
        };
    }
    static <T> Set<T> newKeySet() { return Collections.<T>newSetFromMap(new ConcurrentHashMap<T, Boolean>()); }
}

class ThreadLocalRandom extends Random {
    private static final ThreadLocalRandom $shared = new ThreadLocalRandom();
    private ThreadLocalRandom() { }
    static ThreadLocalRandom current() { return $shared; }
}
