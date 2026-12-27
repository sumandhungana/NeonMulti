import java.util.*;
import java.util.function.*;

/** Less common uses of inner classes and classes within methods. */
public class Inner2 {
    static StringBuilder log = new StringBuilder();
    static abstract class Base {
        Base() { log.append(show()).append(','); }
        abstract String show();
    }
    interface Shape { int area(); class Unit implements Shape { public int area() { return 1; } } }
    static class Holder implements Shape { public int area() { return new Unit().area() + 1; } }
    int id;
    Inner2(int id) {
        class InConstructor { int twice() { return Inner2.this.id * 2 + id; } }
        this.id = id + 1;
        log.append(new InConstructor().twice()).append(',');
    }
    Inner2(String s) { this(((Supplier<Integer>) () -> s.length()).get()); }
    static final String FROM_BLOCK;
    static { String local = "blk"; class InBlock { String get() { return local + 1; } } FROM_BLOCK = new InBlock().get(); }
    class Part {
        int number = id;
        Part copy() { return new Part(); }
        Part from(Inner2 other) { return other.new Part(); }
        int outerId() { return id; }
    }
    static class Other {
        class SubPart {
            int value = 9;
            Inner2 owner = new Inner2(50);
            Inner2.Part part = owner.new Part();
        }
    }
    static <T, R> List<R> map(List<T> in, Function<? super T, ? extends R> f) {
        class Mapper<U> {
            final List<U> out = new ArrayList<>();
            void put(U u) { out.add(u); }
        }
        Mapper<R> m = new Mapper<>();
        for (T t : in) m.put(f.apply(t));
        return m.out;
    }
    String levels(int a) {
        int b = a + 1;
        class One {
            int c = b + 1;
            String go(int d) {
                int e = d + 1;
                class Two {
                    String go() {
                        int f = e + 1;
                        Supplier<String> s = () -> {
                            class Three { int[] all() { return new int[] {a, b, c, d, e, f, id}; } }
                            return Arrays.toString(new Three().all()) + new One().c;
                        };
                        return s.get();
                    }
                }
                return new Two().go();
            }
        }
        return new One().go(10);
    }
    static String virtual(String text, long wide, double real, char c, boolean flag) {
        class Child extends Base { String show() { return text + wide + real + c + flag; } }
        Base anonymous = new Base() { String show() { return text + "!" + new Child().show(); } };
        return new Child().show() + anonymous.show();
    }
    static int pick(int n) {
        switch (n) {
            case 1: class Low { int v = n; } return new Low().v;
            case 2: { class Low { int v = n * 100; } return new Low().v; }
            default: return switch (n) { case 3 -> { class High { int v = n * 1000; } yield new High().v; } default -> 0; };
        }
    }
    static class Failing { { if (log.length() > 0) throw new IllegalStateException("block"); } }
    static class Counter {
        private int n;
        class Step { void go() { n++; n += 2; Counter.this.n *= 2; int before = n--; log.append(before).append(','); } }
    }
    static class Shadow { String v = "field"; String run(String v) { class L { String v() { return v + Shadow.this.v; } } return new L().v(); } }
    static class Tree<K extends Comparable<K>, V> {
        private class Node { K key; V value; Node left, right; Node(K k, V v) { key = k; value = v; } }
        private Node root; int size;
        void put(K k, V v) { root = put(root, k, v); }
        private Node put(Node n, K k, V v) {
            if (n == null) { size++; return new Node(k, v); }
            int c = k.compareTo(n.key);
            if (c < 0) n.left = put(n.left, k, v); else if (c > 0) n.right = put(n.right, k, v); else n.value = v;
            return n;
        }
        void walk(BiConsumer<? super K, ? super V> f) { walk(root, f); }
        private void walk(Node n, BiConsumer<? super K, ? super V> f) { if (n != null) { walk(n.left, f); f.accept(n.key, n.value); walk(n.right, f); } }
    }
    public static void main(String[] args) {
        Inner2 a = new Inner2(3), b = new Inner2("hello");
        Part p = a.new Part();
        System.out.println(p.number + " " + p.copy().outerId() + " " + p.from(b).copy().number + " " + new Other().new SubPart().part.outerId());
        System.out.println(FROM_BLOCK + new Holder().area() + map(List.of(1, 2, 3), i -> "n" + i));
        System.out.println(a.levels(1));
        System.out.println(virtual("t", 1L << 40, 2.5, 'c', true));
        System.out.println(pick(1) + " " + pick(2) + " " + pick(3) + " " + pick(4));
        try { new Failing(); } catch (IllegalStateException e) { System.out.println(e.getMessage()); }
        Counter counter = new Counter(); Counter.Step step = counter.new Step(); step.go(); step.go();
        System.out.println(counter.n + new Shadow().run("arg"));
        Tree<String, Integer> tree = new Tree<>();
        for (String w : "the cat and the dog and the bird".split(" ")) tree.put(w, w.length() + tree.size);
        StringBuilder text = new StringBuilder(); tree.walk((k, v) -> text.append(k).append(v).append(' ')); System.out.println(text);
        Object o = a.new Part().outerId();
        System.out.println(o);
        System.out.println(log);
    }
}
