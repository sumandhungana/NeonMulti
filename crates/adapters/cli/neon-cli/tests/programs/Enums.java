package shop;

/** Enums with fields, constructors, bodies and interfaces, and switches on them. */
public class Enums {
    enum Color { RED, GREEN, BLUE }

    interface Priced { int price(); default String tag() { return this + "@" + price(); } }

    enum Size implements Priced {
        SMALL(1), MEDIUM(2, 3) {
            int extra = 5;
            static int made = trace("made");
            @Override public int price() { return super.price() * 10 + extra + made; }
            @Override public String toString() { return "mid"; }
        }, LARGE(4, 5, 6);

        private static int count = trace("count");
        static final Size BIGGEST;
        private final int[] parts;
        final String label = name().toLowerCase() + ordinal();

        static {
            Size found = null;
            for (Size s : values()) if (found == null || s.price() > found.price()) found = s;
            BIGGEST = found;
            count += values().length;
        }

        Size(int... parts) { this.parts = parts; trace("new " + name()); }
        public int price() {
            int sum = 0;
            for (int p : parts) sum += p;
            return sum;
        }
        static int count() { return count; }
    }

    enum Op {
        ADD("+") { int apply(int a, int b) { return a + b; } },
        MUL("*") { int apply(int a, int b) { return a * b; } },
        NEG { int apply(int a, int b) { return -a; } Op self() { return this; } };

        final String sign;
        Op(String sign) { this.sign = sign; }
        Op() { this("-"); }
        abstract int apply(int a, int b);
        Op self() { return ADD; }
    }

    enum Empty { }

    enum Planet {
        EARTH(5.9e24, Kind.ROCK), JUPITER(1.9e27, Kind.GAS);
        enum Kind { ROCK, GAS; Kind other() { return this == ROCK ? GAS : ROCK; } }
        final double mass;
        final Kind kind;
        Planet(double mass, Kind kind) { this.mass = mass; this.kind = kind; }
    }

    static int trace(String text) { System.out.print("<" + text + ">"); return text.length(); }

    static String old(Color c) {
        String s = "";
        switch (c) {
            case RED: s += "r";
            case BLUE: s += "b"; break;
            default: s += "other";
        }
        switch (c) { case GREEN -> s += "!"; }
        return s;
    }

    static int exhaustive(Color c) {
        return switch (c) { case RED -> 1; case GREEN, BLUE -> { int n = c.ordinal(); yield n * 10; } };
    }

    public static void main(String[] args) {
        for (Color c : Color.values()) {
            System.out.print(c + " " + c.name() + c.ordinal() + old(c) + exhaustive(c) + c.compareTo(Color.GREEN) + "; ");
        }
        System.out.println(Color.values().length + " " + Empty.values().length);
        Color[] copy = Color.values();
        copy[0] = Color.BLUE;
        System.out.println(Color.values()[0] + " " + copy[0] + (Color.values() == Color.values()));
        System.out.println(Color.valueOf("GREEN") == Color.GREEN);
        System.out.println("before");
        System.out.println(Size.count());
        for (Size s : Size.values()) System.out.print(s + s.label + s.price() + s.tag() + s.name() + " ");
        System.out.println(Size.BIGGEST);
        for (Op op : Op.values()) System.out.print(op + op.sign + op.apply(3, 4) + op.self() + " ");
        System.out.println();
        Object o = Op.MUL;
        System.out.println((o instanceof Op) + " " + (o instanceof Color) + o.equals(Op.MUL) + (o == Op.valueOf("MUL")) + (o.hashCode() == Op.MUL.hashCode()) + o);
        System.out.println(Planet.JUPITER.kind.other() + " " + Planet.EARTH.mass + Planet.Kind.valueOf("GAS"));
        Enum e = Planet.EARTH;
        System.out.println(e.name() + e.ordinal() + e);
        Priced p = Size.SMALL;
        System.out.println(p.tag() + (p == Size.SMALL));
        Color none = args.length > 5 ? Color.RED : null;
        System.out.println(none + "" + Outside.X.next().next());
    }
}

enum Outside {
    X, Y;
    Outside next() { return values()[(ordinal() + 1) % values().length]; }
}
