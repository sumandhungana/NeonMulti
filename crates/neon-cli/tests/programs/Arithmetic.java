public class Arithmetic {
    static int zero() { return 0; }
    static int min() { return Integer(); }
    static int Integer() { return -2147483648; }
    static long minLong() { return -9223372036854775808L; }

    static void integers(int a, int b) {
        System.out.println(a + " and " + b + ": " + (a + b) + " " + (a - b) + " " + a * b + " "
                + a / b + " " + a % b + " " + (a & b) + " " + (a | b) + " " + (a ^ b) + " " + ~a);
        System.out.println((a << b) + " " + (a >> b) + " " + (a >>> b) + " " + -a + " " + +b);
        System.out.println((a < b) + " " + (a <= b) + " " + (a > b) + " " + (a >= b) + " " + (a == b)
                + " " + (a != b));
    }

    static void longs(long a, long b) {
        System.out.println((a + b) + " " + (a - b) + " " + a * b + " " + a / b + " " + a % b);
        System.out.println((a << b) + " " + (a >> b) + " " + (a >>> b) + " " + (a < b) + (a == b));
    }

    static void doubles(double a, double b) {
        System.out.println((a + b) + " " + (a - b) + " " + a * b + " " + a / b + " " + a % b + " " + -a);
        System.out.println((a < b) + " " + (a <= b) + " " + (a > b) + " " + (a >= b) + " " + (a == b)
                + " " + (a != b));
    }

    static void casts(double d) {
        System.out.println((int) d + " " + (long) d + " " + (byte) d + " " + (short) d + " "
                + (int) (char) d + " " + (float) d);
    }

    static void narrow(int i, long l) {
        System.out.println((byte) i + " " + (short) i + " " + (int) (char) i + " " + (long) i + " "
                + (float) i + " " + (double) i + " " + (int) l + " " + (float) l + " " + (double) l);
    }

    public static void main(String[] args) {
        integers(17, 5);
        integers(-17, 5);
        integers(min(), -1);
        integers(2147483647, 33);
        longs(1L << 40, 7);
        longs(minLong(), -1);
        longs(-5000000000L, 65);
        doubles(7.5, -2.0);
        doubles(1.0, zero());
        doubles(0.0, zero());
        doubles(-0.0, 0.0);
        doubles(1e300, 1e-300);
        casts(3.99);
        casts(-3.99);
        casts(1e20);
        casts(-1e20);
        casts(0.0 / zero());
        casts(70000.5);
        narrow(300, 5000000000L);
        narrow(-129, -1L);
        narrow(65535, 9223372036854775807L);
        System.out.println(0.1f + 0.2f);
        System.out.println(0.1 + 0.2);
        System.out.println(0.1f + 0.2);
        System.out.println(1.0e7);
        System.out.println(1.0e-4);
        System.out.println(123456789.125f);
        System.out.println(100.0);
        System.out.println(0x7fff_ffff + 0b101 + 017);
        System.out.println(0xffffffff);
        System.out.println(0x8000000000000000L);
        System.out.println(1_000_000 * 1_000_000);
        System.out.println(5 / 2 + 5 % 2 + 5 / 2.0);
        System.out.println(2 + 3 * 4 - 10 / 5 % 3 << 1 & 0xff | 1);
        System.out.println(1 + 2 + "text" + 1 + 2);
    }
}
