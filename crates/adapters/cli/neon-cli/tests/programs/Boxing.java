import java.util.Objects;

/** Numbers and other primitive values as objects. */
public class Boxing {
    static String log = "";
    static int next(int n) { log += n; return n; }
    static Integer maybe(int n) { return n < 0 ? null : n; }

    static String f(long a) { return "long"; }
    static String f(Integer a) { return "Integer"; }
    static String f(Object a) { return "Object"; }
    static String f(int... a) { return "ints"; }
    static String g(Object a) { return "Object"; }
    static String g(int... a) { return "ints"; }
    static String h(double a) { return "double"; }
    static String h(Object a) { return "Object"; }
    static String k(Object... a) { String s = a.length + ""; for (Object o : a) s += "," + o; return s; }
    static String n(Number a) { return a.intValue() + "/" + a.doubleValue() + "/" + a.byteValue(); }

    static Integer counter = 5;
    static final Character LETTER = 'q';
    Long total = 0L;
    Double[] values = {1.5, 2.0, null};

    static String kind(Object o) {
        if (o instanceof Integer i && i > 100) return "big" + (i + 1);
        if (o instanceof Integer i) return "int" + i;
        if (o instanceof Character c) return "char" + (char) (c + 1);
        if (o instanceof Number n) return "number" + n.longValue();
        return o instanceof Boolean b ? (b ? "yes" : "no") : "" + o;
    }

    record Entry(Integer key, double weight, Character mark) { }

    public static void main(String[] args) {
        Integer a = 127, b = 127, c = 128, d = 128;
        System.out.println((a == b) + " " + (c == d) + " " + c.equals(d) + " " + (c == 128) + (a < c) + a.equals(127L) + a.compareTo(c));
        Long l = 127L; Short s = 7; Byte y = -3; Character ch = 65; Float fl = 1.5f; Double db = 0.0; Boolean t = true;
        System.out.println(l + " " + s + y + ch + fl + db + t + LETTER + (l == 127) + (s + y) + (ch + 1) + (fl * db));
        System.out.println(l.hashCode() + " " + s.hashCode() + " " + y.hashCode() + " " + ch.hashCode() + " " + fl.hashCode() + " " + Double.valueOf(3.7).hashCode() + " " + t.hashCode() + " " + Long.valueOf(-5000000000L).hashCode());
        a++; ++a; a += 10; a = a * 2 - 1; a--; counter += a; counter--;
        System.out.println(a + " " + counter + " " + counter++ + " " + --counter);
        ch++; y--; s++; db += 1; l <<= 3; t &= false; t = !t;
        System.out.println(ch + "" + y + s + db + l + t);
        System.out.println(f(1) + f((short) 1) + f('c') + f(a) + f(1.0) + f("s") + f() + f(1, 2) + " " + g(1) + g(1, 2) + h(1) + h(a) + h('c'));
        System.out.println(k(1, 'x', 2.5, true, null, "s", 3L, 1f) + " " + k(a) + " " + k(new Object[] {1, 2}) + " " + k());
        System.out.println(n(300) + " " + n(2.9) + " " + n(-1L) + " " + n(y));
        Object[] all = {1, 200, 'a', 2.5, 3L, true, false, "text", null, (byte) 4};
        for (Object o : all) System.out.print(kind(o) + " ");
        System.out.println();
        Object o = args.length == 0 ? 1 : 2.0;
        Object p = args.length == 0 ? 1 : "two";
        Object q = args.length == 0 ? a : args.length;
        Integer none = args.length == 0 ? null : 1;
        System.out.println(o + " " + p + " " + q + " " + none + " " + (args.length == 0 ? 'a' : 0) + (args.length == 0 ? null : 0) + (args.length > 0 ? a : ch) + (args.length == 0 ? db : a));
        Object r = switch (a % 3) { case 0 -> 1; case 1 -> 'c'; default -> "str"; };
        System.out.println(r + " " + switch (ch) { case 'B' -> 1; default -> 2L; } + switch (args.length) { case 0 -> a; default -> null; });
        int sum = 0;
        for (Integer i : new int[] {1, 2, 3}) sum += i;
        for (int i : new Integer[] {4, 5}) sum += i;
        for (long i : new Integer[] {6}) sum += i;
        int[] array = {10, 20, 30};
        Integer index = 2;
        System.out.println(sum + " " + array[index] + new int[index].length + (index << 2) + -index + ~index + (index == 2 ? "=" : "!"));
        Object five = 5;
        int back = (int) five; long wide = (Integer) five; Integer cast = (Integer) five; double viaObject = (double) (Object) 2.5;
        System.out.println(back + wide + cast + viaObject);
        try { long bad = (long) five; } catch (ClassCastException e) { System.out.println("no long"); }
        try { int bad = maybe(-1); } catch (NullPointerException e) { System.out.println("no null"); }
        try { System.out.println(maybe(-1) + next(3)); } catch (NullPointerException e) { System.out.println("[" + log + "]"); }
        Boxing x = new Boxing();
        x.total += 5; x.total++; x.values[0] *= 2; x.values[1]++;
        System.out.println(x.total + " " + x.values[0] + x.values[1] + x.values[2]);
        System.out.println(new Entry(1, 0.5, 'm').equals(new Entry(1, 0.5, 'm')) + " " + new Entry(null, 1, 'z') + new Entry(1000, 0.5, 'm').hashCode());
        System.out.println(Objects.hash(1, "a", null, 2.5) + " " + Objects.equals(1, 1) + Objects.equals(1, 1L) + "a".equals(1) + Objects.hash());
        System.out.println(Integer.valueOf("12") + Integer.compare(3, 5) + " " + Double.compare(0.0, -0.0) + Double.valueOf(Double.NaN).equals(Double.NaN) + (Double.valueOf(0.0).equals(-0.0)) + Character.compare('a', 'c') + Boolean.TRUE + Boolean.valueOf("TRUE") + Integer.signum(-9) + Long.compare(1, 2) + Double.hashCode(1.5) + Math.max(a, l));
        StringBuilder sb = new StringBuilder().append(a).append(ch).append(none).append((Object) 'o');
        System.out.println(sb + String.valueOf(a) + String.valueOf((Object) 3) + new int[] {a, y}[1]);
        final Integer k; if (args.length == 0) k = 3; else k = 4;
        while (t) { t = k == 5; }
        do { sum--; } while (Boolean.valueOf(sum > 0));
        System.out.println(k + sum + (t ? 1 : 0) + (t || k > 2 ? "or" : "") + (k.equals(3) && !t));
    }
}
