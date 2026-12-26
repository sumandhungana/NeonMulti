package risky;

import java.io.IOException;
import java.util.NoSuchElementException;

/** throw, try, catch, finally and what jumps do to them. */
public class Exceptions {
    static class Refused extends Exception {
        final int code;
        Refused(String message, int code) { super(message); this.code = code; }
        Refused(Throwable cause) { super(cause); code = -1; }
    }
    static class Worse extends Refused {
        Worse() { super("worse", 9); }
        @Override public String getMessage() { return "even " + super.getMessage(); }
    }

    static String log = "";
    static void note(String s) { log += s + " "; }
    static void flush() { System.out.println(log); log = ""; }

    static int check(int n) throws Refused {
        if (n == 1) throw new Refused("one", n);
        if (n == 2) throw new Worse();
        if (n == 3) throw new IllegalStateException("three");
        return n * 10;
    }

    static String catching(int n) {
        try {
            return "ok" + check(n);
        } catch (Worse w) {
            return "worse " + w.getMessage() + w.code;
        } catch (Refused r) {
            return "refused " + r.getMessage() + r.code;
        } catch (RuntimeException e) {
            return e.toString();
        } finally {
            note("f" + n);
        }
    }

    static int order(int n) {
        int x = 0;
        try {
            x = 1;
            if (n == 0) return x;
            x = 2;
            if (n == 1) throw new RuntimeException();
            x = 3;
        } catch (RuntimeException e) {
            x += 10;
            if (n == 1) return x;
        } finally {
            x += 100;
            note("x=" + x);
        }
        return x;
    }

    @SuppressWarnings("finally")
    static int override(int n) {
        while (true) {
            try {
                if (n == 0) return 1;
                if (n == 1) throw new Error("lost");
                n = 1;
                continue;
            } finally {
                note("o" + n);
                if (n == 1) return 2;
                if (n == 0) break;
            }
        }
        return 3;
    }

    static void loops() {
        outer:
        for (int i = 0; i < 4; i++) {
            for (int j = 0; j < 3; j++) {
                try {
                    try {
                        if (j == 1 && i == 0) continue outer;
                        if (j == 2) break;
                        if (i == 2) break outer;
                        note(i + "" + j);
                    } finally {
                        note("in");
                    }
                    note("mid");
                } finally {
                    note("out");
                }
            }
            note("next");
        }
    }

    static int nested() {
        try {
            try {
                try {
                    return Integer.parseInt("7");
                } finally {
                    note("a");
                }
            } finally {
                note("b");
                try { note("" + 1 / (log.length() - log.length())); } catch (ArithmeticException e) { note(e.getMessage()); }
            }
        } finally {
            note("c");
        }
    }

    static int viaSwitch(int n) {
        return 100 + switch (n) {
            case 0 -> { try { yield 1; } finally { note("y0"); } }
            case 1 -> { try { yield check(1); } catch (Refused e) { yield e.code + 5; } }
            case 2 -> throw new NoSuchElementException("two");
            default -> { try { check(3); } catch (Exception e) { note("d"); } yield 3; }
        };
    }

    static void rethrow(int n) throws Refused, IOException {
        try {
            if (n == 5) throw new IOException("io");
            check(n);
        } catch (Exception e) {
            note("re");
            throw e;
        }
    }

    static class Broken {
        static int value = 1 / Integer.parseInt("0");
        static void use() { note("never"); }
    }

    static class Holder {
        final int a;
        int b;
        Holder(int n) throws Refused {
            int t;
            try { t = check(n); } catch (IllegalStateException e) { t = -3; }
            a = t;
            b = check(n == 3 ? 0 : n);
        }
    }

    static int depth(int n) { return n == 0 ? new int[0][0].length + new int[2][-n + 1].length / n : depth(n - 1); }

    static String kind(int n) {
        Object o = n == 0 ? "text" : null;
        int[] a = {1, 2};
        try {
            switch (n) {
                case 0: return "" + (Integer.MAX_VALUE + ((Refused) o).code);
                case 1: return o.toString();
                case 2: return "" + a[n];
                case 3: a[-n]++; break;
                case 4: return "" + new int[-n].length;
                case 5: return "abc".substring(n);
                case 6: return "" + "abc".charAt(n);
                case 7: return "" + Long.parseLong("x7");
                case 8: return "" + depth(3);
                case 9: throw null;
                case 10: throw new AssertionError(n);
                case 11: throw new IndexOutOfBoundsException(n);
                case 12: a[0] /= a[1] - 2; break;
                case 13: return "" + (5L % (n - 13));
                default: throw new UnsupportedOperationException();
            }
            return "none";
        } catch (NullPointerException | ArithmeticException e) {
            return "multi " + (e instanceof NullPointerException) + (e instanceof ArithmeticException ? e.getMessage() : "");
        } catch (ClassCastException e) {
            return "cast";
        } catch (IndexOutOfBoundsException | NegativeArraySizeException e) {
            return e.toString();
        } catch (Throwable t) {
            return "other " + t;
        }
    }

    public static void main(String[] args) throws Exception {
        for (int i = 0; i < 4; i++) note(catching(i));
        flush();
        for (int i = 0; i < 3; i++) note("" + order(i));
        flush();
        for (int i = 0; i < 3; i++) note("" + override(i));
        flush();
        loops();
        flush();
        note("" + nested());
        flush();
        for (int i = 0; i < 4; i++) {
            try { note("" + viaSwitch(i)); } catch (NoSuchElementException e) { note(e + ""); }
        }
        flush();
        for (int i = 0; i < 6; i++) {
            try { rethrow(i); note("fine"); }
            catch (Worse | IOException e) { note("W" + e.getMessage()); }
            catch (Refused e) { note("R" + e.code); }
            catch (IllegalStateException e) { note("S"); }
        }
        flush();
        for (int i = 0; i < 15; i++) System.out.println(i + " " + kind(i));
        for (int i = 0; i < 2; i++) {
            try { Broken.use(); }
            catch (ExceptionInInitializerError e) { note(e + " " + e.getMessage() + " " + e.getCause()); }
            catch (NoClassDefFoundError e) { note(e.toString()); }
        }
        flush();
        for (int i = 0; i < 4; i++) {
            try { Holder h = new Holder(i); note(h.a + "/" + h.b); } catch (Refused e) { note("no" + e.code); }
        }
        flush();
        Throwable t = new Refused(new IOException("deep", new Error()));
        System.out.println(t + " | " + t.getCause() + " | " + t.getCause().getCause() + " | " + t.getCause().getCause().getCause());
        t = new RuntimeException("a");
        System.out.println(t.initCause(new Error("b")) == t);
        try { t.initCause(null); } catch (IllegalStateException e) { System.out.println(e.getMessage() + e.getCause()); }
        final int once;
        try { once = check(4); } finally { note("fin"); }
        String s;
        try { s = "s" + check(1); } catch (Refused r) { s = "caught"; }
        note(once + s);
        flush();
    }
}
