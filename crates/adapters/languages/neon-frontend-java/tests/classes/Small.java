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
        if (n > 0) return (Runnable) () -> { };
        return null;
    }
}

class Creates {
    public static void main(String[] args) {
        System.out.println("first");
        Runnable last = () -> System.out.println();
    }
}

class Relies {
    public static void main(String[] args) {
        Never.works();
    }
}

class Never {
    static void works() {
        Runnable last = () -> { };
    }
}

class Objects extends Error {
    private final long[][] table = new long[2][3];
    int state;

    Objects(String text, int state) {
        super(new String("x").concat(text));
        this.state = state;
        table[1][2] = state;
    }

    synchronized Object get(Object other, int index) {
        try {
            Object[] all = {this, other, "text"};
            if (all[index] instanceof Objects found) return found.table[state][index];
            return ((String) all[index]).length();
        } catch (ArrayIndexOutOfBoundsException | ClassCastException e) {
            state++;
            return e.getMessage();
        } finally {
            table[0] = table[0].clone();
        }
    }

    public static void main(String[] args) {
        Objects object = new Objects("y", 1);
        for (int i = 0; i < 4; i++) {
            synchronized (object) {
                System.out.println(object.get(null, i));
            }
        }
        throw object;
    }
}
