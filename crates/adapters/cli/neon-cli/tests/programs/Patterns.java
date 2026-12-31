import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;

public class Patterns {
    sealed interface Shape permits Circle, Square, Group { }
    record Circle(double radius) implements Shape { }
    record Square(int side) implements Shape { }
    static final class Group implements Shape {
        final List<Shape> parts = new ArrayList<>();
        Group(Shape... parts) { for (Shape part : parts) this.parts.add(part); }
    }

    static double area(Shape shape) {
        return switch (shape) {
            case Circle c -> 3 * c.radius() * c.radius();
            case Square(int side) when side > 100 -> -1;
            case Square(var side) -> side * side;
            case Group group -> {
                double sum = 0;
                for (Shape part : group.parts) sum += area(part);
                yield sum;
            }
        };
    }

    sealed interface Result<T> { }
    record Ok<T>(T value) implements Result<T> { }
    record Failed<T>(String message, int code) implements Result<T> { }

    static <T> String show(Result<T> result) {
        return switch (result) {
            case Ok<T>(var value) -> "ok " + value;
            case Failed<T>(String message, int code) -> message + " " + code;
        };
    }

    static int length(Result<String> result) {
        return result instanceof Ok(var text) && text != null ? text.length() : -1;
    }

    sealed static abstract class Node { }
    static final class Leaf extends Node { int value = 7; }
    static non-sealed class Open extends Node { }
    static class More extends Open { }

    static String node(Node node) {
        switch (node) {
            case Leaf leaf:
                return "leaf " + leaf.value;
            case More more:
                return "more";
            case Open open:
                return "open";
        }
    }

    enum Color { RED, GREEN, BLUE }
    record Pair(Object left, Object right) { }
    record Line(Pair from, Pair to) { }
    record Both(Color color, Shape shape) { }

    static String describe(Object value) {
        return switch (value) {
            case null -> "nothing";
            case Integer i when i > 10 && i < 20 -> "teen " + i;
            case Integer i -> "int " + (i + 1);
            case String s when s.isEmpty() -> "empty";
            case String s -> "text " + s.length();
            case Color c when c == Color.RED -> "red";
            case Color c -> "color " + c.ordinal();
            case int[] numbers -> "array " + numbers.length;
            case Line(Pair(Integer a, var b), Pair(String c, Pair(var d, var e))) -> a + "/" + b + "/" + c + "/" + d + e;
            case Line(Pair from, Pair to) when from == null -> "from null " + to;
            case Line line -> "line";
            case Pair(var a, Pair b) -> "nested " + a + b;
            case Pair(Object a, Object b) -> "pair " + a + b;
            case Both(Color c, Circle(double r)) -> c + " circle " + r;
            case Both(var c, var s) -> c + " other";
            default -> "other";
        };
    }

    static String color(Color color) {
        switch (color) {
            case RED, BLUE -> { return "red or blue"; }
            case GREEN -> { return "green"; }
            case null -> { return "no color"; }
        }
    }

    static int text(String text) {
        return switch (text) {
            case "a", "b" -> 1;
            case "c" -> 2;
            case null, default -> 3;
        };
    }

    static String number(Integer number) {
        String result = "";
        switch (number) {
            case 1:
                result += "one ";
            case 2:
                result += "two ";
                break;
            case Integer i when i < 0:
                result += "negative " + i;
                break;
            case Integer i:
                result += "many " + i;
        }
        return result;
    }

    static String colors(Color a) {
        return switch (a) { case Color.RED -> "r"; case Color.GREEN -> "g"; case BLUE -> "b"; };
    }

    static boolean same(Object a) {
        return a instanceof Pair(String x, String y) && x.equals(y);
    }

    static int calls = 0;
    static Object next() { calls++; return calls; }

    static int unwrap(Line line) {
        return switch (line) {
            case Line(Pair(var a, var b), var c) -> 1;
        };
    }

    static final Comparator<String> LENGTH = new Comparator<>() {
        @Override public int compare(String a, String b) { return a.length() - b.length(); }
    };

    public static void main(String[] args) {
        System.out.println(area(new Group(new Circle(2), new Square(3), new Square(101), new Group())));
        System.out.println(show(new Ok<>(5)) + ", " + show(new Failed<Integer>("bad", 4)));
        System.out.println(length(new Ok<>("four")) + " " + length(new Ok<>(null)) + " " + length(new Failed<>("", 1)));
        for (Node node : new Node[] {new Leaf(), new Open(), new More()}) System.out.println(node(node));
        Pair pair = new Pair("p", new Pair(1, 'c'));
        Object[] values = {null, 15, 5, "", "abc", Color.RED, Color.BLUE, new int[3], 1L, pair,
            new Pair(null, null), new Pair(1, 2), new Line(new Pair(1, null), pair), new Line(null, pair),
            new Line(pair, pair), new Both(Color.GREEN, new Circle(1)), new Both(null, new Square(1)), new Both(null, null)};
        for (Object value : values) System.out.println(describe(value));
        System.out.println(color(Color.RED) + ", " + color(Color.GREEN) + ", " + color(null));
        System.out.println(text("a") + text("c") + text("d") + text(null));
        for (int i : new int[] {1, 2, 3, -4}) System.out.println(number(i));
        for (Color c : Color.values()) System.out.print(colors(c));
        System.out.println();
        System.out.println(same(new Pair("x", "x")) + " " + same(new Pair("x", 1)) + " " + same(null));
        System.out.println(switch (next()) { case Integer i when i == 2 -> "two"; case Integer i -> "one"; default -> "?"; } + calls);
        Object object = "captured";
        if (object instanceof String text) {
            Runnable show = () -> System.out.println(text);
            show.run();
        }
        Runnable later = switch (object) { case String s -> () -> System.out.println(s + "!"); default -> null; };
        later.run();
        try {
            unwrap(new Line(null, pair));
        } catch (MatchException e) {
            System.out.println("no match " + e.getMessage());
        }
        try {
            number(null);
        } catch (NullPointerException e) {
            System.out.println("null");
        }
        Comparator<Integer> down = new Comparator<>() {
            @Override public int compare(Integer a, Integer b) { return b - a; }
        };
        System.out.println(down.compare(1, 2) + " " + LENGTH.compare("a", "abc"));
        int count = 0;
        assert count++ > 0 : "not checked " + count;
        assert args != null;
        System.out.println(count);
        int sealed = 1, permits = 2, when = 3, record = 4;
        System.out.println(sealed + permits + when + record);
    }
}
