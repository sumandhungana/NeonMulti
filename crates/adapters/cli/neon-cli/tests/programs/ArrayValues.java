/** Arrays of every kind. */
public class ArrayValues {
    static int[] numbers = {3, 1, 2};
    static final String[] WORDS = {"zero", "one", null};
    static int calls;

    static int next() { return calls++; }
    static int[] get(int[] a) { System.out.print("get "); return a; }
    static int at(int i) { System.out.print("at" + i + " "); return i; }

    static String show(int[] a) {
        if (a == null) return "null";
        String s = "[";
        for (int i = 0; i < a.length; i++) s += (i > 0 ? ", " : "") + a[i];
        return s + "]";
    }

    static void sort(int[] a) {
        for (int i = 1; i < a.length; i++) {
            int x = a[i], j = i;
            for (; j > 0 && a[j - 1] > x; j--) a[j] = a[j - 1];
            a[j] = x;
        }
    }

    static int total(int... values) {
        int sum = 0;
        for (int v : values) sum += v;
        return sum;
    }

    static long[][] multiply(long[][] a, long[][] b) {
        long[][] c = new long[a.length][b[0].length];
        for (int i = 0; i < a.length; i++)
            for (int j = 0; j < b[0].length; j++)
                for (int k = 0; k < b.length; k++) c[i][j] += a[i][k] * b[k][j];
        return c;
    }

    public static void main(String[] args) {
        System.out.println(args.length + " " + show(numbers) + WORDS[1] + WORDS[2] + WORDS.length);
        sort(numbers);
        System.out.println(show(numbers) + total(numbers) + total(new int[] {4, 5}) + total(new int[0]));

        boolean[] flags = new boolean[3];
        byte[] bytes = {1, -1, 'a'};
        char[] chars = {'x', 121};
        short shorts[] = new short[2], one = 1;
        long[] longs = {1, 2L, 'c'};
        float[] floats = {1, 2.5f};
        double[] doubles = {1, 2.5f, 3L};
        String[] texts = new String[2];
        flags[1] = true;
        bytes[0] += 127;
        bytes[1]++;
        chars[1]++;
        shorts[one] = --bytes[2];
        longs[2] <<= 40;
        floats[0] /= 3;
        doubles[2]--;
        texts[0] += "x";
        texts[0] += 1 + 2;
        System.out.println(flags[0] + " " + flags[1] + " " + bytes[0] + bytes[1] + bytes[2] + " " + chars[0]
                + chars[1] + " " + shorts[0] + shorts[1] + " " + longs[2] + " " + floats[0] + " "
                + doubles[1] + doubles[2] + " " + texts[0] + texts[1]);

        int[] order = new int[4];
        get(order)[at(1)] = at(7);
        get(order)[at(2)] += at(5);
        get(order)[at(3)]++;
        System.out.println(show(order));
        int i = 0;
        order[i] = i = 2;
        order[i++] = order[i] + i++;
        System.out.println(show(order) + i);
        int[] same = order;
        same[0] = 9;
        System.out.println(order[0] + " " + (same == order) + " " + (new int[0] == new int[0]));
        order[next()] = next() + next();
        System.out.println(show(order) + (order[1] = 6) + order[1]-- + --order[1]);

        int[][] grid = new int[3][4];
        grid[1][2] = 5;
        grid[2] = new int[] {7};
        int[][] jagged = {{1}, {}, {2, 3}, null};
        int[][][] deep = new int[2][3][];
        System.out.println(grid[1][2] + grid[0].length + " " + grid[2].length + show(jagged[2])
                + show(jagged[3]) + deep[1].length + show(deep[1][2]));
        for (int[] row : jagged) {
            if (row == null) break;
            for (var x : row) {
                if (x == 2) continue;
                System.out.print(x + ";");
            }
            System.out.print("/");
        }
        System.out.println();
        long[][] f = {{1, 1}, {1, 0}}, r = f;
        for (int n = 0; n < 20; n++) r = multiply(r, f);
        System.out.println(r[0][0] + " " + r[1][1]);

        outer:
        for (String w : WORDS) {
            for (char c : "abc".toCharArray()) {
                if (w == null) break outer;
                if (c == 'b') continue outer;
                System.out.print(w + c + " ");
            }
        }
        double sum = 0;
        for (double d : numbers) sum += d / 2;
        System.out.println(sum);
        boolean[] sieve = new boolean[2000000];
        int count = 0;
        for (int n = 2; n < sieve.length; n++) {
            if (sieve[n]) continue;
            count++;
            for (long m = (long) n * n; m < sieve.length; m += n) sieve[(int) m] = true;
        }
        System.out.println(count);
    }
}
