/** Which expressions are constant decides the type of `?:` and what is reachable. */
public class Constants {
    static int one() { return 1; }

    static int endless() {
        final boolean always = !false && 1.5 < 2;
        while (always) {
            if (one() == 1) return 5;
        }
    }

    public static void main(String[] args) {
        final int letter = 'z';
        int variable = 'z';
        boolean yes = one() == 1;
        System.out.println(yes ? 'x' : letter);
        System.out.println(yes ? 'x' : variable);
        System.out.println(yes ? 'x' : (true ? 98 : 99));
        System.out.println(yes ? 'x' : (int) 9.75e1);
        System.out.println(yes ? 'x' : 65536);
        final byte small = 7;
        byte sum = small + 1;
        short narrow = (short) 70000;
        char next = letter + 1;
        System.out.println(sum + " " + narrow + " " + next + " " + endless());
        final double tie = 2982616.25f;
        System.out.println((float) tie + " " + 7 / 2 * 2.0 + " " + (0.0 / 0.0 != 0.0 / 0.0));
    }
}
