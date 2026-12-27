import java.util.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.*;
import java.util.stream.*;

/** Executors, futures and completable futures. */
public class Executors1 {
    static int slow(int n) { try { Thread.sleep(n % 3); } catch (InterruptedException e) { throw new IllegalStateException(e); } return n * n; }
    static class Fib extends RecursiveTask<Integer> { final int n; Fib(int n) { this.n = n; } @Override protected Integer compute() { if (n < 2) return n; Fib a = new Fib(n - 1), b = new Fib(n - 2); a.fork(); return b.compute() + a.join(); } }
    static class Fill extends RecursiveAction { final int[] a; final int from, to; Fill(int[] a, int from, int to) { this.a = a; this.from = from; this.to = to; } @Override protected void compute() { if (to - from < 10) { for (int i = from; i < to; i++) a[i] = i; return; } int mid = (from + to) / 2; invokeAll(new Fill(a, from, mid), new Fill(a, mid, to)); } }
    static String problem(Callable<?> c) { try { return "" + c.call(); } catch (Exception e) { return e + (e.getCause() == null ? "" : " <- " + e.getCause()); } }

    static void pools() throws Exception {
        ExecutorService pool = Executors.newFixedThreadPool(4);
        List<Future<Integer>> futures = new ArrayList<>(); for (int i = 0; i < 20; i++) { int n = i; futures.add(pool.submit(() -> slow(n))); }
        int sum = 0; for (Future<Integer> f : futures) sum += f.get(); System.out.println(sum + " " + futures.get(3).isDone());
        List<Callable<String>> tasks = List.of(() -> "a", () -> { Thread.sleep(5); return "b"; }, () -> "c" + Thread.currentThread().getName().replaceAll("thread-\\d", "")); System.out.println(pool.invokeAll(tasks).stream().map(f -> problem(f::get)).toList());
        System.out.println(pool.invokeAny(List.of(() -> { throw new Exception("x"); }, () -> "any")) + " " + problem(() -> pool.invokeAny(List.of(() -> { throw new Exception("all"); }))));
        Future<?> failing = pool.submit(() -> { throw new IllegalArgumentException("bad"); }); System.out.println(problem(failing::get)); Future<String> given = pool.submit(() -> { }, "given"); System.out.println(given.get());
        Future<Integer> sleeping = pool.submit(() -> { Thread.sleep(100000); return 1; }); System.out.println(problem(() -> sleeping.get(20, TimeUnit.MILLISECONDS)) + " " + sleeping.cancel(true) + sleeping.isCancelled() + sleeping.isDone() + " " + problem(sleeping::get));
        pool.shutdown(); System.out.println(pool.awaitTermination(5, TimeUnit.SECONDS) + " " + pool.isTerminated() + " " + problem(() -> pool.submit(() -> 1)).startsWith("java.util.concurrent.RejectedExecutionException"));
        ExecutorService one = Executors.newSingleThreadExecutor(r -> { Thread t = new Thread(r, "mine"); return t; }); StringBuilder order = new StringBuilder(); for (int i = 0; i < 5; i++) { int n = i; one.execute(() -> order.append(n).append(Thread.currentThread().getName().charAt(0))); } one.submit(() -> { }).get(); System.out.println(order);
        CountDownLatch started = new CountDownLatch(1); one.execute(() -> { started.countDown(); try { Thread.sleep(100000); } catch (InterruptedException e) { order.append(" stopped"); } }); started.await(); one.execute(() -> order.append("never")); System.out.println(one.shutdownNow().size() + " " + one.awaitTermination(5, TimeUnit.SECONDS) + order);
        ExecutorService cached = Executors.newCachedThreadPool(); CyclicBarrier barrier = new CyclicBarrier(5); List<Future<Integer>> l = new ArrayList<>(); for (int i = 0; i < 5; i++) l.add(cached.submit(() -> barrier.await())); int[] seen = new int[5]; for (Future<Integer> f : l) seen[f.get()]++; System.out.println(Arrays.toString(seen)); cached.shutdown();
        ThreadPoolExecutor small = new ThreadPoolExecutor(1, 2, 1, TimeUnit.SECONDS, new ArrayBlockingQueue<>(1)); CountDownLatch end = new CountDownLatch(1); int rejected = 0; for (int i = 0; i < 5; i++) try { small.execute(() -> { try { end.await(); } catch (InterruptedException e) { } }); } catch (RejectedExecutionException e) { rejected++; } System.out.println(rejected + " " + small.getPoolSize() + " " + small.getQueue().size()); end.countDown(); small.shutdown();
        ScheduledExecutorService later = Executors.newScheduledThreadPool(2); StringBuffer2 text = new StringBuffer2(); later.schedule(() -> text.add("c"), 90, TimeUnit.MILLISECONDS); later.schedule(() -> text.add("a"), 10, TimeUnit.MILLISECONDS); ScheduledFuture<String> b = later.schedule(() -> { text.add("b"); return "result"; }, 50, TimeUnit.MILLISECONDS); System.out.println(b.get() + (b.getDelay(TimeUnit.NANOSECONDS) <= 0));
        AtomicInteger ticks = new AtomicInteger(); CountDownLatch three = new CountDownLatch(3); ScheduledFuture<?> ticking = later.scheduleAtFixedRate(() -> { ticks.incrementAndGet(); three.countDown(); }, 0, 5, TimeUnit.MILLISECONDS); three.await(); ticking.cancel(false); later.scheduleWithFixedDelay(() -> { throw new RuntimeException("once"); }, 0, 1, TimeUnit.MILLISECONDS); later.shutdown(); System.out.println(later.awaitTermination(5, TimeUnit.SECONDS) + " " + (ticks.get() >= 3) + ticking.isCancelled() + text);
    }
    static class StringBuffer2 { private String s = ""; synchronized void add(String t) { s += t; } public synchronized String toString() { return s; } }

    static void stages() throws Exception {
        System.out.println(CompletableFuture.supplyAsync(() -> slow(5)).thenApply(n -> n + 1).thenCombine(CompletableFuture.supplyAsync(() -> "x"), (n, s) -> s + n).thenCompose(s -> CompletableFuture.supplyAsync(() -> s + "!")).get());
        List<CompletableFuture<Integer>> all = IntStream.range(0, 10).mapToObj(i -> CompletableFuture.supplyAsync(() -> slow(i))).toList(); System.out.println(CompletableFuture.allOf(all.toArray(new CompletableFuture[0])).thenApply(v -> all.stream().mapToInt(CompletableFuture::join).sum()).join());
        CompletableFuture<Integer> failing = CompletableFuture.supplyAsync(() -> { if (true) throw new IllegalStateException("failed"); return 1; });
        System.out.println(problem(failing::get) + " | " + problem(failing::join) + " | " + failing.thenApply(n -> n + 1).handle((n, e) -> n + " " + e).join() + " | " + failing.exceptionally(e -> -1).join() + " | " + failing.isCompletedExceptionally());
        CompletableFuture<String> manual = new CompletableFuture<>(); StringBuilder log = new StringBuilder(); manual.thenAccept(s -> log.append("1").append(s)); manual.thenRun(() -> log.append("2")); CompletableFuture<String> after = manual.whenComplete((s, e) -> log.append("3").append(e)); System.out.println(manual.getNow("none") + manual.isDone() + manual.complete("done") + manual.complete("again") + manual.join() + log + after.join());
        CompletableFuture<String> bad = new CompletableFuture<>(); bad.completeExceptionally(new Exception("manual")); System.out.println(problem(bad::get) + " | " + problem(bad::join) + " | " + bad.handle((s, e) -> e.toString()).join() + " | " + bad.thenApply(s -> s).handle((s, e) -> e.toString()).join());
        CompletableFuture<Object> first = CompletableFuture.anyOf(new CompletableFuture<String>(), CompletableFuture.completedFuture("first")); System.out.println(first.get() + " " + problem(() -> new CompletableFuture<Integer>().get(5, TimeUnit.MILLISECONDS)) + " " + problem(new CompletableFuture<Integer>().orTimeout(5, TimeUnit.MILLISECONDS)::join));
        CompletableFuture<Integer> cancelled = new CompletableFuture<>(); System.out.println(cancelled.cancel(true) + problem(cancelled::join)); Thread helper = new Thread(() -> manual.join()); helper.start(); helper.join(); CompletableFuture.runAsync(() -> log.append("|run")).thenRunAsync(() -> log.append("|then")).join(); System.out.println(log + " " + new CompletableFuture<Integer>().completeOnTimeout(7, 5, TimeUnit.MILLISECONDS).join());
    }
    public static void main(String[] args) throws Exception {
        pools(); stages(); int[] a = new int[100]; new ForkJoinPool(3).invoke(new Fill(a, 0, 100)); System.out.println(new Fib(15).invoke() + " " + ForkJoinPool.commonPool().invoke(new Fib(12)) + " " + Arrays.stream(a).sum());
        System.out.println(TimeUnit.SECONDS.toMillis(3) + " " + TimeUnit.MILLISECONDS.toSeconds(3999) + " " + TimeUnit.DAYS.toNanos(1) + " " + TimeUnit.HOURS.convert(150, TimeUnit.MINUTES) + " " + TimeUnit.DAYS.toNanos(Long.MAX_VALUE) + " " + Runtime.getRuntime().availableProcessors() / 100);
    }
}
