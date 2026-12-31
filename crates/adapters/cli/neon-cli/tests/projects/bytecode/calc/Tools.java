package calc;

import java.util.function.Supplier;

final class Tools {
    static {
        System.out.println("Tools starts");
    }

    // Nothing uses this, so it does not matter that it is not supported.
    static Supplier<Object[]> unused(java.nio.file.Path path) {
        return () -> new Object[] {path};
    }

    static int greatest(int a, int b) {
        while (b != 0) {
            int rest = a % b;
            a = b;
            b = rest;
        }
        return a;
    }

    static int fail(int divisor) {
        System.out.println("before");
        return 1 / divisor;
    }

    static class Inner {
        static int VALUE = 6;
        static {
            for (int i = 0; ; i++) {
                VALUE += i;
                if (i == 5) break;
            }
            VALUE *= 2;
        }
    }
}
