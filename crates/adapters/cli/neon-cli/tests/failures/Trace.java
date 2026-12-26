package some.where;
class Trace {
    static class Own extends Exception {
        Own(String s, Throwable c) {
            super(s, c);
        }
        Own() { this("own", null); }
    }
    static int f(int n) {
        if (n == 0) {
            int[] a = new int[1];
            return a[n + 1];
        }
        return f(n - 1)
            + 1;
    }
    int field = f(0);
    static void g() throws Own {
        try {
            f(2);
        } catch (RuntimeException e) {
            throw new Own("wrapped", e);
        }
    }
    enum E {
        A { void run() { throw new IllegalStateException(name()); } };
        abstract void run();
    }
    public static void main(String[] args) throws Own {
        System.out.println("out");
        new RuntimeException("printed").printStackTrace();
        try { new Trace(); } catch (RuntimeException e) { e.printStackTrace(); }
        try { E.A.run(); } catch (RuntimeException e) { e.printStackTrace(); }
        try { new Own().printStackTrace(); Integer x = null; } finally { System.out.println("fin"); }
        Throwable a = new Error("a"), b = new Error("b", a);
        a.initCause(b);
        a.printStackTrace();
        g();
    }
}
