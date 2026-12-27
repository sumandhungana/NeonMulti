import java.util.*;

/** Threads that share data. The results are the same in every order that the locks permit. */
public class Locks {
    static class Counter {
        private int value; static int total;
        synchronized void add() { int old = value; for (int i = 0; i < old % 5; i++) Thread.yield(); value = old + 1; }
        static synchronized void addToAll(int n) { int old = total; Thread.yield(); total = old + n; }
        void addTwice() { synchronized (this) { add(); synchronized (this) { add(); } } }
        synchronized int get() { return value; }
        synchronized int fail(int n) { if (n > 0) throw new IllegalStateException("in lock " + Thread.holdsLock(this)); return value; }
    }
    static class Buffer<T> {
        private final Object lock = new Object(); private final LinkedList<T> items = new LinkedList<>(); private final int limit; volatile boolean isClosed; transient int most;
        Buffer(int limit) { this.limit = limit; }
        void put(T item) throws InterruptedException { synchronized (lock) { while (items.size() == limit) lock.wait(); items.add(item); most = Math.max(most, items.size()); lock.notifyAll(); } }
        T take() throws InterruptedException { synchronized (lock) { while (items.isEmpty()) { if (isClosed) return null; lock.wait(); } T item = items.removeFirst(); lock.notifyAll(); return item; } }
        void close() { synchronized (lock) { isClosed = true; lock.notifyAll(); } }
    }
    static class Slow { static int created; static final List<Integer> VALUES = new ArrayList<>(); static { created++; for (int i = 0; i < 300; i++) { VALUES.add(i); Thread.yield(); } VALUES.add(size() + 1); } static int size() { return VALUES.size(); } }
    static class Bad { static int uses; static { for (int i = 0; i < 100; i++) Thread.yield(); if (true) uses = 1 / (uses - uses); } static void use() { } }
    static class Account { final int id; int money; Account(int id, int money) { this.id = id; this.money = money; } }
    static void move(Account a, Account b, int amount) { Account first = a.id < b.id ? a : b, second = first == a ? b : a; synchronized (first) { Thread.yield(); synchronized (second) { a.money -= amount; Thread.yield(); b.money += amount; } } }
    interface Task { void run(int n) throws InterruptedException; }
    static void all(int count, Task task) throws InterruptedException { List<Thread> threads = new ArrayList<>(); for (int i = 0; i < count; i++) { int n = i; Thread t = new Thread(() -> { try { task.run(n); } catch (InterruptedException e) { System.out.println("interrupted"); } }); threads.add(t); t.start(); } for (Thread t : threads) t.join(); }

    static void counting() throws InterruptedException {
        Counter counter = new Counter(); all(5, n -> { for (int i = 0; i < 200; i++) { if (i % 2 == 0) counter.add(); else counter.addTwice(); Counter.addToAll(n); } }); System.out.println(counter.get() + " " + Counter.total);
        try { counter.fail(1); } catch (IllegalStateException e) { System.out.println(e.getMessage() + " " + Thread.holdsLock(counter)); }
        all(1, n -> System.out.println("free " + counter.fail(0)));
        String[] order = {""}; Object lock = new Object(); synchronized (lock) { Thread t = new Thread(() -> { synchronized (lock) { order[0] += "b"; } }); t.start(); while (t.getState() != Thread.State.BLOCKED) Thread.sleep(1); order[0] += "a"; } synchronized (lock) { while (order[0].length() < 2) lock.wait(1); } System.out.println(order[0]);
    }
    static int early(Object lock, int n) { for (int i = 0; ; i++) synchronized (lock) { if (i == n) return i; if (i % 2 == 0) continue; if (i > 100) break; } return -1; }
    static void buffers() throws InterruptedException {
        Buffer<Integer> buffer = new Buffer<>(3); long[] sum = new long[1]; int[] taken = new int[1];
        Thread[] consumers = new Thread[3]; for (int i = 0; i < 3; i++) { consumers[i] = new Thread(() -> { try { for (Integer n; (n = buffer.take()) != null; ) synchronized (sum) { sum[0] += n; taken[0]++; } } catch (InterruptedException e) { System.out.println("never"); } }); consumers[i].start(); }
        all(4, n -> { for (int i = 1; i <= 100; i++) buffer.put(n * 1000 + i); }); buffer.close(); for (Thread t : consumers) t.join(); System.out.println(sum[0] + " " + taken[0] + " " + (buffer.most <= 3));
    }
    static void waiting() throws InterruptedException {
        Object lock = new Object(); try { lock.notify(); } catch (IllegalMonitorStateException e) { System.out.println(e.getMessage()); } try { lock.wait(5); } catch (IllegalMonitorStateException e) { System.out.println(e); }
        long start = System.nanoTime(); synchronized (lock) { lock.wait(30); } System.out.println(System.nanoTime() - start >= 25_000_000);
        int[] awake = new int[1]; Thread[] waiters = new Thread[3]; for (int i = 0; i < 3; i++) { waiters[i] = new Thread(() -> { synchronized (lock) { try { lock.wait(); awake[0]++; } catch (InterruptedException e) { awake[0] += 10; System.out.println("woken " + e.getMessage() + Thread.holdsLock(lock)); } } }); waiters[i].start(); while (waiters[i].getState() != Thread.State.WAITING) Thread.sleep(1); }
        synchronized (lock) { lock.notify(); } while (awake[0] == 0) Thread.sleep(1); Thread.sleep(5); System.out.println(awake[0]); for (Thread t : waiters) if (t.isAlive()) { t.interrupt(); t.join(); break; } System.out.println(awake[0]); synchronized (lock) { lock.notifyAll(); } for (Thread t : waiters) t.join(); System.out.println(awake[0]);
        try { synchronized (order(null)) { System.out.println("never"); } } catch (NullPointerException e) { System.out.println("null"); }
    }
    static Object order(Object o) { return o; }
    static void classes() throws InterruptedException {
        int[] sizes = new int[4]; all(4, n -> sizes[n] = Slow.size()); System.out.println(Arrays.toString(sizes) + Slow.created);
        int[] kinds = new int[2]; all(4, n -> { try { Bad.use(); } catch (ExceptionInInitializerError e) { synchronized (kinds) { kinds[0]++; } } catch (NoClassDefFoundError e) { synchronized (kinds) { kinds[1]++; } } }); System.out.println(Arrays.toString(kinds));
        Counter counter = new Counter(); Object plain = "text"; System.out.println(counter.getClass() + " " + Counter.class.getSimpleName() + " " + (counter.getClass() == Counter.class) + " " + plain.getClass().getName() + " " + Task.class + " " + int[].class.getName() + String[][].class.getSimpleName() + int.class + " " + new Object() { }.getClass().getName() + "." + Map.Entry.class.getName() + " " + "x".getClass().getSimpleName());
        synchronized (Counter.class) { System.out.println(Thread.holdsLock(Counter.class)); Counter.addToAll(0); } Class<? extends Counter> type = counter.getClass(); System.out.println(type.getName().equals("Locks$Counter"));
    }
    public static void main(String[] args) throws InterruptedException {
        counting(); System.out.println(early(new Object(), 7)); buffers(); waiting(); classes();
        Account[] accounts = {new Account(1, 1000), new Account(2, 1000), new Account(3, 1000)}; all(6, n -> { for (int i = 0; i < 100; i++) move(accounts[(n + i) % 3], accounts[(n + i + 1 + i % 2) % 3], i % 7); }); int sum = 0; for (Account a : accounts) sum += a.money; System.out.println(sum);
    }
}
