import java.util.*;
/** Uses objects after exceptions, which the garbage collector has to know about. */
public class Catching {
    static class Res implements AutoCloseable { final String n; Res(String n) { this.n = n; } public void close() { log.add("close " + n); } }
    static List<String> log = new ArrayList<>();
    static int fail(int k) { if (k % 3 == 0) throw new IllegalStateException("k" + k); return k; }
    static int deep(int d, int k) { return d == 0 ? fail(k) : deep(d - 1, k) + 1; }
    static String handled(int k) { String before = "b" + k; List<String> l = new ArrayList<>(List.of(before)); try { int v = deep(5, k); l.add("ok" + v); return before + l; } catch (IllegalStateException e) { return before + l + e.getMessage(); } finally { log.add(before); } }
    static int swallow(int k) { try { return fail(k); } catch (IllegalStateException e) { return -1; } }
    static String after(int k) { String s = "s" + k; Object[] o = {s, "x" + k}; int r = swallow(k); return s + o[0] + o[1] + r; }
    static String nested(int k) { String a = "a" + k; try { try { fail(k); a += "1"; } finally { a += new String("f"); fail(k + 1); } } catch (RuntimeException e) { a += e.getMessage() + e.getSuppressed().length; } return a; }
    static String res(int k) { String keep = "keep" + k; try (Res r = new Res("r" + k); Res q = new Res("q" + k)) { fail(k); return keep + r.n + q.n; } catch (IllegalStateException e) { return keep + e.getMessage(); } }
    static int nulls(String s) { return s.length(); }
    static String npe(int k) { String keep = "n" + k; Map<String, Integer> m = new TreeMap<>(); for (int i = 0; i < 5; i++) { String t = i % 2 == 0 ? "v" + i : null; try { m.put(keep + i, nulls(t)); } catch (NullPointerException e) { m.put(keep + i, -1); } } return keep + m; }
    static String loop(int n) { String best = ""; for (int i = 0; i < n; i++) { String c = "c" + i * 7 % 10; int v = swallow(i); if (v > 0 && c.compareTo(best) > 0) best = c + v; } return best; }
    static int rethrow(int k) { Object keep = new int[] {k}; try { return fail(k); } catch (IllegalStateException e) { RuntimeException w = new RuntimeException("w" + ((int[]) keep)[0], e); throw w; } }
    public static void main(String[] args) {
        for (int k = 1; k < 8; k++) { System.out.println(handled(k) + " " + after(k) + " " + nested(k) + " " + res(k) + " " + npe(k)); try { System.out.println(rethrow(k)); } catch (RuntimeException e) { System.out.println(e.getMessage() + e.getCause().getMessage()); } }
        System.out.println(loop(30) + " " + log);
        Iterator<String> it = log.iterator(); String last = null; try { while (true) last = it.next(); } catch (NoSuchElementException e) { System.out.println("last " + last); }
    }
}
