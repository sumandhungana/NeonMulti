import java.util.*;

/** Classes of all kinds, as `javac` compiles them. */
public class Kinds {
    enum Planet {
        MERCURY(1), VENUS(2) { @Override int weight() { return -number; } }, EARTH(3);
        final int number;
        Planet(int number) { this.number = number; }
        int weight() { return number * 10; }
    }

    record Pair<A, B extends Comparable<B>>(A first, B second) implements Comparable<Pair<A, B>> {
        Pair {
            if (first == null) throw new IllegalArgumentException("first");
        }
        public int compareTo(Pair<A, B> other) { return second.compareTo(other.second); }
        @Override public String toString() { return first + "=" + second; }
        @Override public int hashCode() { return second.hashCode(); }
        @Override public boolean equals(Object o) { return o instanceof Pair<?, ?> p && p.second.equals(second); }
    }

    interface Named { default String name() { return "named"; } static int count() { return 7; } }
    interface Loud extends Named { default String name() { return Named.super.name().toUpperCase(); } }
    static class Both implements Loud { public String name() { return Loud.super.name() + "!"; } }

    static abstract class Shape implements Cloneable {
        static int made;
        protected final String label;
        Shape(String label) { this.label = label; made++; describe(); }
        abstract double area();
        Shape self() { return this; }
        void describe() { System.out.println(label + " " + area()); }
    }
    static class Square extends Shape {
        private double side = 1;
        Square(double side) { super("square"); this.side = side; }
        double area() { return side * side; }
        @Override Square self() { return this; }
    }

    static class Range implements Iterable<Integer> {
        final int end;
        Range(int end) { this.end = end; }
        public Iterator<Integer> iterator() {
            return new Iterator<Integer>() {
                int next = 0;
                public boolean hasNext() { return next < end; }
                public Integer next() { return next++; }
            };
        }
    }

    static class Failure extends Exception {
        Failure(String message, Throwable cause) { super(message, cause); }
    }

    static class Resource implements AutoCloseable {
        final String name;
        Resource(String name) { this.name = name; System.out.println("open " + name); }
        public void close() throws Failure {
            System.out.println("close " + name);
            if (name.equals("b")) throw new Failure("closing", null);
        }
    }

    static int finish(int n) {
        for (int i = 0; ; i++) {
            try {
                if (i == n) return i;
                if (i == 2) break;
                if (i == 1) continue;
            } finally {
                System.out.println("finally " + i);
            }
        }
        return -1;
    }

    static String kind(Planet planet) {
        switch (planet) {
            case MERCURY: return "hot";
            case EARTH: return "home";
            default: return "other";
        }
    }

    public static void main(String[] args) throws Exception {
        EnumMap<Planet, String> map = new EnumMap<>(Planet.class);
        for (Planet planet : Planet.values()) map.put(planet, kind(planet));
        System.out.println(map);
        System.out.println(EnumSet.allOf(Planet.class) + " " + EnumSet.range(Planet.VENUS, Planet.EARTH));
        System.out.println(Planet.valueOf("VENUS").weight() + " " + Planet.EARTH.weight());
        System.out.println(Planet.VENUS.getClass() + " " + Planet.VENUS.getDeclaringClass());
        System.out.println(Planet.VENUS.compareTo(Planet.EARTH) + " " + Planet.VENUS.ordinal());
        try { Planet.valueOf("PLUTO"); } catch (IllegalArgumentException e) { System.out.println(e.getMessage()); }

        List<Pair<String, Integer>> pairs = new ArrayList<>(List.of(new Pair<>("a", 3), new Pair<>("b", 1)));
        Collections.sort(pairs);
        System.out.println(pairs + " " + pairs.contains(new Pair<>("z", 3)) + " " + pairs.get(0).first());
        Set<Object> set = new TreeSet<>(Arrays.asList("x", "b", "x"));
        System.out.println(set);
        try { new Pair<>(null, 1); } catch (IllegalArgumentException e) { System.out.println(e); }

        System.out.println(new Both().name() + Named.count());
        Shape shape = new Square(3);
        System.out.println(shape.self().area() + " " + Shape.made);
        int sum = 0;
        for (int i : new Range(5)) sum += i;
        System.out.println(sum);

        int[][][] cube = new int[2][3][];
        cube[1][2] = new int[] {4, 5};
        int[][] copy = cube[1].clone();
        copy[2][0]++;
        cube[1][2][1] <<= 2;
        System.out.println(cube[1][2][0] + " " + copy[2][1] + " " + cube[0][0] + " " + cube.length);
        try { new int[1][-2].clone(); } catch (NegativeArraySizeException e) { System.out.println(e); }
        Object[] strings = new String[1];
        try { strings[0] = 1; } catch (ArrayStoreException e) { System.out.println(e); }
        try { Object o = strings; Integer[] i = (Integer[]) o; } catch (ClassCastException e) { System.out.println("cast"); }
        try { ((int[]) null)[0] = 1; } catch (NullPointerException e) { System.out.println("null"); }
        boolean[] flags = {true, false};
        flags[1] |= flags[0];
        byte[] bytes = {(byte) 200};
        bytes[0] += 100;
        char[] letters = {'h', 'i'};
        letters[0]++;
        System.out.println(flags[1] + " " + bytes[0] + " " + new String(letters) + new String(letters, 1, 1));

        System.out.println(int[].class.getName() + " " + Pair.class.getSimpleName() + " " + Named.class);
        System.out.println(new Object() { int twice(int n) { return n * 2; } }.twice(21));
        try (Resource a = new Resource("a"); Resource b = new Resource("b")) {
            System.out.println("body");
            throw new IllegalStateException("body");
        } catch (IllegalStateException e) {
            System.out.println(e.getMessage() + " " + e.getSuppressed()[0].getMessage());
        }
        System.out.println(finish(0) + " " + finish(1) + " " + finish(9));
        try {
            try { Object o = null; o.hashCode(); } catch (NullPointerException e) { throw new Failure("outer", e); }
        } catch (Failure e) {
            System.out.println(e.getMessage() + " " + (e.getCause() instanceof NullPointerException));
        }
        long big = 1L << 40;
        Object boxed = big > 0 ? (Object) big : "no";
        System.out.println(boxed.equals(big) + " " + boxed.hashCode());
    }
}
