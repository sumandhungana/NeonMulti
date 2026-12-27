import java.util.function.Supplier;

class LambdaTrace {
    static Runnable stored = () -> fail("static");
    Supplier<String> field = () -> fail("field");
    static String fail(String s) {
        throw new IllegalStateException(s);
    }
    static void attempt(Runnable r) {
        try {
            r.run();
        } catch (IllegalStateException e) {
            e.printStackTrace();
        }
    }
    void nested() {
        attempt(() -> {
            Supplier<String> inner = () -> fail("inner");
            inner.get();
        });
        attempt(() -> fail("second"));
    }
    public static void main(String[] args) {
        attempt(stored);
        attempt(() -> new LambdaTrace().field.get());
        new LambdaTrace().nested();
        attempt(new Runnable() {
            public void run() {
                fail("anonymous");
            }
        });
        Supplier<String> reference = "a"::trim;
        reference.get();
        Runnable last = () -> { int[] a = {}; a[0]++; };
        last.run();
    }
}
