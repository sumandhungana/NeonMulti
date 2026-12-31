import java.util.ArrayList;
import java.util.List;

/** Threads, locks and inner classes, without lambda expressions. */
public class Shared {
    private int count;
    private final List<Integer> queue = new ArrayList<>();
    static Object lock = new Object();
    static int total;

    synchronized void add() { count++; }

    static synchronized int twice(int n) {
        if (n < 0) throw new IllegalArgumentException("negative");
        return n * 2;
    }

    class Producer extends Thread {
        private final int first;
        Producer(int first) { this.first = first; }
        @Override public void run() {
            for (int i = 0; i < 100; i++) {
                synchronized (queue) {
                    queue.add(first + i);
                    queue.notifyAll();
                }
                add();
                synchronized (lock) { total += i; }
            }
        }
    }

    int consume(int expected) throws InterruptedException {
        int sum = 0;
        for (int i = 0; i < expected; i++) {
            synchronized (queue) {
                while (queue.isEmpty()) queue.wait();
                sum += queue.remove(queue.size() - 1);
            }
        }
        return sum;
    }

    public static void main(String[] args) throws Exception {
        Shared shared = new Shared();
        Thread[] threads = new Thread[4];
        for (int i = 0; i < threads.length; i++) {
            threads[i] = shared.new Producer(i * 1000);
            threads[i].start();
        }
        System.out.println(shared.consume(400));
        for (Thread thread : threads) thread.join();
        System.out.println(shared.count);
        System.out.println(total);
        try {
            twice(-1);
        } catch (IllegalArgumentException e) {
            System.out.println(e.getMessage());
        }
        // The lock was given back.
        System.out.println(Thread.holdsLock(Shared.class) ? "held" : "free");
        Runnable last = new Runnable() {
            @Override public void run() { System.out.println(twice(shared.count)); }
        };
        Thread thread = new Thread(last);
        thread.start();
        thread.join();
        try {
            lock.notify();
        } catch (IllegalMonitorStateException e) {
            System.out.println(e.toString());
        }
    }
}
