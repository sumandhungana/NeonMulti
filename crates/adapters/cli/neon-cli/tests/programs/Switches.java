/** Every form of switch. */
public class Switches {
    static final int TWO = 2;

    static void old(int n) {
        System.out.print(n + ":");
        switch (n) {
            case 0:
                System.out.print(" zero");
            case 1:
                System.out.print(" one");
                break;
            default:
                System.out.print(" default");
            case TWO:
            case TWO + 1: {
                System.out.print(" two-three");
                break;
            }
            case -5:
                int x = 9;
                System.out.print(" " + x);
                break;
            case 6:
                x = n;
                if (n > 5) x++;
                System.out.println(" " + x);
                return;
        }
        System.out.println(" end");
    }

    static int days(int month, boolean leap) {
        return switch (month) {
            case 4, 6, 9, 11 -> 30;
            case 2 -> {
                if (leap) yield 29;
                yield 28;
            }
            default -> 31;
        };
    }

    static int nested(int a, int b) {
        int result = 0;
        outer:
        for (int i = 0; i < 6; i++) {
            switch (i) {
                case 1 -> { continue; }
                case 4 -> { break outer; }
                default -> result += switch (a) {
                    case 1:
                        for (int k = 0; ; k++) if (k * k > b) yield k;
                    case 2:
                        result *= 2;
                    default:
                        yield switch (b) { case 0 -> 100; default -> b + i; };
                };
            }
            result++;
        }
        return result;
    }

    public static void main(String[] args) {
        for (int n = -6; n < 8; n++) old(n);
        for (int m = 1; m <= 12; m++) System.out.print(days(m, m > 1) + " ");
        System.out.println(days(2, false));
        System.out.println(nested(1, 10) + " " + nested(2, 0) + " " + nested(3, 5));

        char grade = 'B';
        switch (grade) {
            case 'A' -> System.out.println("top");
            case 'B', 'C' -> System.out.println("good");
        }
        byte small = -1;
        switch (small) { case -1: System.out.println("minus one"); }

        int n = 3, one = 1;
        System.out.println("" + switch (one) { case 1 -> 'x'; default -> 97; });
        System.out.println("" + switch (one) { case 1 -> 'x'; default -> n; });
        System.out.println("" + switch (one) { case 1 -> 1; case 2 -> 2f; default -> 3L; });
        double wide = switch (one) { case 1 -> 16777217; default -> 1f; };
        double narrow = (double) switch (one) { case 1 -> 16777217; default -> 1f; };
        System.out.println(wide + " " + narrow);
        byte tiny = switch (one) { case 1 -> 5; default -> 'a'; };
        System.out.println(tiny + Math.max(1, switch (one) { case 1 -> 10; default -> 20; }));
        System.out.println(switch (one) { default -> true; });
    }
}
