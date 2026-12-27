import java.util.*;

/** Threads whose results do not depend on the order in which they run. */
public class Threads {
    static int[] results = new int[8];
    static StringBuilder log = new StringBuilder();

    static class Worker extends Thread {
        private final int number; private long sum;
        Worker(int number) { super("worker-" + number); this.number = number; }
        @Override public void run() {
            List<Integer> numbers = new ArrayList<>();
            for (int i = 0; i < 20000; i++) { numbers.add(i * number % 1000); if (numbers.size() > 500) numbers = new ArrayList<>(numbers.subList(250, 501)); sum += numbers.get(numbers.size() - 1); }
            results[number] = numbers.size();
        }
    }
    static class Shared { boolean isDone; int value; }
    static int depth(int n) { return n == 0 ? 0 : depth(n - 1) + 1; }
    static int fail(int k) { if (k == 0) throw new IllegalStateException("from " + Thread.currentThread().getName()); return fail(k - 1); }

    static void workers() throws InterruptedException {
        Worker[] workers = new Worker[6]; for (int i = 0; i < workers.length; i++) workers[i] = new Worker(i + 1);
        System.out.println(workers[0].getState() + " " + workers[0].isAlive());
        for (Worker w : workers) w.start(); for (Worker w : workers) w.join();
        for (Worker w : workers) System.out.print(w.getName() + "=" + w.sum + " "); System.out.println(Arrays.toString(results) + workers[0].getState() + workers[0].isAlive());
    }
    static void waiting() throws InterruptedException {
        Shared shared = new Shared();
        Thread producer = new Thread(() -> { try { Thread.sleep(30); } catch (InterruptedException e) { log.append("never"); } shared.value = 42; shared.isDone = true; });
        producer.start(); while (!shared.isDone) Thread.sleep(1); System.out.println("got " + shared.value);
        // The order follows from the times.
        List<Thread> sleepers = new ArrayList<>(); for (int time : new int[] {900, 300, 600, 0}) { Thread t = new Thread(() -> { try { Thread.sleep(time); } catch (InterruptedException e) { } log.append(time).append(' '); }); sleepers.add(t); t.start(); }
        for (Thread t : sleepers) t.join(); System.out.println(log);
        Thread sleeper = new Thread(() -> { try { Thread.sleep(100000); log.append("slept"); } catch (InterruptedException e) { log.append(e.getMessage()).append(Thread.currentThread().isInterrupted()); } });
        sleeper.start(); sleeper.join(20); System.out.println(sleeper.isAlive() + " " + sleeper.getState()); sleeper.interrupt(); sleeper.join(); System.out.println(log + " " + sleeper.isAlive());
        Thread.currentThread().interrupt(); try { Thread.sleep(5); } catch (InterruptedException e) { System.out.println(e.getMessage() + Thread.interrupted()); }
        Thread.currentThread().interrupt(); System.out.println(Thread.interrupted() + " " + Thread.interrupted());
        Thread waiter = new Thread(() -> { try { sleeper.join(); Thread.currentThread().join(); } catch (InterruptedException e) { System.out.println("join " + e.getMessage()); } }); waiter.start(); Thread.sleep(20); waiter.interrupt(); waiter.join();
    }
    static void exceptions() throws InterruptedException {
        Thread.UncaughtExceptionHandler handler = (t, e) -> System.out.println(t.getName() + " ended with " + e + " after " + depth(100));
        Thread failing = new Thread(() -> fail(3), "failing"); failing.setUncaughtExceptionHandler(handler); failing.start(); failing.join();
        String[] caught = new String[1]; Thread catching = new Thread(() -> { for (int i = 0; i < 3; i++) try { fail(i); } catch (IllegalStateException e) { caught[0] = e.getMessage() + i; } finally { for (int k = 0; k < 1000; k++) caught[0] = caught[0].trim(); } }); catching.setName("catching"); catching.start(); catching.join(); System.out.println(caught[0]);
        try { failing.start(); } catch (IllegalThreadStateException e) { System.out.println(e); }
        try { Thread.sleep(-1); } catch (IllegalArgumentException e) { System.out.println(e.getMessage()); }
    }
    public static void main(String[] args) throws InterruptedException {
        Thread main = Thread.currentThread(); System.out.println(main.getName() + main.getPriority() + main.isDaemon() + (main == Thread.currentThread()) + new Thread().getName() + new Thread().getName());
        workers(); waiting(); exceptions();
        Thread nested = new Thread(() -> { Thread inner = new Thread(() -> System.out.println("inner " + Thread.currentThread().isDaemon())); inner.start(); try { inner.join(); } catch (InterruptedException e) { } System.out.println("outer"); }); nested.setDaemon(true); nested.setPriority(7); nested.start(); nested.join(); System.out.println(nested.getPriority());
        Thread daemon = new Thread(() -> { while (true) Thread.yield(); }); daemon.setDaemon(true); daemon.start();
        // The program ends after this one, although `main` does before.
        new Thread(() -> { try { main.join(); Thread.sleep(20); } catch (InterruptedException e) { } System.out.println("last"); }).start(); System.out.println("main ends");
    }
}
