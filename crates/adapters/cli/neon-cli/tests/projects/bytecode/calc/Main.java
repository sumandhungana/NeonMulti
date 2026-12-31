package calc;

/** Everything that bytecode can do so far. Run `build.sh` after a change. */
public class Main {
    static final int LIMIT = 40;
    static final String TITLE = "numbers";
    static int calls;
    static long total = start();
    static boolean flag;
    static char letter = 'a';
    static byte small = (byte) 200;
    static short medium = (short) 70000;
    static float half = 0.5f;
    static String text;

    static long start() {
        System.out.println("Main starts");
        return 5;
    }

    static int fibonacci(int n) {
        calls++;
        return n < 2 ? n : fibonacci(n - 1) + fibonacci(n - 2);
    }

    static boolean isPrime(int n) {
        if (n < 2) return false;
        for (int i = 2; (long) i * i <= n; i++) {
            if (n % i == 0) return false;
        }
        return true;
    }

    static int nested(int limit) {
        int sum = 0;
        outer:
        for (int i = 0; i < limit; i++) {
            for (int j = 0; ; j++) {
                if (j == i) continue outer;
                if (i * j > 50) break outer;
                int k = j;
                do {
                    sum += k--;
                    if (sum % 7 == 3) break;
                } while (k > 0);
                while (sum % 11 == 5) sum += 2;
            }
        }
        return sum;
    }

    static String name(int n) {
        switch (n) {
            case 0: return "zero";
            case 1:
            case 2: text = "few"; break;
            case 3: text = "three";
            case 4: text = text.concat("+"); break;
            case 1000: return "many";
            case -5: return "negative";
            default: text = null;
        }
        return text;
    }

    static int word(String word) {
        return switch (word) {
            case "one" -> 1;
            case "two" -> 2;
            // These have the same hash code.
            case "Aa" -> 3;
            case "BB" -> 4;
            default -> {
                int i = word.length();
                yield i > 5 ? i : -i;
            }
        };
    }

    static long wide(long a, double b, int c, long d) {
        long t = a;
        a = d;
        d = t;
        t += c;
        return a * 3 - d + (long) b + t++ - --d;
    }

    static void integers(int a, int b) {
        System.out.println(a + b);
        System.out.println(a - b);
        System.out.println(a * b);
        System.out.println(a & b | a ^ ~b);
        System.out.println(a << b);
        System.out.println(a >> b);
        System.out.println(a >>> b);
        System.out.println(-a);
        System.out.println((byte) a);
        System.out.println((short) a);
        System.out.println((char) (a & 63 | 64));
        System.out.println((long) a << b);
        if (b != 0) {
            System.out.println(a / b);
            System.out.println(a % b);
        }
    }

    static void longs(long a, long b) {
        System.out.println(a + b);
        System.out.println(a * b);
        System.out.println(a / b);
        System.out.println(a % b);
        System.out.println(a >>> 7);
        System.out.println(a << b);
        System.out.println(a & b ^ -a | 1L);
        System.out.println((int) a);
        System.out.println((float) a);
        System.out.println(a < b);
        System.out.println(a >= b);
        System.out.println(a == b);
    }

    static void doubles(double a, double b) {
        System.out.println(a + b);
        System.out.println(a / b);
        System.out.println(a % b);
        System.out.println((int) a);
        System.out.println((long) b);
        System.out.println((float) a);
        System.out.println(-a);
        System.out.println(a < b);
        System.out.println(a > b);
        System.out.println(a <= b);
        System.out.println(!(a >= b));
        System.out.println(a == b);
        System.out.println(a != b);
    }

    static void floats(float a, float b) {
        System.out.println(a * b - a / b);
        System.out.println(a % b);
        System.out.println((int) a);
        System.out.println((double) a);
        System.out.println(a < b);
        System.out.println(!(a > b));
    }

    static Object choose(int n) {
        Object result = n > 0 ? "positive" : null;
        if (n > 10) result = "large";
        return result;
    }

    static void strings() {
        String s = "  Grüße, \ud83d\ude00 world\0!  ";
        System.out.println(s.trim().length());
        System.out.println(s.trim().toUpperCase());
        System.out.println(s.substring(2, 7).indexOf("ß"));
        System.out.println(s.isEmpty());
        System.out.println(s.contains("world"));
        System.out.println(s.equals("x"));
        System.out.println("x" == TITLE);
        System.out.println("numbers" == TITLE);
        System.out.println(s.hashCode());
        System.out.println(String.valueOf(3.5).concat(String.valueOf(true)));
        System.out.println(Integer.parseInt("-42") + Integer.MAX_VALUE);
        System.out.println(Math.max(3, Math.abs(-9)));
        System.out.println(Math.sqrt(2));
        System.out.println(choose(5));
        System.out.println(choose(0));
        System.out.println(choose(50));
        System.out.println(choose(50).equals("large"));
        CharSequence sequence = s;
        System.out.println(sequence.length());
    }

    public static void main(String[] args) {
        System.out.println(TITLE);
        System.out.println(total += LIMIT);
        System.out.println(fibonacci(20));
        System.out.println(calls);
        int primes = 0;
        for (int i = 0; i < 1000; i++) if (isPrime(i)) primes++;
        System.out.println(primes);
        System.out.println(nested(30));
        for (int i = -5; i < 6; i++) System.out.println(name(i));
        System.out.println(name(1000));
        System.out.println(word("one"));
        System.out.println(word("Aa"));
        System.out.println(word("BB"));
        System.out.println(word("other"));
        System.out.println(word("something"));
        System.out.println(wide(1L << 40, -7.9, 3, 123456789012L));
        integers(1234567, 13);
        integers(Integer.MIN_VALUE, -1);
        integers(-77, 0);
        longs(Long.MIN_VALUE, -1);
        longs(987654321987L, 12345);
        doubles(7.5, -2.25);
        doubles(1e300, Double.NaN);
        doubles(-0.0, 0.0);
        floats(3.3f, 1.1f);
        floats(Float.NaN, Float.POSITIVE_INFINITY);
        flag ^= true;
        letter += 2;
        small >>= 1;
        medium++;
        half *= half;
        System.out.println(flag);
        System.out.println(letter);
        System.out.println(small);
        System.out.println(medium);
        System.out.println(half);
        strings();
        System.out.println(Tools.greatest(1071, 462));
        System.out.println(Tools.Inner.VALUE);
        Tools.fail(args == null ? 1 : 0);
    }
}
