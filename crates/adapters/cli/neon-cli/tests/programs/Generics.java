package gen;

import java.util.Objects;

/** Generic classes, interfaces, records and methods; wildcards, bounds and inference. */
public class Generics {
    interface Source<T> { T next(); default T skip(int n) { for (int i = 0; i < n; i++) next(); return next(); } }
    interface Sink<T> { void put(T value); }
    interface Function<A, B> { B apply(A a); }

    static class Node<T> {
        final T value;
        Node<T> next;
        Node(T value, Node<T> next) { this.value = value; this.next = next; }
    }

    static class Stack<T> implements Source<T>, Sink<T> {
        private Node<T> top;
        int size;
        public void put(T value) { top = new Node<>(value, top); size++; }
        public T next() {
            if (top == null) throw new IllegalStateException("empty");
            T value = top.value;
            top = top.next;
            size--;
            return value;
        }
        T peek() { return top == null ? null : top.value; }
        static <E> Stack<E> of(E... all) { Stack<E> s = new Stack<>(); for (E e : all) s.put(e); return s; }
        <R> Stack<R> map(Function<? super T, ? extends R> f) {
            Stack<R> result = new Stack<R>();
            for (Node<T> n = top; n != null; n = n.next) result.put(f.apply(n.value));
            return result;
        }
        void drainTo(Sink<? super T> sink) { while (size > 0) sink.put(next()); }
        @Override public String toString() {
            String s = "[";
            for (Node<T> n = top; n != null; n = n.next) s += n.value + (n.next == null ? "" : ",");
            return s + "]";
        }
    }

    static class Names extends Stack<String> {
        @Override public void put(String s) { super.put(s.toUpperCase()); }
        int letters() { int n = 0; while (size > 0) n += next().length(); return n; }
    }

    static class Array<T> {
        private T[] items;
        int count;
        @SuppressWarnings("unchecked") Array(int n) { items = (T[]) new Object[n]; }
        void add(T t) { items[count++] = t; }
        T get(int i) { return items[i]; }
        T last = null;
    }

    static class Best<T extends Comparable<T>> {
        T best;
        Best<T> offer(T t) { if (best == null || t.compareTo(best) > 0) best = t; return this; }
    }

    record Pair<A, B>(A first, B second) {
        Pair<B, A> swap() { return new Pair<>(second, first); }
        static <X> Pair<X, X> twin(X x) { return new Pair<>(x, x); }
        <C> Pair<A, C> with(C c) { return new Pair<>(first, c); }
    }

    static class Version implements Comparable<Version> {
        final int n;
        Version(int n) { this.n = n; }
        public int compareTo(Version o) { return Integer.compare(n, o.n); }
        public String toString() { return "v" + n; }
    }
    static class Patch extends Version { Patch(int n) { super(n); } }

    static class Length implements Function<String, Integer> { public Integer apply(String s) { return s.length(); } }
    static class Show implements Function<Object, String> { public String apply(Object o) { return "<" + o + ">"; } }
    static class Same<T> implements Function<T, T> { public T apply(T t) { return t; } }

    enum Level { LOW, MID, HIGH }

    static <T extends Comparable<? super T>> T max(T a, T b) { return a.compareTo(b) >= 0 ? a : b; }
    static <T extends Comparable<T>> void sort(T[] a) {
        for (int i = 1; i < a.length; i++)
            for (int j = i; j > 0 && a[j - 1].compareTo(a[j]) > 0; j--) { T t = a[j]; a[j] = a[j - 1]; a[j - 1] = t; }
    }
    static <T> String show(T[] a) { String s = ""; for (T t : a) s += t + " "; return s; }
    static <T> T pick(boolean b, T x, T y) { return b ? x : y; }
    static <T> Stack<T> empty() { return new Stack<>(); }
    static double sum(Stack<? extends Number> s) { double d = 0; while (s.size > 0) d += s.next().doubleValue(); return d; }
    static void fill(Sink<? super Integer> s) { for (int i = 0; i < 3; i++) s.put(i); }
    static <K, V extends Comparable<V>> K keyOfMax(Pair<K, V>[] all) {
        Pair<K, V> best = null;
        for (Pair<K, V> p : all) if (best == null || p.second().compareTo(best.second()) > 0) best = p;
        return best.first();
    }
    static <T extends Version & Comparable<Version>> int both(T t) { return t.n + t.compareTo(new Version(0)); }
    static int size(Stack<?> s) { Object o = s.peek(); return o == null ? 0 : s.size; }
    static String kind(Object o) {
        if (o instanceof Stack<?> s) return "stack" + s.size;
        if (o instanceof Pair p) return "pair" + p.first();
        return o instanceof Comparable ? "comparable" : "other";
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    public static void main(String[] args) {
        Stack<Integer> numbers = Stack.of(1, 2, 3);
        int top = numbers.peek() + 1;
        System.out.println(numbers + " " + top + numbers.skip(1) + numbers.size);
        Stack<String> words = new Stack<>();
        words.put("one"); words.put("three");
        System.out.println(words.map(new Length()) + "" + words.map(new Show()) + words.map(new Same<>()) + words.map(new Show()).peek().length());
        Names names = new Names();
        words.drainTo(names);
        Stack<Object> anything = new Stack<>();
        Sink<String> sink = names;
        sink.put("x");
        System.out.println(names + " " + names.letters() + words.size);
        fill(anything); fill(new Stack<Number>()); anything.put("end");
        System.out.println(anything + " " + sum(Stack.of(1, 2.5, 3L)) + sum(Stack.of(4)) + size(anything) + size(empty()));
        Array<Character> chars = new Array<>(3);
        chars.add('a'); chars.add('b');
        char c = chars.get(1); c++;
        System.out.println(c + "" + chars.get(0) + chars.count + chars.last);
        System.out.println(new Best<Integer>().offer(3).offer(9).offer(4).best + new Best<String>().offer("b").offer("abc").best + new Best<Level>().offer(Level.MID).offer(Level.LOW).best);
        System.out.println(max(3, 4) + max("a", "b") + max(new Version(1), new Version(2)) + max(new Patch(7), new Patch(5)) + max(Level.LOW, Level.HIGH) + max(2.5, 1.5) + both(new Patch(3)));
        Integer[] is = {5, 3, 9, 1}; sort(is);
        String[] ss = {"pear", "apple", "fig"}; sort(ss);
        Version[] vs = {new Version(3), new Patch(1)}; sort(vs);
        System.out.println(show(is) + show(ss) + show(vs) + show(new Object[] {1, 'x', null}));
        Pair<String, Integer> p = new Pair<>("k", 5);
        Pair<Integer, String> q = p.swap();
        int five = q.first(); String k = q.second();
        System.out.println(p + " " + q + five + k + p.with(2.5).second() + Pair.twin("t").equals(new Pair<>("t", "t")) + p.hashCode() + Pair.<Object>twin(1));
        Pair<String, Integer>[] all = new Pair[] {p, new Pair<>("m", 50), new Pair<>("z", 7)};
        System.out.println(keyOfMax(all) + pick(true, 1, "s") + pick(false, 1, 2.5) + pick(args.length == 0, 'c', null));
        Number n = pick(true, 1, 2.5);
        Stack<? extends Number> wild = Stack.of(7, 8);
        Number w = wild.next();
        Comparable<String> cs = "abc";
        System.out.println(n + " " + w + cs.compareTo("abd") + cs + cs.equals("abc") + cs.hashCode() + kind("s") + kind(wild) + kind(p) + kind(new Object()) + kind(5) + kind(Level.LOW));
        Stack raw = new Stack<String>();
        raw.put(1); raw.put("two");
        Stack<Integer> polluted = raw;
        try { int bad = polluted.peek(); } catch (ClassCastException e) { System.out.println("polluted " + polluted.size); }
        Comparable rawComparable = new Version(1);
        try { rawComparable.compareTo("no"); } catch (ClassCastException e) { System.out.println("cce"); }
        Function<Object, String> f = new Show();
        Function<? super String, ? extends Comparable<String>> g = f;
        System.out.println(g.apply("g").compareTo("<h>") + Objects.requireNonNull("nn") + Objects.requireNonNullElse(null, 6) + new Same<Stack<Stack<Integer>>>().apply(Stack.of(Stack.of(1), empty())).size);
        Stack<Stack<String>> deep = new Stack<>();
        deep.put(new Stack<>()); deep.peek().put("d"); deep.put(Generics.<String>empty());
        System.out.println(deep + (deep.next().size < 1 ? "e" : "f") + deep.peek().peek().length());
        try { Stack.of().next(); } catch (IllegalStateException e) { System.out.println(e.getMessage()); }
        Source<Integer> source = Stack.of(1, 2, 3, 4);
        long total = source.next() + source.skip(1);
        total += source.next();
        System.out.println(total);
    }
}
