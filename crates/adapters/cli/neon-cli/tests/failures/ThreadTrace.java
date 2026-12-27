/** Exceptions that nothing catches only end their own thread, and the first one's decides the exit code. */
public class ThreadTrace {
    static void inner(int[] a, int i) { a[i] = 1; }
    static class Task implements Runnable {
        final String name; Task(String name) { this.name = name; }
        public void run() {
            try { inner(new int[1], 3); } catch (ArrayIndexOutOfBoundsException e) { throw new IllegalStateException("in " + name, e); }
        }
    }
    public static void main(String[] args) throws InterruptedException {
        Thread first = new Thread(new Task("one"));
        first.start();
        first.join();
        Thread second = new Thread(() -> { inner(new int[0], 0); }, "second");
        second.start();
        second.join();
        Thread last = new Thread(() -> {
            try { Thread.sleep(100); } catch (InterruptedException e) { }
            System.err.println("still runs");
        });
        last.start();
        inner(new int[2], 2);
    }
}
