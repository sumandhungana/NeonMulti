import static java.util.stream.Collectors.*;
import static java.util.Map.Entry.comparingByKey;
import static java.lang.Math.PI;
import static java.lang.Math.max;

import java.io.BufferedReader;
import java.io.StringReader;
import java.util.*;
import java.util.function.*;
import java.util.regex.Pattern;
import java.util.stream.*;

/** What streams do when, and their less common methods. */
public class Streams2 {
    static <T> T log(String name, T t) { System.out.print(name + t + " "); return t; }
    static void fails(String name, Runnable r) { try { r.run(); System.out.println(name + " passed"); } catch (RuntimeException e) { System.out.println(name + ": " + e); } }
    static class NotFound extends Exception { NotFound(String text) { super(text); } }
    static String find(List<String> all, String start) throws NotFound { return all.stream().filter(s -> s.startsWith(start)).findFirst().orElseThrow(() -> new NotFound("no " + start)); }
    static double sum(Stream<? extends Number> all) { double[] sum = new double[1]; all.forEach(n -> sum[0] += n.doubleValue()); return sum[0]; }

    static void order() {
        System.out.println(Stream.of(3, 1, 2, 4).peek(i -> log("a", i)).filter(i -> i != 1).peek(i -> log("b", i)).map(i -> i * 10).limit(2).toList());
        System.out.println(Stream.of(3, 1, 2).peek(i -> log("a", i)).sorted().peek(i -> log("b", i)).findFirst().get());
        System.out.println(IntStream.range(0, 3).peek(i -> log("a", i)).sorted().peek(i -> log("b", i)).sum() + " " + new TreeSet<>(List.of(2, 1)).stream().peek(i -> log("c", i)).sorted().peek(i -> log("d", i)).toList());
        System.out.println(List.of(1, 2, 3).stream().peek(i -> log("never", i)).map(i -> i + 1).count() + " " + Stream.of(1, 2, 3).peek(i -> log("seen", i)).filter(i -> i > 1).count());
        System.out.println(Stream.of(1, 2, 3).peek(i -> log("p", i)).skip(1).peek(i -> log("q", i)).toList() + " " + Stream.of(5, 6).peek(i -> log("never", i)).skip(1).count());
        System.out.println(Stream.of(1, 2).flatMap(i -> Stream.of(i, i * 10).peek(j -> log("in", j))).peek(j -> log("out", j)).anyMatch(j -> j == 10));
        System.out.println(Stream.of(1, 5, 2, 6, 1).dropWhile(i -> i < 5).toList() + " " + Stream.of(1, 5, 2).takeWhile(i -> log("t", i) < 5).toList());
        System.out.println(Stream.generate(new Supplier<Integer>() { int n; public Integer get() { return log("g", n++); } }).limit(3).toList());
        System.out.println(Stream.iterate(1, i -> log("f", i) + 1).limit(3).toList());
        List<Integer> late = new ArrayList<>(List.of(1)); Stream<Integer> stream = late.stream(); late.add(2); System.out.println(stream.toList());
        Iterator<Integer> it = Stream.of(1, 2, 3).peek(i -> log("i", i)).iterator(); it.next(); System.out.println(it.hasNext() + " " + it.next());
        PrimitiveIterator.OfInt ints = IntStream.range(5, 7).iterator(); while (ints.hasNext()) log("n", ints.nextInt()); System.out.println();
        System.out.println(Stream.concat(Stream.of("a"), Stream.of("b", "c")).toList() + " " + Stream.concat(List.of(1).stream(), Stream.empty()).count() + IntStream.concat(IntStream.of(1), IntStream.range(8, 10)).boxed().toList());
    }
    static void errors() {
        Stream<Integer> used = Stream.of(1); used.toList();
        fails("used", used::toList); fails("twice", () -> { Stream<Integer> s = Stream.of(1); s.map(i -> i); s.map(i -> i); });
        fails("limit", () -> Stream.of(1).limit(-1)); fails("skip", () -> IntStream.of(1).skip(-2)); fails("null", () -> Stream.of(1).map(null));
        fails("first", () -> Stream.of((Integer) null).findFirst()); fails("duplicate", () -> Stream.of("a", "bb", "c").collect(toMap(String::length, s -> s)));
        fails("key", () -> Stream.of("a").collect(groupingBy(s -> (String) null))); fails("list", () -> Stream.of(1).toList().add(2)); fails("empty", () -> IntStream.empty().max().getAsInt());
        fails("store", () -> Stream.of("a", 1).toArray(String[]::new)); fails("value", () -> Stream.of("a").collect(toMap(s -> s, s -> null)));
        fails("range", () -> Arrays.stream(new int[2], 1, 3)); fails("fixed", () -> Stream.of(1).collect(toUnmodifiableList()).add(1)); fails("parts", () -> Stream.of(1).collect(partitioningBy(i -> true)).clear());
        try { System.out.println(find(List.of("ab", "cd"), "c") + find(List.of(), "x")); } catch (NotFound e) { System.out.println(e.getMessage()); }
        fails("optional", () -> Optional.empty().orElseThrow(IllegalStateException::new));
    }
    static void collectors() {
        List<String> words = List.of("kiwi", "fig", "plum", "apple", "date", "lime");
        System.out.println("" + words.stream().collect(groupingBy(String::length, TreeMap::new, collectingAndThen(toList(), l -> l.get(l.size() - 1)))));
        System.out.println(words.stream().collect(groupingBy(String::length, mapping(w -> w.charAt(0), joiningChars()))));
        System.out.println("" + words.stream().collect(teeing(counting(), joining("+"), (n, s) -> n + ":" + s)));
        System.out.println(words.stream().collect(groupingBy(w -> w.contains("i"), filtering(w -> w.length() > 3, toList()))) + " " + words.stream().collect(partitioningBy(w -> w.length() == 4, counting())));
        System.out.println("" + words.stream().collect(flatMapping(w -> w.chars().mapToObj(c -> (char) c), toCollection(TreeSet::new))));
        System.out.println(words.stream().collect(minBy(Comparator.naturalOrder())).get() + words.stream().collect(reducing((a, b) -> b)).get() + words.stream().collect(reducing(0, String::length, Integer::sum)) + words.stream().collect(summingLong(String::length)));
        System.out.println(words.stream().collect(Collector.of(() -> new int[1], (a, w) -> a[0] += w.length(), (a, b) -> a, a -> a[0])) + " " + words.stream().collect(ArrayList<String>::new, ArrayList::add, ArrayList::addAll).size());
        System.out.println(words.stream().collect(groupingBy(String::length, groupingBy(w -> w.charAt(w.length() - 1), TreeMap::new, toList()))));
        System.out.println(words.stream().collect(toMap(String::length, w -> 1, Integer::sum)).entrySet().stream().sorted(comparingByKey()).map(e -> e.getKey() + "x" + e.getValue()).collect(joining(",")));
        System.out.println(words.stream().collect(toMap(Function.identity(), String::length, (a, b) -> a, LinkedHashMap::new)) + " " + words.stream().collect(averagingDouble(w -> w.length() / 10.0)));
        System.out.println(words.stream().reduce(0, (n, w) -> n + w.length(), Integer::sum) + " " + words.stream().reduce("", String::concat));
    }
    static Collector<Character, ?, String> joiningChars() { return Collector.of(StringBuilder::new, StringBuilder::append, StringBuilder::append, StringBuilder::toString); }
    public static void main(String[] args) {
        order(); errors(); collectors();
        System.out.println(DoubleStream.of(0.1, 0.2, 0.3, 1e16, -1e16, 0.7).sum() + " " + IntStream.range(0, 10).mapToDouble(i -> 0.1).sum() + " " + DoubleStream.of(1, Double.POSITIVE_INFINITY).sum() + " " + DoubleStream.generate(() -> 0.1).limit(7).average().getAsDouble());
        System.out.println(DoubleStream.of(1.5, 2, Double.NaN).max() + " " + LongStream.of(4, 6).summaryStatistics() + " " + DoubleStream.of(0.1, 0.7).summaryStatistics() + " " + new IntSummaryStatistics());
        DoubleSummaryStatistics one = DoubleStream.of(0.1, 0.2).summaryStatistics(), two = DoubleStream.of(0.3).summaryStatistics(); one.combine(two); System.out.println(one.getSum() + " " + one.getCount());
        System.out.println(OptionalInt.of(3) + " " + OptionalDouble.empty() + " " + OptionalLong.of(5).equals(OptionalLong.of(5)) + OptionalInt.empty().orElse(7) + " " + Optional.of("x").stream().toList());
        System.out.println(new Random(5).ints(5, 0, 100).boxed().toList() + " " + new Random(5).doubles(2).boxed().toList() + " " + new Random(9).ints(3).sum() + " " + new Random(1).ints(1, 7).limit(6).boxed().toList());
        System.out.println(Pattern.compile("\\d").splitAsStream("a1b2c").toList() + " " + new BufferedReader(new StringReader("x\ny")).lines().map(String::toUpperCase).toList() + " " + Stream.of("a1", "b").filter(Pattern.compile("[0-9]").asPredicate()).count());
        try (Stream<Integer> s = Stream.of(1, 2).onClose(() -> System.out.print("closed "))) { System.out.println(s.map(i -> i + 1).onClose(() -> System.out.print("second ")).toList()); } System.out.println();
        Stream.Builder<String> builder = Stream.builder(); builder.add("p").add("q").accept("r"); System.out.println(builder.build().collect(joining()) + sum(Stream.of(1, 2.5, 3L)) + max(1, 2) + (PI > 3));
        System.out.println(IntStream.rangeClosed(Integer.MAX_VALUE - 1, Integer.MAX_VALUE).count() + " " + IntStream.range(5, 1).count() + " " + LongStream.range(0, 1L << 40).skip(7).limit(1L << 35).count() + " " + IntStream.range(0, 30_000_000).filter(i -> i % 3 == 0).asLongStream().sum());
        StringJoiner joiner = new StringJoiner(", ", "{", "}"); joiner.setEmptyValue("none"); System.out.print(joiner + " "); System.out.println(joiner.add("a").add("b") + " " + joiner.length());
        System.out.println(Stream.of(1, 2, 3, 4).parallel().isParallel() + " " + List.of(3, 4).parallelStream().mapToInt(x -> x).sum() + " " + IntStream.of(3, 3, 1).distinct().mapToObj(Integer::toString).collect(joining("/")) + " " + Stream.of(1.0f, 2L, 'c').map(Object::toString).toList());
    }
}
