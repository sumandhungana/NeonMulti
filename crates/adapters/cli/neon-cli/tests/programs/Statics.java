/** Static fields and the order in which Java initializes classes. */
public class Statics {
    static int counter;
    static long total = 10;
    static final int LIMIT = Other.BASE * 2;
    static int early = readLate();
    static int late = 5;
    static double ratio = LIMIT / 8.0;
    static char letter = 'a';
    static boolean flag;

    static int readLate() {
        System.out.println("late is still " + late);
        return late + 1;
    }

    static int trace(int value) {
        System.out.println("argument " + value);
        return value;
    }

    static int recurse(int n) {
        counter++;
        return n == 0 ? counter : recurse(n - 1);
    }

    public static void main(String[] args) {
        System.out.println(early + " " + late + " " + ratio + " " + letter + " " + flag);
        System.out.println(recurse(4) + " " + counter);
        total += counter++ + ++counter;
        letter += 2;
        letter++;
        flag |= total > 20;
        System.out.println(total + " " + counter + " " + letter + " " + flag);
        int late = 1;
        Statics.late = late + Statics.late * 2;
        System.out.println(late + " " + Statics.late);

        System.out.println("constant " + Other.BASE);
        System.out.println("before Other");
        System.out.println(Other.twice(trace(4)));
        System.out.println("before Third");
        Third.value = trace(7);
        System.out.println(Third.value + " " + Third.copy);
        System.out.println("before Fourth");
        Fourth.value += trace(1);
        System.out.println(Fourth.value);
        System.out.println(Simple.value++ + Simple.value);
        System.out.println(CycleA.a + " " + CycleB.b);
    }
}

class Other {
    static final int BASE = 21;
    static int factor = init();

    static int init() {
        System.out.println("Other starts");
        return 2;
    }

    static int twice(int n) { return n * factor; }
}

class Third {
    static int value = Statics.trace(100);
    static int copy = value + 1;
}

class Fourth {
    static int value = Statics.trace(200);
}

class Simple {
    static int value = 3;
}

class CycleA {
    static int a = CycleB.b + 1;
}

class CycleB {
    static int b = CycleA.a + 10;
}
