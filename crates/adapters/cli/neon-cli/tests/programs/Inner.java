package nest;

import java.util.*;
import java.util.function.*;

/** Inner classes, classes within methods, and blocks that initialize objects. */
public class Inner {
    /** An inner class shares the type variable of the class around it. */
    static class Linked<T> implements Iterable<T> {
        private Node head, tail;
        private int size;
        class Node {
            T value; Node next;
            Node(T value) { this.value = value; size++; if (head == null) head = this; else tail.next = this; tail = this; }
            Linked<T> owner() { return Linked.this; }
        }
        class Walker implements Iterator<T> {
            Node at = head; final int expected = size;
            public boolean hasNext() { return at != null; }
            public T next() { if (expected != size) throw new ConcurrentModificationException(); T v = at.value; at = at.next; return v; }
        }
        Linked<T> add(T t) { new Node(t); return this; }
        public Iterator<T> iterator() { return new Walker(); }
        Node first() { return head; }
        class Pair<U> { final T left; final U right; Pair(T l, U r) { left = l; right = r; } public String toString() { return left + "~" + right + size; } }
        <U> Pair<U> pair(U u) { return new Pair<>(head.value, u); }
    }

    String name = "outer";
    static int made;
    private int count = 1;

    class A {
        String name = "a" + count++;
        class B {
            String name = "b";
            class C {
                String all() { return name + A.this.name + Inner.this.name + this.name() + count + B.this.name + twice(count); }
                String name() { return "c"; }
            }
            C c = new C();
        }
        void bump() { count += 10; Inner.this.count++; name += "!"; Runnable r = () -> { count++; name += "?"; }; r.run(); }
        static final int K = 5;
    }
    class A2 extends A {
        int extra = count;
        A2() { super(); extra += K; }
        String show() { return name + extra + new B().new C().all(); }
    }
    static class Far extends Inner { A make() { return new A(); } { name = "far"; } }
    private int twice(int n) { return n * 2; }

    static String log = "";
    static class Blocks {
        int a = note("a");
        { note("block1:" + a); b = 7; }
        int b = note("b");
        final int c;
        { c = a + b; for (int i = 0; i < 2; i++) note("i" + i); }
        Blocks() { note("new" + c); }
        Blocks(int x) { this(); note("x" + x); }
    }
    static int note(String s) { log += s + " "; return s.length(); }

    List<Supplier<String>> locals(int base) {
        final int constant = 3;
        String text = "t" + base;
        abstract class Shape {
            abstract int area();
            String describe() { return text + area() + name; }
        }
        class Square extends Shape {
            final int side;
            Square(int side) { this.side = side; made++; }
            int area() { return side * side + base + constant; }
            Square bigger() { return new Square(side + 1); }
            class Corner { String at(int i) { return "corner" + i + side + text; } }
        }
        class Special extends Square {
            Special() { super(base); }
            @Override String describe() { return "special " + super.describe() + bigger().new Corner().at(9); }
        }
        record Point(int x, int y) { Point { if (x < 0) x = 0; } int sum() { return x + y; } static Point zero() { return new Point(0, 0); } }
        enum Mode { ON, OFF { @Override Mode flip() { return ON; } }; Mode flip() { return OFF; } }
        interface Joiner { String join(Point a); }
        List<Supplier<String>> all = new ArrayList<>();
        Square s = new Square(2);
        all.add(s::describe); all.add(() -> s.bigger().bigger().describe()); all.add(() -> new Special().describe());
        Supplier<Square> make = () -> new Square(constant); all.add(make.get()::describe);
        IntFunction<Square> create = Square::new; all.add(() -> create.apply(6).new Corner().at(1));
        Joiner j = p -> p + "" + p.sum() + Point.zero().equals(new Point(-1, 0)); all.add(() -> j.join(new Point(-4, 5)));
        all.add(() -> Mode.ON.flip() + "" + Mode.valueOf("OFF").flip() + switch (Mode.OFF) { case ON -> 1; case OFF -> 2; } + Mode.values().length);
        return all;
    }
    static int factorial(int n) {
        class Step { int run(int k) { return k <= 1 ? 1 : k * new Step().run(k - 1); } }
        return new Step().run(n);
    }
    static Iterator<Integer> range(int from, int to) {
        class Range implements Iterator<Integer> { int next = from; public boolean hasNext() { return next < to; } public Integer next() { return next++; } }
        return new Range();
    }
    static <T extends Comparable<T>> T best(List<T> all) {
        class Best { T value; void offer(T t) { if (value == null || t.compareTo(value) > 0) value = t; } }
        Best b = new Best(); all.forEach(b::offer); return b.value;
    }
    static String sameName(boolean first) {
        if (first) { class Item { public String toString() { return "one"; } } return new Item() + kind(new Item()); }
        class Item { public String toString() { return "two" + first; } }
        return new Item() + kind(new Item());
    }
    static String kind(Object o) { try { Object x = (Integer) o; return ""; } catch (ClassCastException e) { return e.getMessage().split(" ")[1]; } }

    public static void main(String[] args) {
        Linked<String> list = new Linked<String>().add("x").add("yy").add("z");
        int letters = 0; for (String s : list) letters += s.length();
        String second = list.first().next.value; Linked<String>.Node node = null;
        System.out.println(letters + second + list.first().owner().size + list.pair(7) + list.pair("q").right.length() + (node == null));
        try { for (String s : list) list.add(s); } catch (ConcurrentModificationException e) { System.out.println("changed"); }
        Inner outer = new Inner(), other = new Inner(); other.name = "other";
        Inner.A a = outer.new A(), a2 = other.new A(); a.bump();
        System.out.println(a.name + a2.name + outer.count + other.count + a.new B().c.all() + other.new A2().show() + A.K);
        Inner.A.B b = a.new B(); System.out.println(b.new C().all() + new Far().make().new B().c.all() + kind(b.c) + kind(a));
        new Blocks(4); System.out.println(log);
        for (Supplier<String> s : outer.locals(10)) System.out.print(s.get() + "; "); System.out.println(made);
        System.out.println(factorial(6) + "" + best(List.of(3, 9, 4)) + best(List.of("b", "a")) + sameName(true) + sameName(false));
        int sum = 0; for (Iterator<Integer> i = range(3, 7); i.hasNext(); ) sum += i.next(); System.out.println(sum);
        Map<String, Integer> map = new HashMap<String, Integer>() {{ put("one", 1); put("two", args.length + 2); }}; System.out.println(map + kind(map));
        Object nested = new Object() { int depth = 1; Object inside = new Object() { public String toString() { return "deep" + depth + args.length + outer.name; } }; public String toString() { return "<" + inside + ">" + kind(inside); } };
        System.out.println(nested);
        try { Inner none = null; none.new A(); } catch (NullPointerException e) { System.out.println("npe"); }
        for (int i = 0; i < 2; i++) { int k = i; class Loop { int get() { return k * 10; } } System.out.print(new Loop().get() + " "); } System.out.println();
        Comparator<String> byEnd = new Comparator<String>() { int calls; public int compare(String p, String q) { calls++; class Key { char of(String s) { return s.charAt(s.length() - calls / calls); } } return new Key().of(p) - new Key().of(q); } };
        List<String> words = new ArrayList<>(List.of("ab", "ca", "bc")); words.sort(byEnd); System.out.println(words);
    }
}
