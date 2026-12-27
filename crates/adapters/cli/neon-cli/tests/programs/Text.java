import java.io.*;
import java.util.*;
import java.util.regex.*;

/** Formatting, regular expressions, text blocks, resources and random numbers. */
public class Text {
    static String attempt(Runnable r) { try { r.run(); return "ok"; } catch (RuntimeException e) { return e.toString().replace("\r", ""); } }
    static void f(String format, Object... a) { System.out.print("[" + String.format(format, a) + "]"); }
    static void s(String text, String pattern) { System.out.print(pattern + Arrays.toString(text.split(pattern)) + Arrays.toString(text.split(pattern, -1)) + Arrays.toString(text.split(pattern, 2)) + " "); }
    static void find(String pattern, String text) {
        Matcher m = Pattern.compile(pattern).matcher(text);
        System.out.print("/" + pattern + "/ " + text.matches(pattern) + ":");
        while (m.find()) { System.out.print(m.start() + "-" + m.end() + "'" + m.group() + "'"); for (int i = 1; i <= m.groupCount(); i++) System.out.print("," + m.group(i)); System.out.print(";"); }
        System.out.println();
    }
    static class Resource implements AutoCloseable {
        final String name; final boolean fails;
        Resource(String name, boolean fails) { this.name = name; this.fails = fails; System.out.print("open " + name + " "); }
        public void close() throws IOException { System.out.print("close " + name + " "); if (fails) throw new IOException("close " + name); }
    }
    static int use(int n) throws IOException {
        for (int i = 0; ; i++) {
            try (Resource a = new Resource("a" + i, false); Resource b = n == 9 ? null : new Resource("b" + i, n == 2)) {
                if (n == 0) return i;
                if (n == 1 && i == 0) continue;
                if (n == 1) break;
                if (n >= 3) throw new IllegalStateException("body");
            } catch (IOException e) { System.out.print("caught " + e.getMessage() + " "); return -2; }
            finally { System.out.print("finally "); }
        }
        return -1;
    }

    public static void main(String[] args) throws Exception {
        f("%d %5d|%-5d|%05d|%+d|%,d|%(d|% d", 1, 42, 42, 42, 7, 1234567, -8, 9); f("%x %X %#x %o %08x %x %x %x", 255, 255, 255, 8, 48879, -1, (byte) -1, -1L); f("%,d %,d %(,d %+,d %012d %,012d", 999, -1000, -1234567, 1000000L, -42, 1234567);
        System.out.println();
        f("%s %10s|%-10s|%.2s|%S|%s|%s", "a", "right", "left", "cut", "up", null, List.of(1)); f("%c%c%C%5c|%c", 'x', 65, 'y', 'z', 0x1f600); f("%b %B %b %5b|%b", true, false, null, "x", 0); f("%h %h %%%n", "hi", 42); f("%2$s %1$s %s %s %<s", "a", "b"); f("%-6b|%6.2s|", true, "abc");
        System.out.println();
        for (double d : new double[] {0, 1, -1.5, 3.14159265, 0.15, 0.25, 0.35, 2.5, 1234567.891, 1e10, 1.0E-5, 9.995, 99.99999, 0.0005, 123456789012345.678, 1e300 * 1e10, 0.0 / 0, -0.0, 5e-324, 0.1 + 0.2})
            f("%f %.0f %.1f %.2f %10.3f|%-10.1f|%e %.2e %g %.3g %,.2f %+.1f %08.2f", d, d, d, d, d, d, d, d, d, d, d, d, d);
        System.out.println(); f("%.3f %s %.1f", 1.1f, 1.1f, 2.25f); f("%(.2f %(,.1f", -3.456, -12345.67); System.out.printf("%s-%d%n", "printf", 5).printf("again%n"); System.out.println("%d items".formatted(3) + String.format("none"));
        System.out.println(attempt(() -> f("%d", "x")) + attempt(() -> f("%d")) + attempt(() -> f("%q", 1)) + attempt(() -> f("%.2d", 1)) + attempt(() -> f("%f", 1)) + attempt(() -> f("%-d", 1)) + attempt(() -> f("%c", "s")) + attempt(() -> f("%")) + attempt(() -> f("%s %s", 1)));

        s("a,b,,c,,", ","); s("  two  words ", " "); s(" x  y\tz ", "\\s+"); s("abc", ""); s("a|b|c", "\\|"); s("1;2,3 4", "[;, ]"); s("", ","); s("none", ","); s("aXbXc", "(?:X)"); s("2024-01-15T10", "[-T]"); s(",a", ","); s("boo:and:foo", "o");
        System.out.println();
        find("a*b", "aaab b ab"); find("(\\w+)@(\\w+)\\.com", "me@site.com, you@other.com"); find("(a|ab)(c|bcd)(d*)", "abcd"); find("^\\d{3}-\\d{4}$", "555-1234"); find("x{2,3}?", "xxxxx"); find("x{2,}", "xxxxx x xx"); find("(?:ab)+", "ababxab"); find("(ab)*", "ababx"); find("[^aeiou\\s]+", "hello world"); find("\\bfoo\\b", "foo food foo"); find("(\\w)\\1", "hello book"); find(".*?,", "a,b,c"); find("(a+)+b", "aaaaaaaaaaaac"); find("((a)|(b))+", "abab"); find("q(?=u)", "quit qat"); find("q(?!u)", "quit qat"); find("[a-c&&[^b]]", "abcabc"); find("[\\d.]+|\\p{Upper}", "3.14 Pi A"); find("a|b|", "ab"); find("(?<year>\\d+)-(?<m>\\d+)", "2024-05"); find("\\Qa.b\\E", "a.b axb"); find("[]a]", "]a"); find("a.c", "a\nc abc"); find("(x+x+)+y", "xxxxxxxxxy"); find("[+-]?\\d+(\\.\\d+)?", "-1.5 +2 3."); find("\\$\\{(\\w+)\\}", "a ${b} ${c}"); find("a++b|a", "aaab aa"); find("$", "a\n");
        System.out.println("a1b22c".replaceAll("\\d+", "#") + "John Smith".replaceAll("(\\w+) (\\w+)", "$2, $1") + "aaa".replaceFirst("a", "b") + "x.y.z".replaceAll(".", "-") + "x.y".replace(".", "$1") + "abc".replaceAll("", "-") + "a$b".replaceAll("\\$", Matcher.quoteReplacement("$$")) + "2024-05".replaceAll("(?<y>\\d+)-(\\d+)", "${y}/$2") + "tel".replaceAll("t(x)?", "[$1]"));
        Matcher m = Pattern.compile("(?<k>\\w+)=(\\d+)").matcher("a=1;bb=22"); m.find(); System.out.print(m.group("k") + m.start(2) + m.end() + m.find(4) + m.group(2) + m.lookingAt() + m.matches() + attempt(() -> m.group()));
        System.out.println(Pattern.compile("HeLLo", Pattern.CASE_INSENSITIVE).matcher("say hello").find() + "" + Pattern.compile("^b", Pattern.MULTILINE).matcher("a\nb").find() + Pattern.compile("a.b", Pattern.DOTALL).matcher("a\nb").matches() + attempt(() -> Pattern.compile("(a")) + attempt(() -> Pattern.compile("a)")) + attempt(() -> Pattern.compile("[a")) + attempt(() -> Pattern.compile("*a")) + attempt(() -> "a".replaceAll("a", "$1")));

        String block = """
            {
              "name": "neon",\t"x": \
            joined   
                deep\s\s
              quote \""" "ok"
            }
            """, flat = """
            no end""";
        System.out.print(block); System.out.println(flat + flat.length() + block.length());
        for (int i : new int[] {0, 1, 2, 3, 9}) { try { System.out.println(use(i)); } catch (IllegalStateException e) { System.out.println(e + "" + Arrays.toString(e.getSuppressed())); } }
        try (Resource a = new Resource("x", true); Resource b = new Resource("y", true)) { throw new Exception("main"); } catch (Exception e) { System.out.println(e + Arrays.toString(e.getSuppressed())); }
        Resource shared = new Resource("s", false); try (shared) { System.out.print(shared.name); } System.out.println();

        Random r = new Random(42); StringBuilder b = new StringBuilder(); for (int i = 0; i < 5; i++) b.append(r.nextInt()).append(' ').append(r.nextInt(100)).append(' ').append(r.nextInt(64)).append(' ').append(r.nextInt(5, 9)).append(' ').append(r.nextLong()).append(' ').append(r.nextDouble()).append(' ').append(r.nextFloat()).append(' ').append(r.nextBoolean()).append(' '); System.out.println(b);
        List<Integer> deck = new ArrayList<>(); for (int i = 0; i < 12; i++) deck.add(i); Collections.shuffle(deck, new Random(7)); double p = Math.random(); System.out.println(deck + "" + (p >= 0 && p < 1) + (System.nanoTime() <= System.nanoTime()) + (System.currentTimeMillis() > 1700000000000L));
        System.out.println(Integer.toString(255, 16) + Integer.toString(-255, 2) + Integer.parseInt("-ff", 16) + Long.parseLong("zz", 36) + Integer.bitCount(-1) + attempt(() -> Integer.parseInt("12", 2)) + attempt(() -> Math.addExact(Integer.MAX_VALUE, 1)) + attempt(() -> Math.multiplyExact(1L << 62, 4L)) + Math.toIntExact(5L) + "aB".compareToIgnoreCase("Ab") + "a".compareToIgnoreCase("C") + "[" + "  x ".stripLeading() + "|" + "  x ".stripTrailing() + "]");
        System.out.println("" + Character.isLetter('a') + Character.isLetter('1') + Character.isLetterOrDigit('_') + Character.isUpperCase('Q') + Character.isLowerCase('Q') + Character.isLetter('\u00e9') + Character.getNumericValue('7') + Character.getNumericValue('f') + Character.getNumericValue('-'));
        Scanner in = new Scanner("12 word 3.5 true\nrest of line\n\n1,234 x\n99999999999 last");
        System.out.print(in.nextInt() + in.next() + in.nextDouble() + in.nextBoolean() + "[" + in.nextLine() + "][" + in.nextLine() + "][" + in.nextLine() + "]" + in.nextInt() + in.hasNextInt() + attempt(in::nextInt) + in.next() + attempt(in::nextInt) + in.nextLong() + in.hasNextLine() + in.nextLine() + in.hasNext() + in.hasNextLine() + attempt(in::next) + attempt(in::nextLine));
        in.close(); System.out.println(attempt(in::next)); BufferedReader reader = new BufferedReader(new StringReader("one\r\ntwo\n\nfour")); String line; while ((line = reader.readLine()) != null) System.out.print("<" + line + ">"); System.out.println();
        System.err.println("to standard error"); System.err.printf("%d%n", 5); PrintStream out = System.out; out.println(1.5); out.print('c'); out.println(new char[] {'o', 'k'}); System.out.flush();
        if (args.length == 0) System.exit(0); System.out.println("never");
    }
}
