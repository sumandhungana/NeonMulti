import java.util.*;

/** Runs out of memory, which programs can handle when they create a large array. */
public class OutOfMemory {
    static String create(int length) {
        String before = "length " + length;
        try {
            return before + " works " + new long[length].length;
        } catch (OutOfMemoryError | NegativeArraySizeException e) {
            return before + " " + e;
        }
    }
    public static void main(String[] args) {
        for (int length : new int[] {5, 2_000_000, 100_000_000, Integer.MAX_VALUE, -3}) System.out.println(create(length));
        try { int[][] a = new int[3][100_000_000]; System.out.println(a.length); } catch (OutOfMemoryError e) { System.out.println(e.getMessage()); }
        List<int[]> all = new ArrayList<>();
        try {
            while (true) all.add(new int[1 << 21]);
        } catch (OutOfMemoryError e) {
            int count = all.size();
            all = null;
            System.out.println((count > 5) + " " + (count < 25) + " " + new int[1 << 22].length);
        }
        byte[] text = new byte[90_000_000]; System.out.println(text.length);
        throw new OutOfMemoryError("at the end");
    }
}
