package demo.types;

import java.util.*;

/** Overloads, implicit conversions, characters and small types. */
public class Types {
    static void show(int value) { System.out.println("int " + value); }
    static void show(long value) { System.out.println("long " + value); }
    static void show(double value) { System.out.println("double " + value); }
    static void show(char value) { System.out.println("char " + value); }
    static void show(boolean value) { System.out.println("boolean " + value); }
    static void two(int a, double b) { System.out.println("int, double"); }
    static void two(long a, double b) { System.out.println("long, double"); }

    static byte wrap(byte b) { return ++b; }
    static float half(long n) { return n / 2f; }
    static double widen(int n) { return n; }
    static short constant() { return 12 + 30; }

    public static void main(final String... args) throws Exception {
        byte b = 127;
        short s = -32768;
        char c = 'A';
        final int i = 'z';
        long l = 1 << 31;
        float f = 16777217;
        double d = 1 / 3;
        var inferred = 2.5f;
        show(b); show(s); show(c); show(i); show(l); show(f); show(d); show(true);
        show(c + 1);
        show((char) (c + 1));
        two(b, s);
        two(l, l);
        b++;
        s--;
        c += 1.7;
        System.out.println(b + " " + s + " " + c + " " + f + " " + inferred);
        b += 200;
        s *= 3;
        c++;
        l >>>= 60;
        f /= 3;
        d -= .5e1;
        System.out.println(b + " " + s + " " + c + " " + l + " " + f + " " + d);
        System.out.println(wrap((byte) 127) + " " + half(5) + " " + widen(7) + " " + constant());
        System.out.println(true ? 'x' : 0);
        System.out.println(l > 0 ? 'x' : i);
        System.out.println(l > 0 ? 1 : 2.0);
        System.out.println("esc \t|\\|\"|\101|\u0041|\uuuu0042|é|" + '\'' + '\u00e9' + "\n.");
        System.out.println(' ' + 1);
        System.out.println("" + ' ' + 1);
        System.out.println((char) 97);
        System.out.println(Helper.square(100000L));
        boolean flag = true;
        flag &= false;
        flag |= 1 < 2;
        flag ^= true;
        System.out.println(flag);
        System.out.print("no line break");
    }
}

class Helper {
    static final long square(final long n) { return n * n; }
}
