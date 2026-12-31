import java.util.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.*;

public class VirtualThreads {
    static void fails(Runnable action) {
        try {
            action.run();
            System.out.println("no exception");
        } catch (RuntimeException e) {
            System.out.println(e.getClass().getName() + ": " + e.getMessage());
        }
    }
    public static void main(String[] args) throws Exception {
        List<Future<Integer>> futures = new ArrayList<>();
        try (ExecutorService executor = Executors.newVirtualThreadPerTaskExecutor()) {
            for (int i = 0; i < 50; i++) {
                int n = i;
                futures.add(executor.submit(() -> {
                    Thread.sleep(n % 5);
                    if (!Thread.currentThread().isVirtual()) throw new IllegalStateException();
                    return n * n;
                }));
            }
            System.out.println(executor.isShutdown());
        }
        int sum = 0;
        for (Future<Integer> future : futures) sum += future.get();
        System.out.println(sum);

        Thread thread = Thread.ofVirtual().name("worker-", 1).unstarted(() -> System.out.println(Thread.currentThread().getName() + " runs"));
        System.out.println(thread.isVirtual() + " " + thread.isDaemon() + " " + thread.getPriority() + " " + thread.getState() + " " + thread.isAlive());
        thread.setPriority(9);
        thread.start();
        thread.join();
        System.out.println(thread.getPriority() + " " + thread.getState());
        fails(() -> thread.setDaemon(false));
        fails(() -> Thread.ofPlatform().priority(11));
        fails(() -> Thread.ofVirtual().name("x", -1));
        Thread unnamed = Thread.startVirtualThread(() -> { });
        unnamed.join();
        System.out.println("[" + unnamed.getName() + "]");
        Thread platform = Thread.ofPlatform().name("p").daemon().priority(3).start(() -> System.out.println("platform"));
        platform.join();
        System.out.println(platform.getName() + platform.isVirtual() + platform.isDaemon() + platform.getPriority());

        ThreadFactory factory = Thread.ofVirtual().name("f", 0).factory();
        System.out.println(factory.newThread(() -> { }).getName() + factory.newThread(() -> { }).getName());
        AtomicInteger count = new AtomicInteger();
        ExecutorService executor = Executors.newThreadPerTaskExecutor(factory);
        CountDownLatch latch = new CountDownLatch(3);
        for (int i = 0; i < 3; i++) executor.execute(() -> { count.incrementAndGet(); latch.countDown(); });
        latch.await();
        Future<?> waiting = executor.submit(() -> { try { Thread.sleep(100000); } catch (InterruptedException e) { count.addAndGet(10); } });
        System.out.println(executor.awaitTermination(1, TimeUnit.MILLISECONDS) + " " + executor.isTerminated());
        System.out.println(executor.shutdownNow().size() + " " + executor.awaitTermination(10, TimeUnit.SECONDS) + " " + executor.isTerminated() + " " + count);
        try {
            executor.submit(() -> 1);
        } catch (RejectedExecutionException e) {
            System.out.println("rejected");
        }
    }
}
