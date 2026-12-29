// Marks in readers, characters by their numbers, text in addresses, arrays of unknown types.
import java.io.*;
import java.lang.reflect.Array;
import java.net.*;
import java.util.*;
public class Characters {
    interface Action { Object run() throws Exception; }
    static void show(Action a) { try { System.out.println(a.run()); } catch (Exception e) { System.out.println(e.getClass().getName() + ": " + e.getMessage()); } }
    static class Copy implements Comparable<Copy> { int x = 1; @Override protected Copy clone() { Copy c = new Copy(); c.x = x + 1; return c; } public int compareTo(Copy o) { return 0; } }
    static class Base { <T extends Base> T self() { @SuppressWarnings("unchecked") T t = (T) this; return t; } }
    static class Sub extends Base { @SuppressWarnings("unchecked") @Override Sub self() { return super.self(); } Sub twice() { Sub s = super.self(); return s; } }
    public static void main(String[] args) {
        String[] texts = {"", "a b+c", "a-z_*.~!'()", "é世\ud83d\ude00", "x\ud83dy", "\udc00", "%&=/?#\n\u007f", "\u0660"};
        for (String t : texts) show(() -> URLEncoder.encode(t, "UTF-8") + " " + URLDecoder.decode(URLEncoder.encode(t, "utf-8"), "UTF-8").equals(t));
        String[] coded = {"%41%c3%a9+x%2B", "%", "%4", "%4g", "%zz", "%-1", "%+1", "a%C3", "%C3%C3%A9", "%E4%B8", "%E4%B8%41", "%ed%a0%80", "%f0%9f%98%80", "%f0%9f%98", "%f5%80", "%c0%80", "%80%80", "%f4%90%80%80", "%e0%80%80", "%41%"};
        for (String t : coded) show(() -> { String s = URLDecoder.decode(t, "UTF-8"); StringBuilder b = new StringBuilder(); for (char c : s.toCharArray()) b.append(Integer.toHexString(c)).append(' '); return b; });
        show(() -> { StringBuilder b = new StringBuilder(); for (int c = -1; c < 170; c++) b.append(Character.isISOControl(c) ? 1 : 0); return b; });
        for (int r : new int[] {1, 2, 10, 16, 36, 37}) show(() -> { StringBuilder b = new StringBuilder(); for (int d = -1; d < 37; d++) b.append((int) Character.forDigit(d, r)).append(' '); for (char c = 0; c < 130; c++) b.append(Character.digit(c, r)).append(' '); return b; });
        show(() -> "a\ud83d\ude00b".codePointAt(1) + " " + "a\ud83d".codePointAt(1) + " " + "\ud83dx".codePointAt(0) + " " + "\ude00".codePointAt(0) + Character.charCount(65) + Character.charCount(0x10000));
        show(() -> "a".codePointAt(1)); show(() -> "".codePointAt(-1));
        show(() -> new String(new int[] {65, 0x1f600, 66, 0xd800}, 1, 3).length() + new String(new int[] {65, 0x1f600, 66}, 0, 3));
        show(() -> new String(new int[] {65}, 0, 2)); show(() -> new String(new int[] {-5}, 0, 1)); show(() -> new StringBuilder().appendCodePoint(0x110000)); show(() -> new StringBuilder("x").appendCodePoint(-1)); show(() -> new StringBuilder("x").appendCodePoint(0x1f600).appendCodePoint(97));
        Object[] arrays = {new int[] {1, 2}, new String[] {"a", null}, new int[][] {{1}, {}}, new double[] {1.5}, new char[] {'x'}, new boolean[] {true}, new byte[] {-1}, new short[] {3}, new long[] {4}, new float[] {.5f}};
        for (Object a : arrays) show(() -> Array.getLength(a) + " " + (a instanceof int[][] ? "" : Array.get(a, 0)) + (a instanceof int[][] ? "" : Array.get(a, 0).getClass().getName()));
        show(() -> Array.getLength("x")); show(() -> Array.getLength(null)); show(() -> Array.get(new int[1], 1)); show(() -> Array.get("x", 1));
        for (Locale l : new Locale[] {Locale.ROOT, Locale.ENGLISH, Locale.US}) show(() -> l + "Tİß".toLowerCase(l) + "ßi".toUpperCase(l));
        show(() -> "x".toLowerCase((Locale) null));
        show(() -> { Copy c = new Copy().clone().clone(); return c.x; }); show(() -> new Sub().self().twice().getClass());
        show(() -> { Appendable a = new StringBuilder("s"); a.append('c').append("tt").append(null); System.out.append("o").append('k').println(); Appendable w = new StringWriter().append("1"); return a + "" + w; });
        for (int kind = 0; kind < 3; kind++) {
            int k = kind;
            show(() -> {
                Reader r = k == 0 ? new StringReader("ab\ncdef\n\ngh") : k == 1 ? new BufferedReader(new StringReader("ab\ncdef\n\ngh")) : new BufferedReader(new BufferedReader(new StringReader("ab\ncdef\n\ngh")));
                StringBuilder b = new StringBuilder(); b.append(r.markSupported());
                b.append((char) r.read()); r.mark(100); b.append((char) r.read()).append((char) r.read()).append((char) r.read()); r.reset(); b.append((char) r.read()); r.reset();
                char[] part = new char[7]; int n = r.read(part); b.append(n).append(part, 0, n); r.reset(); r.mark(50); b.append(r.read()); 
                if (r instanceof BufferedReader x) { b.append(x.readLine()).append(x.readLine()); x.reset(); b.append(x.readLine()).append(x.readLine()); x.mark(9); b.append(x.lines().toList()); x.reset(); b.append(x.readLine()); }
                while (r.read() != -1) b.append('.'); r.reset(); b.append((char) r.read()); r.skip(2); b.append(r.read()); return b;
            });
        }
        show(() -> { new BufferedReader(new StringReader("a")).reset(); return 1; }); show(() -> { new StringReader("a").mark(-1); return 1; }); show(() -> { new BufferedReader(new StringReader("a")).mark(-1); return 1; });
        show(() -> { Reader r = new StringReader("a"); r.close(); r.mark(1); return 1; }); show(() -> { Reader r = new BufferedReader(new StringReader("a")); r.close(); r.reset(); return 1; });
        show(() -> { Reader r = new InputStreamReader(System.in); System.out.println(r.markSupported()); r.mark(1); return 1; }); show(() -> { new InputStreamReader(System.in).reset(); return 1; });
    }
}
