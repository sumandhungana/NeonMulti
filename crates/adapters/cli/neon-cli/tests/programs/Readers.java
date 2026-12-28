import java.io.*;
public class Readers {
    interface Try { Object run() throws Exception; }
    static void t(Try code) { try { System.out.println(code.run()); } catch (Exception e) { System.out.println(e); } }
    public static void main(String[] a) throws Exception {
        char[] c = {'a', 'b', 'c', 'd'};
        t(() -> new String(c, 1, 2)); t(() -> new String(c, 3, 2)); t(() -> new String(c, -1, 2)); t(() -> String.valueOf(c, 0, 4)); t(() -> new String(c, 4, 0));
        t(() -> new StringBuilder("x").append(c, 1, 3)); t(() -> new StringBuilder().append(c, 3, 2)); t(() -> new StringBuilder().append(c, 1, -1));
        t(() -> { "hello".getChars(1, 3, c, 2); return new String(c); }); t(() -> { "hello".getChars(1, 6, c, 0); return 1; }); t(() -> { "hello".getChars(0, 4, c, 1); return 1; }); t(() -> { "hello".getChars(3, 1, c, 1); return 1; });
        for (String s : new String[] {"1.5", " 2e3f ", "NaN", "-Infinity", "1.00000005960464477540", "3.4028236e38", "1e-50", "", "x", "0x1"}) t(() -> Float.parseFloat(s) + " " + Float.valueOf(s));
        Reader r = new StringReader("one\ntwo\r\nthree");
        char[] b = new char[6];
        t(() -> r.read() + " " + r.read(b, 1, 4) + " " + new String(b, 1, 4).replace('\n', '|') + r.ready() + r.skip(2));
        BufferedReader br = new BufferedReader(r);
        t(() -> br.readLine() + "|" + br.readLine() + "|" + br.readLine());
        t(() -> br.read(b, 0, 7)); t(() -> br.read(b)); r.close(); t(() -> r.read()); t(() -> r.read(b, 0, 9)); br.close(); t(() -> br.read(b)); t(() -> br.ready());
        BufferedReader big = new BufferedReader(new StringReader("0123456789"));
        t(() -> big.read(b) + new String(b) + big.read(b) + new String(b) + big.read(b));
        t(() -> new StringReader("abc").read(b, 5, 2)); t(() -> new StringReader("abc").skip(-1)); t(() -> new StringReader("").read(b, 0, 0));
        StringWriter w = new StringWriter();
        w.write("abc"); w.write('d'); w.write(c, 0, 2); w.write("hello", 1, 3); w.append('x').append("yz").append((String) null); w.write(c); w.flush(); w.close();
        t(() -> w); t(() -> { w.write(c, 3, 2); return 1; });
        Writer shout = new Writer() {
            @Override public void write(char[] s, int at, int n) { System.out.print(new String(s, at, n).toUpperCase()); }
            @Override public void flush() { System.out.println("!"); }
            @Override public void close() { flush(); }
        };
        try (shout) { shout.write("hey"); shout.write(' '); shout.append("you").append('s'); shout.write("abcdef", 2, 2); }
        t(() -> { throw new ClassNotFoundException("a.B", new RuntimeException("why")); });
        Serializable s = new Serializable() { }; System.out.println(s instanceof Serializable);
    }
}
