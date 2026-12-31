// The source code of the class files here. To create them again:
//
//     javac --release 21 Small.java

public class Small {
    static final long LIMIT = 5L;
    static double sum = Math.sqrt(16);

    static int count(int n, long limit) {
        int steps = 0;
        while (n != 1) {
            if (++steps > limit) return -1;
            n = n % 2 == 0 ? n / 2 : 3 * n + 1;
        }
        return steps;
    }

    static String name(int n, String other) {
        switch (n) {
            case 1: case 2: return "few";
            case 300: other = other.trim();
            default: return other;
        }
    }

    public static void main(String[] args) {
        for (int i = 1; i < 10; i++) sum += count(i, LIMIT);
        System.out.println(sum);
        System.out.println(name((int) sum, " many "));
        // What this does not reach may be unsupported.
        if (sum < 0) Partly.supported(1);
    }
}

class Partly {
    static Object supported(int n) {
        if (n > 0) return new Object();
        return null;
    }
}

class Creates {
    public static void main(String[] args) {
        System.out.println("first");
        System.out.println(new Object());
    }
}

class Relies {
    public static void main(String[] args) {
        Never.works();
    }
}

class Never {
    static void works() {
        throw new Error();
    }
}
