/** StringBuilder and new String. */
public class Builder {
    public static void main(String[] args) {
        StringBuilder b = new StringBuilder();
        for (int i = 0; i < 20; i++) b.append(i).append(',');
        b.setLength(b.length() - 1);
        System.out.println(b + " " + b.length() + b.charAt(3));
        System.out.println(new StringBuilder("abc").append(1.5).append(2.5f).append(3L).append(true).append((String) null)
                .append(new char[] {'x', 'y'}).append(b.length() > 3 ? "z" : "").append(new StringBuilder("sb")));
        b = new StringBuilder("hello world");
        System.out.println(b.reverse() + "|" + b.reverse().insert(0, "<").insert(6, 42).insert(b.length(), '>'));
        System.out.println(b.delete(0, 3).deleteCharAt(0).replace(1, 3, "[...]").replace(9, 99, "!"));
        b.setCharAt(0, 'Q');
        System.out.println(b.indexOf(".") + " " + b.lastIndexOf(".") + " " + b.indexOf(".", 4) + b.substring(3) + b.substring(1, 4) + b.isEmpty());
        System.out.println(new StringBuilder("a\ud83d\ude00b\ud83d").reverse().length() + "" + new StringBuilder("a\ud83d\ude00b").reverse());
        StringBuilder same = b;
        System.out.println("" + b + b.append("+") + (same == b) + new StringBuilder("ab").compareTo(new StringBuilder("b")));
        String s = new String("x"), t = new String(new char[] {'x'});
        System.out.println((s == "x") + " " + s.equals(t) + new String().length() + new String("ab").charAt(1));
        StringBuilder big = new StringBuilder(0);
        for (int i = 0; i < 300000; i++) big.append((char) ('a' + i % 26));
        System.out.println(big.toString().hashCode());
    }
}
