package fun;

import java.util.Comparator;
import java.util.function.*;

/** Lambda expressions, method references and anonymous classes, and what they capture. */
public class Lambdas {
    interface Shape { double area(); default String text() { return "area " + area(); } }
    interface Visitor<R> { R number(int n); R add(Node a, Node b); }
    interface Node { <R> R accept(Visitor<R> v); }
    interface Thrower { void run() throws Exception; }
    interface Tri<A, B, C, R> { R apply(A a, B b, C c); }

    static class Person {
        final String name; final int age;
        Person(String name, int age) { this.name = name; this.age = age; }
        Person(String name) { this(name, 0); }
        String getName() { return name; }
        int getAge() { return age; }
        boolean isAdult() { return age >= 18; }
        static int byAge(Person a, Person b) { return a.age - b.age; }
        int older(Person p) { return age - p.age; }
        public String toString() { return name + age; }
    }

    private int counter = 10;
    static int calls;
    String label = "L";
    final Supplier<String> field = () -> label + counter;
    static final Function<Integer, Integer> SQUARE = x -> x * x;

    Runnable increments(int by) { return () -> { counter += by; this.counter++; calls++; }; }
    Supplier<Supplier<Integer>> nested(int a) { return () -> { int b = a * 2; return () -> a + b + counter; }; }
    IntSupplier anonymousCounter(int start) {
        int step = 3;
        return new IntSupplier() {
            int count = start;
            String label = "inner";
            @Override public int getAsInt() {
                count += step;
                counter += 100;
                return count + Lambdas.this.counter + label.length() + Lambdas.this.label.length() + helper();
            }
            private int helper() { IntSupplier s = () -> count + step; return s.getAsInt(); }
        };
    }
    String own() { return "own" + counter; }
    static class Sub extends Lambdas {
        @Override String own() { Supplier<String> s = super::own, t = this::extra; return s.get() + t.get(); }
        String extra() { return "extra"; }
    }

    static <T> void sort(T[] a, Comparator<? super T> c) {
        for (int i = 1; i < a.length; i++)
            for (int j = i; j > 0 && c.compare(a[j - 1], a[j]) > 0; j--) { T t = a[j]; a[j] = a[j - 1]; a[j - 1] = t; }
    }
    static <T> String join(T[] a) { String s = ""; for (T t : a) s += t + " "; return s; }
    static <A, B> B[] map(A[] a, IntFunction<B[]> make, Function<? super A, ? extends B> f) {
        B[] result = make.apply(a.length);
        for (int i = 0; i < a.length; i++) result[i] = f.apply(a[i]);
        return result;
    }
    static <A, R> R fold(A[] a, R start, BiFunction<? super R, ? super A, ? extends R> f) {
        R r = start;
        for (A x : a) r = f.apply(r, x);
        return r;
    }
    static <T> T make(Supplier<T> s) { return s.get(); }
    static String which(Runnable r) { r.run(); return "runnable"; }
    static <T> String which(Supplier<T> s) { return "supplier" + s.get(); }
    static int twice(IntUnaryOperator f, int x) { return f.applyAsInt(f.applyAsInt(x)); }
    static String attempt(Thrower t) { try { t.run(); return "fine"; } catch (Exception e) { return e.toString(); } finally { calls++; } }
    static Node num(int n) { return new Node() { public <R> R accept(Visitor<R> v) { return v.number(n); } }; }
    static Node sum(Node a, Node b) { return new Node() { public <R> R accept(Visitor<R> v) { return v.add(a, b); } }; }

    static abstract class Task {
        final String id; String log = "";
        Task(String id) { this.id = id; init(); }
        void init() { log += "base "; }
        abstract int run(int n);
    }

    public static void main(String[] args) {
        Person[] people = {new Person("Eve", 30), new Person("Bob", 17), new Person("Al", 30), new Person("Cy")};
        sort(people, (a, b) -> a.age - b.age); System.out.print(join(people));
        sort(people, Comparator.comparing(Person::getName)); System.out.print(join(people));
        sort(people, Comparator.comparing(p -> p.name.length())); System.out.println(join(people));
        sort(people, Comparator.comparingInt(Person::getAge).reversed().thenComparing(Person::getName)); System.out.print(join(people));
        sort(people, Person::byAge); System.out.print(join(people));
        sort(people, Person::older); System.out.print(join(people));
        sort(people, new Comparator<Person>() { public int compare(Person a, Person b) { return b.name.compareTo(a.name); } });
        System.out.println(join(people));
        Integer[] numbers = {3, 1, 2};
        sort(numbers, Comparator.naturalOrder()); System.out.print(join(numbers));
        sort(numbers, Comparator.reverseOrder()); System.out.print(join(numbers));
        sort(numbers, Integer::compare); System.out.print(join(numbers));
        System.out.println(join(map(people, String[]::new, Person::getName)) + join(map(new String[] {"X", "Yy"}, Person[]::new, Person::new)) + join(map(numbers, Object[]::new, n -> n % 2 == 0 ? "even" : n)));
        System.out.println(fold(numbers, 0, (a, b) -> a + b) + fold(numbers, "", (s, n) -> s + n) + fold(people, 0, (n, p) -> n + p.age) + fold(numbers, 1, Math::max));

        Lambdas l = new Lambdas();
        Runnable r = l.increments(5);
        r.run(); r.run();
        System.out.println(l.counter + " " + calls + l.field.get() + l.nested(4).get().get() + SQUARE.apply(7));
        IntSupplier c = l.anonymousCounter(1000);
        System.out.println(c.getAsInt() + " " + c.getAsInt() + " " + l.counter + new Sub().own());

        Function<Integer, Function<Integer, Integer>> adder = a -> b -> a + b;
        Function<Integer, Integer> plus = adder.apply(3), both = plus.andThen(SQUARE).compose(x -> x * 10);
        System.out.println(adder.apply(1).apply(2) + " " + both.apply(1) + Function.<String>identity().apply("id"));
        Predicate<String> empty = String::isEmpty, odd = s -> s.length() % 2 == 1;
        System.out.println(empty.negate().and(odd).test("abc") + "" + empty.or(odd).test("ab") + Predicate.not(empty).test(""));
        BinaryOperator<Integer> max = (a, b) -> a > b ? a : b;
        ToIntFunction<String> length = String::length;
        Supplier<Person> maker = () -> new Person("New", 1);
        Tri<Integer, Long, String, String> tri = (a, b, s) -> a + b + s;
        System.out.println(max.apply(3, 9) + length.applyAsInt("four") + maker.get().name + tri.apply(1, 2L, "x") + twice(x -> x * x, 3) + twice(Math::abs, -2));
        System.out.println(which(() -> { calls = 50; }) + which(() -> 5) + which(() -> { return "b"; }) + make(() -> 'c') + make(StringBuilder::new) + make(() -> people[0]).name);
        System.out.println(attempt(() -> { throw new Exception("checked"); }) + attempt(() -> calls++) + attempt(() -> Integer.parseInt("z")) + calls);
        String captured = args.length == 0 ? "cap" : "none";
        final int constant = 4;
        int assigned;
        if (args.length == 0) assigned = 6; else assigned = 7;
        Supplier<String> s = () -> captured + constant + assigned;
        Runnable[] all = new Runnable[3];
        for (int i = 0; i < 3; i++) { int j = i; all[i] = () -> System.out.print(j + captured + " "); }
        for (Runnable x : all) x.run();
        for (String x : new String[] {"p", "q"}) { Runnable y = () -> System.out.print(x); y.run(); }
        System.out.println(s.get());
        Consumer<Object> print = System.out::println;
        print.andThen(o -> System.out.println("then " + o)).accept(3.5);
        Task t = new Task("id" + constant) {
            int seen = 1;
            @Override void init() { super.init(); log += "over" + seen + captured + " "; }
            int run(int n) { return n == 0 ? seen : ++seen + run(n - 1); }
        };
        System.out.println(t.id + t.log + t.run(3));
        Node tree = sum(num(1), sum(num(2), num(3)));
        System.out.println(tree.accept(new Visitor<Integer>() {
            public Integer number(int n) { return n; }
            public Integer add(Node a, Node b) { return a.accept(this) + b.accept(this); }
        }) + tree.accept(new Visitor<String>() {
            public String number(int n) { return "" + n; }
            public String add(Node a, Node b) { return "(" + a.accept(this) + "+" + b.accept(this) + ")"; }
        }));
        Shape square = () -> 2.25;
        Object o = square;
        System.out.println(square.text() + (o instanceof Shape) + (o instanceof Runnable) + o.equals(square) + o.toString().startsWith("fun.Lambdas$$Lambda") + new Object() { public String toString() { return "anon" + captured; } });
        Supplier<Integer> bad = () -> null;
        try { int n = bad.get(); } catch (NullPointerException e) { System.out.println("npe"); }
        try { Person nobody = null; Supplier<String> q = nobody::getName; } catch (NullPointerException e) { System.out.println("npe2"); }
        BooleanSupplier flag = args.length > 3 ? () -> true : () -> false;
        Callable2<String> call = (Callable2<String>) () -> "cast" + flag.getAsBoolean();
        System.out.println(call.call() + ((Supplier<String>) () -> "x").get() + switch (constant) { case 4 -> make(() -> "sw"); default -> ""; });
        int[] box = {0};
        Runnable recursive = new Runnable() { public void run() { if (box[0]++ < 3) this.run(); } };
        recursive.run();
        UnaryOperator<String> up = String::toUpperCase; Function<String, Integer> parse = Integer::parseInt; Function<Object, String> show = String::valueOf;
        BiFunction<String, Integer, Character> at = String::charAt; IntFunction<int[]> array = int[]::new; Supplier<StringBuilder> sb = StringBuilder::new;
        System.out.println(box[0] + up.apply("up") + parse.apply("12") + show.apply(null) + at.apply("hey", 1) + array.apply(3).length + sb.get().append("sb"));
    }
    interface Callable2<V> { V call(); }
}
