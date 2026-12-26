/** Records: generated and declared members, equality, hash codes and text. */
public class Records {
    record Point(int x, int y) {
        static final Point ORIGIN = new Point(0, 0);
        Point(int both) { this(both, both); }
        double length() { return Math.sqrt(x * x + y * y); }
        Point plus(Point other) { return new Point(x + other.x, y() + other.y()); }
    }

    record Range(int low, int high) {
        static int made;
        Range {
            if (low > high) { int swap = low; low = high; high = swap; }
            made++;
        }
        @Override public int low() { return low * 100; }
    }

    record All(boolean a, byte b, char c, short d, int e, long f, float g, double h, String i, Object j) { }

    interface Shape { double area(); default String show() { return this + " has " + area(); } }
    record Square(double side) implements Shape { public double area() { return side * side; } }
    record Circle(double radius) implements Shape {
        public double area() { return radius * radius * 3; }
        @Override public String toString() { return "Circle!" + radius; }
        @Override public boolean equals(Object o) { return o instanceof Circle; }
        @Override public int hashCode() { return 7; }
    }

    record Pair(Object first, Object second) { }
    record Empty() { }
    record Names(String title, String... names) {
        String all() {
            String text = title + ":";
            for (String n : names) text += " " + n;
            return text;
        }
    }
    record Text(String s) { Text(String s) { this.s = s == null ? "none" : s.trim(); } }
    enum Level { LOW, HIGH }
    record Entry(Level level, Point at) { }

    public static void main(String[] args) {
        Point p = new Point(3, 4), q = new Point(3, 4);
        System.out.println(p + " " + p.x() + p.y + p.length() + p.plus(new Point(1)) + Point.ORIGIN);
        System.out.println(p.equals(q) + " " + (p == q) + p.equals(null) + p.equals("p") + p.equals(new Point(4, 3)) + p.hashCode() + " " + (p.hashCode() == q.hashCode()));
        Range r = new Range(9, 2);
        System.out.println(r + " " + r.low() + " " + r.low + r.equals(new Range(2, 9)) + Range.made + " " + r.hashCode());
        All a = new All(true, (byte) -3, 'x', (short) 300, -70000, 1L << 40, 1.5f, -0.1, "text", null);
        System.out.println(a + " " + a.hashCode());
        System.out.println(new All(false, (byte) 1, '\u00e9', (short) 1, 1, -1L, -0.0f, 1e300, null, p).hashCode());
        System.out.println(new Square(0.0 / 0.0).equals(new Square(0.0 / 0.0)) + " " + new Square(0.0).equals(new Square(-0.0)) + new Square(-0.0).hashCode() + " " + new Square(0.0 / 0.0).hashCode());
        Shape[] shapes = {new Square(1.5), new Circle(2)};
        for (Shape s : shapes) System.out.print(s.show() + "; ");
        System.out.println(shapes[1].equals(new Circle(3)) + "" + shapes[1].hashCode() + shapes[0].equals(shapes[1]));
        Pair nested = new Pair(new Pair("a", null), new Pair(p, Level.HIGH));
        System.out.println(nested + " " + nested.equals(new Pair(new Pair("a", null), new Pair(q, Level.HIGH))) + nested.equals(new Pair(null, "b")) + new Pair("a", p).hashCode());
        System.out.println(new Empty() + " " + new Empty().equals(new Empty()) + new Empty().hashCode());
        Names n = new Names("list", "a", "b");
        System.out.println(n.all() + n.names().length + new Names("none").all() + n.equals(new Names("list", n.names)) + n.equals(new Names("list", "a", "b")) + n.toString().startsWith("Names[title=list, names="));
        System.out.println(new Text(" t ") + "" + new Text(null) + new Text("u").equals(new Text("u ")));
        Object o = new Entry(Level.LOW, p);
        System.out.println(o + " " + (o instanceof Entry e && e.level() == Level.LOW && e.at.equals(q)) + (o instanceof Record));
    }
}
