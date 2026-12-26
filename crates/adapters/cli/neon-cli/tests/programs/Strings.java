/** Text: literals, joining, comparison and the supported methods. */
public class Strings {
    static final String NAME = "Neon" + "Multi" + 1 + 'x' + true;
    static String greeting = "Hello";
    static String nothing;

    static String describe(String s) {
        return s == null ? "nothing" : "'" + s + "' (" + s.length() + ")";
    }

    static String trace(String s) {
        System.out.print("<" + s + ">");
        return s;
    }

    static int kind(String s) {
        switch (s) {
            case "one": case "eins": return 1;
            case "two": return 2;
            case "Neon" + "Multi": return 3;
            default: return -1;
        }
    }

    static void search(String s, String t) {
        System.out.println(s.indexOf(t) + " " + s.lastIndexOf(t) + " " + s.contains(t) + " "
                + s.startsWith(t) + " " + s.endsWith(t) + " " + s.indexOf(t, 2) + " "
                + s.lastIndexOf(t, 2) + " " + s.replace(t, "<>") + " " + s.compareTo(t) + " "
                + s.equals(t) + " " + s.equalsIgnoreCase(t));
    }

    public static void main(String[] args) {
        System.out.println(NAME + " " + greeting + " " + nothing);
        System.out.println(describe(NAME) + describe(null) + describe(""));
        String s = "a";
        s += 1;
        s += 'b';
        s += 2.5 + 1;
        s += null;
        s += s;
        System.out.println(s);
        System.out.println("" + 1 + 2 + (1 + 2) + 'c' + (char) ('c' + 1) + 1L + 1.0f + -0.0 + false);
        System.out.println(1 + 2 + "x" + null + s.length());
        String t = trace("p") + trace("q");
        System.out.println(t += trace("r") + (t = "z"));

        System.out.println(("ab" == "a" + "b") + " " + (NAME == "NeonMulti1xtrue"));
        String a = "a";
        System.out.println((a + "b" == "ab") + " " + (a + "b").equals("ab") + " " + ("" + a == a));
        System.out.println((nothing == null) + " " + "x".equals(null) + " " + (a != null));

        System.out.println(kind("eins") + " " + kind("two") + " " + kind(NAME.substring(0, 9)) + " " + kind(""));
        String word = switch (a) { case "a" -> "first"; case "b" -> null; default -> "other"; };
        System.out.println(word);

        search("abcabc", "c");
        search("abcabc", "bca");
        search("abcabc", "");
        search("", "x");
        search("ABC", "abc");
        search("aaa", "aa");
        String u = "  Hello, World\t";
        System.out.println(u.trim() + "|" + u.strip() + "|" + u.isBlank() + "|" + u.isEmpty());
        System.out.println(u.toUpperCase() + u.toLowerCase() + u.charAt(2) + u.indexOf('o') + u.lastIndexOf('o'));
        System.out.println(u.replace('l', 'L') + u.substring(4) + u.substring(4, 6) + u.hashCode());
        System.out.println("ab".repeat(3) + "x".repeat(0) + "Stra\u00dfe".toUpperCase() + "\u03a3\u0391\u03a3".toLowerCase());
        System.out.println("x".concat("y").concat("") + String.valueOf(3.5f) + String.valueOf('c') + String.valueOf(true));
        char[] chars = "hello".toCharArray();
        chars[0] = 'j';
        System.out.println(String.valueOf(chars) + chars.length);
        System.out.println(chars);
        System.out.println("\ud83d\ude00".length() + "\ud83d\ude00" + "a\ud83d\ude00b".indexOf(0x1f600));
        System.out.print("\ud83d");
        System.out.print('\ude00');
        System.out.println("\ud83d|");

        System.out.println(Integer.parseInt("-42") + Integer.parseInt("+7") + Long.parseLong("-9223372036854775808"));
        System.out.println(Integer.parseInt("-2147483648") + " " + Double.parseDouble(" 1.5e3 ") + " " + Double.parseDouble("-Infinity"));
        System.out.println(Integer.toBinaryString(10) + " " + Integer.toHexString(-1) + " " + Long.toHexString(-255L) + " " + Integer.toOctalString(8) + " " + Integer.toBinaryString(0));
        System.out.println(Boolean.parseBoolean("TRUE") + " " + Character.isDigit('5') + " " + Character.isDigit('x') + " " + Character.toUpperCase('q') + Character.isWhitespace(' '));
        greeting = greeting + "!";
        Strings.greeting += greeting.length();
        System.out.println(greeting.toLowerCase().length() + Strings.greeting);
    }
}
