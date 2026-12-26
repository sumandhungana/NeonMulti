/** Methods with a variable number of arguments, and static blocks. */
public class Varargs {
    static final int[] SQUARES;
    static final String NAME;
    static int order = step("order");
    static {
        SQUARES = new int[5];
        for (int i = 0; i < SQUARES.length; i++) SQUARES[i] = i * i;
        order += step("first block") + later();
    }
    static int late = 7;
    static {
        if (order > 3) NAME = "big" + late; else NAME = "small";
        late = step("second block");
    }

    static int step(String s) { System.out.print("(" + s + ")"); return s.length(); }
    static int later() { return late; }

    static class Lazy {
        static { System.out.print("[lazy]"); }
        static int value = 1;
        static { value = 2; }
        static int get() { return value; }
    }
    static class Child extends Lazy { static { System.out.print("[child]"); } static void touch() { } }
    static class Unused { static { System.out.print("never"); } static final int K = 5; }

    static int sum(int... all) { int s = 0; for (int a : all) s += a; return s; }
    static long wide(long first, double... rest) { return first * 100 + rest.length + (rest.length > 0 ? (long) rest[0] : 0); }
    static String join(String by, String... parts) {
        if (parts == null) return "null!";
        String text = "";
        for (int i = 0; i < parts.length; i++) text += (i > 0 ? by : "") + parts[i];
        return text;
    }
    static String pick(int a) { return "one"; }
    static String pick(int a, int b) { return "two"; }
    static String pick(int... a) { return "many" + a.length; }
    static String pick(long... a) { return "longs" + a.length; }
    static String tie(int a, long... b) { return "int, longs"; }
    static String tie(int... a) { return "ints"; }
    static String kinds(Object... all) {
        String text = all.length + ":";
        for (Object o : all) text += o instanceof String ? "s" : o == null ? "n" : "o";
        return text;
    }
    static String tables(int[]... rows) { return rows.length + "/" + (rows.length > 0 ? rows[0].length : -1); }

    final String text;
    Varargs(String first, char... rest) { text = first + rest.length + new String(rest); }
    Varargs(int... n) { this("n" + n.length, 'x', 'y'); }
    String add(String... more) { return text + join("", more); }

    static int next = 0;
    static int count() { return ++next; }

    public static void main(String... args) {
        System.out.println(NAME + order + late + sum(SQUARES));
        System.out.println(Unused.K + " " + Lazy.get());
        Child.touch();
        System.out.println(sum() + " " + sum(1) + " " + sum(1, (byte) 2, 'a') + " " + sum(new int[] {4, 5}));
        System.out.println(wide(1) + " " + wide(2, 3) + " " + wide('a', 1.5f, 2L));
        System.out.println(join("-") + join("-", "a") + join("-", "a", null, "c") + join("-", (String[]) null) + join("-", (String) null));
        System.out.println(pick(1) + pick(1, 2) + pick(1, 2, 3) + pick() + pick(1L) + pick(1, 2L) + tie(1));
        System.out.println(kinds() + kinds("a", null, new int[1]) + kinds(new Object[] {"a", "b"}) + kinds("x") + kinds((Object) new String[] {"a"}));
        System.out.println(tables() + tables(new int[3]) + tables(new int[1], null) + tables(new int[2][4]));
        System.out.println(new Varargs("c").text + new Varargs("c", 'd', 'e').text + new Varargs(1, 2, 3).add("p", "q") + new Varargs().add());
        System.out.println(join("" + count(), "" + count(), "" + count()) + sum(count(), next, count()));
        main2(args);
    }
    static void main2(String[] args) { System.out.println(args.length); }
}
