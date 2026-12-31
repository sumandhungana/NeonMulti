import java.io.*;
import java.nio.charset.*;
import java.util.*;
import java.util.function.*;
import java.util.regex.*;
import java.util.stream.*;

public class TextClasses {
    static class Letters implements CharSequence {
        private final int from, to;
        Letters(int from, int to) { this.from = from; this.to = to; }
        public int length() { return to - from; }
        public char charAt(int index) { return (char) ('a' + from + index); }
        public CharSequence subSequence(int start, int end) { return new Letters(from + start, from + end); }
        @Override public String toString() { return new StringBuilder(this).append("").toString(); }
    }
    static int vowels(CharSequence text) {
        int count = 0;
        for (int i = 0; i < text.length(); i++) if ("aeiou".indexOf(text.charAt(i)) >= 0) count++;
        return count;
    }
    static String kind(Object o) {
        return switch (o) {
            case String s -> "string " + s;
            case CharSequence c when c.isEmpty() -> "empty";
            case CharSequence c -> "sequence " + c.length();
            default -> "other";
        };
    }
    static void fails(Runnable action) {
        try {
            action.run();
            System.out.println("no exception");
        } catch (RuntimeException e) {
            System.out.println(e.getClass().getName() + (e instanceof NullPointerException ? "" : ": " + e.getMessage()));
        }
    }
    static String hex(byte[] bytes) {
        StringBuilder text = new StringBuilder();
        for (byte b : bytes) text.append(Integer.toHexString(b & 255)).append(' ');
        return text.toString();
    }
    static int hash(String text) { return text.length() * 31 + text.hashCode(); }

    public static void main(String[] args) throws Exception {
        CharSequence[] all = {"banana", new StringBuilder("aeiou"), new StringBuffer("xyz"), new Letters(0, 10), ""};
        for (CharSequence c : all) {
            System.out.println(c + " " + c.length() + " " + vowels(c) + " " + kind(c) + " " + c.isEmpty() + " " + c.chars().sum() + " " + (c instanceof Comparable<?>));
            if (c.length() > 2) System.out.println(c.subSequence(1, 3) + "|" + "xbananax".contains(c) + "|" + "banana".contentEquals(c));
        }
        System.out.println(CharSequence.compare("abc", new Letters(0, 5)) + " " + CharSequence.compare("b", "a"));
        System.out.println(String.join(new StringBuilder("-"), "a", new Letters(1, 3), null, new StringBuffer("d")));
        System.out.println(String.join("/", List.of("x", "y")) + String.join(",", Arrays.asList(new StringBuilder("p"), "q")));
        System.out.println("a.b.c".replace(".", new StringBuilder("--")) + " " + "aXbX".replace(new Letters(0, 1), "?"));
        System.out.println(Stream.of("a", "b").collect(Collectors.joining(", ", "[", "]")) + Stream.of(new Letters(0, 2), new Letters(5, 8)).collect(Collectors.joining("+")));
        Predicate<String> contains = "banana"::contains;
        System.out.println(contains.test("nan") + " " + List.of("an", "q").stream().map("banana"::contains).toList());
        StringJoiner joiner = new StringJoiner(new StringBuilder(";"), "<", ">").add("a").add(new Letters(1, 4));
        System.out.println(joiner + " " + joiner.length());

        StringBuilder builder = new StringBuilder();
        System.out.println(builder.capacity() + " " + builder.append("0123456789abcdefg").capacity() + " " + new StringBuilder("ab").capacity());
        builder.append(new Letters(0, 5), 1, 3).append((CharSequence) null).append(new char[] {'x', 'y'}).append((CharSequence) null, 0, 2).insert(2, new Letters(3, 5)).insert(0, new char[] {'(', ')'});
        System.out.println(builder + " " + builder.codePointAt(3) + " " + builder.lastIndexOf("e", 10) + " " + builder.compareTo(new StringBuilder("(")));
        fails(() -> new StringBuilder().append("abc", 2, 5));
        fails(() -> new StringBuffer("abc").charAt(3));
        fails(() -> new StringBuffer("abc").deleteCharAt(-1));
        fails(() -> new StringBuffer("abc").insert(9, 1));
        StringBuffer buffer = new StringBuffer(4);
        buffer.append(1).append('c').append(2L).append(1.5).append(2.5f).append(true).append("s").append((Object) null).append(new char[] {'q'}).append(new StringBuffer("r")).append(new StringBuilder("t"));
        System.out.println(buffer + " " + buffer.length() + " " + buffer.indexOf("true") + " " + buffer.lastIndexOf("t") + " " + buffer.capacity());
        buffer.reverse().insert(0, 7).insert(1, "ab").insert(2, 'z').delete(3, 6).replace(0, 2, "REPLACED").setCharAt(0, 'r');
        buffer.setLength(12);
        System.out.println(buffer + " " + buffer.substring(8) + " " + buffer.substring(2, 5) + " " + buffer.subSequence(0, 3) + " " + new String(buffer) + new String(new StringBuilder("!")));
        System.out.println(new StringBuffer("a").compareTo(new StringBuffer("b")) + " " + new StringBuffer("a").equals(new StringBuffer("a")));

        Matcher matcher = Pattern.compile("(\\w)(\\d+)").matcher(new StringBuilder("a1 b22 c333 end"));
        StringBuffer replaced = new StringBuffer("> ");
        while (matcher.find()) matcher.appendReplacement(replaced, "$2$1" + (matcher.group(2).length() == 2 ? "\\$" : ""));
        System.out.println(matcher.appendTail(replaced));
        System.out.println(Pattern.matches("[a-j]+", new Letters(0, 10)) + " " + Arrays.toString(Pattern.compile("b").split(new StringBuffer("abcbd"))));
        StringWriter writer = new StringWriter();
        writer.append("abc").append(new Letters(3, 6)).append("0123", 1, 3).append('!');
        System.out.println(writer + " " + writer.getBuffer().length());
        System.out.append("printed ").append("0123", 1, 2).append(new StringBuilder("\n"));

        String text = "h\u00e9llo \u20ac \ud83d\ude00 \ud800x";
        for (Charset charset : new Charset[] {StandardCharsets.UTF_8, StandardCharsets.US_ASCII, StandardCharsets.ISO_8859_1, StandardCharsets.UTF_16, StandardCharsets.UTF_16BE, StandardCharsets.UTF_16LE}) {
            byte[] bytes = text.getBytes(charset);
            String back = new String(bytes, charset);
            System.out.println(charset + " " + hex(bytes) + bytes.length + " " + back.length() + " " + hash(back) + " " + back.equals(text) + " " + "".getBytes(charset).length);
        }
        System.out.println(text.getBytes().length + " " + new String("abc".getBytes("UTF-8"), "utf8") + new String(new byte[] {65, 66, 67, 68}, 1, 2) + new String(new byte[] {65, 66, 67}, 1, 2, "ASCII") + new String(new byte[] {65, 66, 67}, 0, 1, StandardCharsets.UTF_8));
        System.out.println(Charset.forName("utf-8") == StandardCharsets.UTF_8 ? Charset.defaultCharset().name() : "different");
        fails(() -> new String(new byte[3], 2, 2));
        // Bytes at random, most of which are not valid, must become the same text.
        Random random = new Random(5);
        int[] interesting = {0x41, 0x80, 0xbf, 0xc0, 0xc2, 0xdf, 0xe0, 0xa0, 0x9f, 0xed, 0xef, 0xf0, 0x90, 0x8f, 0xf4, 0xf5, 0xff, 0xd8, 0xdc, 0xfe, 0x00};
        for (Charset charset : new Charset[] {StandardCharsets.UTF_8, StandardCharsets.US_ASCII, StandardCharsets.UTF_16, StandardCharsets.UTF_16BE, StandardCharsets.UTF_16LE}) {
            long sum = 0;
            for (int i = 0; i < 20000; i++) {
                byte[] bytes = new byte[random.nextInt(9)];
                for (int k = 0; k < bytes.length; k++) bytes[k] = (byte) interesting[random.nextInt(interesting.length)];
                sum = sum * 31 + hash(new String(bytes, charset));
            }
            System.out.println(charset + " " + sum);
        }

        Base64.Encoder encoder = Base64.getEncoder();
        for (String s : new String[] {"", "a", "ab", "abc", "hello, world?>"}) {
            String encoded = encoder.encodeToString(s.getBytes());
            System.out.println(encoded + " " + encoder.withoutPadding().encodeToString(s.getBytes()) + " " + Base64.getUrlEncoder().encodeToString(s.getBytes()) + " " + new String(Base64.getDecoder().decode(encoded)));
        }
        byte[] data = new byte[100];
        random.nextBytes(data);
        System.out.println(Base64.getMimeEncoder().encodeToString(data).replace("\r\n", "|"));
        System.out.println(Arrays.equals(data, Base64.getMimeDecoder().decode(Base64.getMimeEncoder().encode(data))) + " " + Arrays.equals(data, Base64.getUrlDecoder().decode(Base64.getUrlEncoder().encode(data))));
        for (String s : new String[] {"a", "ab=c", "abc*", "YQ==x", "YQ=", "=abc", "YWJjZA", "YWJjZ", "YQ", "-_", "Y Q=="}) {
            fails(() -> System.out.print(hex(Base64.getDecoder().decode(s))));
            fails(() -> System.out.print(hex(Base64.getMimeDecoder().decode(s))));
        }

        UUID id = new UUID(0x123456789abcdef0L, 0x8edcba9876543210L);
        System.out.println(id + " " + id.hashCode() + " " + id.version() + " " + id.variant() + " " + id.equals(UUID.fromString(id.toString().toUpperCase())) + " " + UUID.fromString("1-2-3-4-5"));
        UUID other = UUID.randomUUID();
        System.out.println(other.version() + " " + other.variant() + " " + other.toString().length() + " " + other.equals(UUID.fromString(other.toString())) + " " + other.equals(UUID.randomUUID()) + " " + id.compareTo(new UUID(-1, 0)) + " " + new UUID(1, 2).compareTo(new UUID(1, 3)));
        for (String s : new String[] {"x", "1-2-3-4", "1-2-3-4-5-6", "1-2-3-4-g", "00000000-0000-0000-0000-0000000000000", "g0000000-0000-0000-0000-000000000000"}) {
            fails(() -> UUID.fromString(s));
        }
        java.security.SecureRandom secure = new java.security.SecureRandom();
        int number = secure.nextInt(10);
        System.out.println(number >= 0 && number < 10 && secure.nextLong() != secure.nextLong());
    }
}
