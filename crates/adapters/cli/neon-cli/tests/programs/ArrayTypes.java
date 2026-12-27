/** Arrays as arrays of a superclass, what they can store, and their names. */
class ArrayTypes {
    static class A { public String toString() { return "A"; } } static class B extends A { public String toString() { return "B"; } }
    interface I { } static class C extends B implements I { }
    static String f(Object o) { return "one"; } static String f(Object[] o) { return "many" + o.length; }
    static int count(Object... a) { return a == null ? -1 : a.length; }
    static void put(Object[] a, Object v) { try { a[0] = v; System.out.print("ok "); } catch (ArrayStoreException e) { System.out.print(e + " "); } }
    public static void main(String[] args) {
        A[] a = new B[2]; a[0] = new B(); a[1] = new C();
        System.out.println(a[0] + "" + a[1] + f(new String[3]) + f(new int[2]) + f(new int[2][3]) + f(null, 1) + count(new String[4]) + count((Object) new String[4]) + count(new int[5]) + count(new int[2][2]));
        put(a, new A()); put(a, null); put(new Integer[1], 5); put(new Integer[1], "s"); put(new String[1], "s"); put(new Object[1], 1); put(new I[1], new C()); put(new I[1], new B());
        put(new int[1][], new int[2]); put(new int[1][], new long[2]); put(new A[1][], new C[1]); put(new B[1][], new A[1]);
        System.out.println();
        Object o = a; System.out.println((o instanceof A[]) + "" + (o instanceof B[]) + (o instanceof C[]) + (o instanceof Object[]) + (o instanceof I[]));
        try { C[] c = (C[]) o; } catch (ClassCastException e) { System.out.println("cce"); }
        B[] b = (B[]) a; Object[][] grid = new String[][] {{"x"}, {"y", "z"}}; String[][] back = (String[][]) grid;
        int n = 0; for (Object[] row : grid) for (Object cell : row) n += cell.hashCode();
        System.out.println(b.length + back[1][1] + n + (grid[0] == back[0]));
        String[] s = {"a", null}; s[1] = s[0] += "b"; Object[] p = s; p[0] = p[1] + "c"; System.out.println(s[0] + s[1]);
    }
    static String f(Object a, Object b) { return "two"; }
}
