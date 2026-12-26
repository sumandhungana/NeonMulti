import java.util.Objects;

/** Jumps and exceptions in nested `finally` blocks, deep recursion and failing classes. */
class Finally {
    static int down(int[] a, int n) { return n == 0 ? a[0] : down(a, n - 1) + 1; }
    static int fail(int n) { try { return n == 0 ? 1 / n : fail(n - 1); } finally { count++; } }
    static int count;
    static int many(int n) {
        int r = 0;
        for (int i = 0; ; i++) {
            try {
                try { r += i; if (i == n) return r; if (i % 3 == 0) continue; }
                finally { r *= 2; for (int k = 0; k < 2; k++) { try { if (k == 1) break; r++; } finally { r += 3; } } }
                if (i > 50) throw new Exception("x" + i);
            } catch (Exception e) {
                try { throw new RuntimeException(e); } catch (RuntimeException f) { r -= f.getMessage().length(); }
                finally { r ^= 5; }
            } finally {
                switch (i % 4) { case 0: r++; break; case 1: r--; default: r += 7; }
                r &= 0xffff;
            }
        }
    }
    static class Eq { public boolean equals(Object o) { throw new IllegalStateException("eq"); } }
    static class Bad { static { if (true) throw new Error("bad"); } static void f() { } }
    static class Sub extends Bad { static void g() { } }
    static boolean cond(int[] a) { boolean ok = false; try { ok = a.length > 1 && a[5] > 0 || a[0] == 1; } catch (ArrayIndexOutOfBoundsException e) { count = -1; } return ok; }
    public static void main(String[] args) {
        System.out.println(down(new int[1], 6000));
        try { fail(3000); } catch (ArithmeticException e) { System.out.println(count + e.getMessage()); }
        for (int i = 0; i < 70; i += 9) System.out.print(many(i) + " ");
        System.out.println();
        try { Objects.equals(new Eq(), "a"); } catch (IllegalStateException e) { System.out.println(e); }
        for (int i = 0; i < 2; i++) try { Sub.g(); } catch (Error e) { System.out.println(e); }
        try { Bad.f(); } catch (Error e) { System.out.println(e); }
        System.out.println(cond(new int[] {1}) + " " + cond(new int[] {1, 2}) + count);
        int x = 1;
        try { x = x++ + new int[] {1}[x]; } catch (RuntimeException e) { System.out.println(x); }
        long total = 0;
        for (int i = 0; i < 200000; i++) { try { if (i % 2 == 0) throw new Exception(); total++; } catch (Exception e) { total += 2; } }
        System.out.println(total);
    }
}
