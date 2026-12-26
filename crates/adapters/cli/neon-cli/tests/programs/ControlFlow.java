public class ControlFlow {
    static boolean trace(int id, boolean value) {
        System.out.print("[" + id + "]");
        return value;
    }

    static int classify(int n) {
        if (n < 0) {
            return -1;
        } else if (n == 0) {
            return 0;
        } else {
            return 1;
        }
    }

    static int collatz(long n) {
        int steps = 0;
        while (n != 1) {
            n = n % 2 == 0 ? n / 2 : 3 * n + 1;
            steps++;
        }
        return steps;
    }

    static int firstDivisor(int n) {
        for (int i = 2; ; i++) {
            if (n % i == 0) return i;
        }
    }

    static int swaps(int n) {
        int a = 1, b = 2, c = 3;
        for (int i = 0; i < n; i++) {
            int t = a;
            a = b;
            b = c;
            c = t;
        }
        return a * 100 + b * 10 + c;
    }

    static boolean isEven(int n) { return n == 0 || isOdd(n - 1); }
    static boolean isOdd(int n) { return n != 0 && isEven(n - 1); }

    public static void main(String[] args) {
        System.out.println(classify(-5) + classify(0) + classify(9));
        System.out.println(collatz(27) + " " + firstDivisor(91) + " " + swaps(4));
        System.out.println(isEven(10) + " " + isOdd(10));

        System.out.println(trace(1, false) && trace(2, true));
        System.out.println(trace(3, true) || trace(4, true));
        System.out.println(trace(5, true) & trace(6, false) | trace(7, true) ^ trace(8, true));
        System.out.println(trace(9, true) ? 1 : 2);

        outer:
        for (int i = 0; i < 5; i++) {
            for (int j = 0; j < 5; j++) {
                if (j == 3) continue outer;
                if (i == 3) break outer;
                if ((i + j) % 2 == 0) continue;
                System.out.print(i + "" + j + " ");
            }
        }
        System.out.println();

        int n = 0;
        do {
            n += 3;
            if (n == 6) continue;
            if (n > 20) break;
        } while (n % 5 != 0);
        System.out.println(n);

        int x = 5;
        int y = x++ + ++x * x-- - --x;
        System.out.println(x + " " + y);
        x += x++ * 2 + x;
        System.out.println(x);
        x = y = 7;
        x <<= y -= 4;
        System.out.println(x + " " + y);

        int k = 0;
        boolean found = false;
        while (!found && k < 100) {
            found = (k = k + 7) % 5 == 0;
        }
        System.out.println(k + " " + found);

        for (int i = 0, j = 10; i < j; i += 2, j--) {
            System.out.print(i * j + ",");
        }
        System.out.println();

        int late;
        if (k > 3) late = 1; else late = 2;
        System.out.println(late);
        int looped;
        while (true) {
            if (k-- < 0) {
                looped = k;
                break;
            }
        }
        System.out.println(looped);
        { int scoped = 1; System.out.println(scoped); }
        { int scoped = 2; System.out.println(scoped); }
        for (;;) { break; }
        ;
    }
}
