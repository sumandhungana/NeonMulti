import java.util.*;
import java.util.function.*;
import java.util.stream.*;

/** One use of streams per line, in the different ways that programs are written. */
public class StreamStyles {
    record P(String name, int age) {}
    static final List<String> W = List.of("kiwi", "fig", "to", "plum", "a", "to");
    static final List<Integer> N = List.of(4, 1, 3, 5, 2);
    static final Map<String, Integer> M = Map.of("one", 1, "two", 2, "nine", 9);
    static final List<P> PS = List.of(new P("Bo", 30), new P("Al", 25), new P("Bo", 41)); static String show(Object o) { return o instanceof int[] a ? Arrays.toString(a) : o instanceof double[] d ? Arrays.toString(d) : o instanceof Object[] b ? Arrays.deepToString(b) : String.valueOf(o); } 
    static void f0() { Map<Integer, List<String>> r = W.stream().collect(Collectors.groupingBy(String::length)); System.out.println("0 " + show(r)); }
    static void f1() { Map<Integer, Set<String>> r = W.stream().collect(Collectors.groupingBy(String::length, Collectors.toSet())); System.out.println("1 " + show(r)); }
    static void f2() { Map<Integer, Set<Character>> r = W.stream().collect(Collectors.groupingBy(w -> w.length(), Collectors.mapping(w -> w.charAt(0), Collectors.toSet()))); System.out.println("2 " + show(r)); }
    static void f3() { TreeMap<Integer, List<String>> r = W.stream().collect(Collectors.groupingBy(String::length, TreeMap::new, Collectors.toList())); System.out.println("3 " + show(r)); }
    static void f4() { Map<String, Integer> r = W.stream().collect(Collectors.toMap(w -> w, w -> w.length(), (a, b) -> a)); System.out.println("4 " + show(r)); }
    static void f5() { Map<String, Integer> r = new TreeMap<>(W.stream().distinct().collect(Collectors.toMap(Function.identity(), String::length))); System.out.println("5 " + show(r)); }
    static void f6() { LinkedHashMap<String, Integer> r = W.stream().distinct().collect(Collectors.toMap(w -> w, w -> 1, Integer::sum, LinkedHashMap::new)); System.out.println("6 " + show(r)); }
    static void f7() { List<Map.Entry<String, Integer>> r = M.entrySet().stream().sorted(Map.Entry.comparingByValue()).collect(Collectors.toList()); System.out.println("7 " + show(r)); }
    static void f8() { List<Map.Entry<String, Integer>> r = M.entrySet().stream().sorted(Map.Entry.comparingByValue(Comparator.reverseOrder())).toList(); System.out.println("8 " + show(r)); }
    static void f9() { List<Map.Entry<String, Integer>> r = M.entrySet().stream().sorted(Collections.reverseOrder(Map.Entry.comparingByValue())).toList(); System.out.println("9 " + show(r)); }
    static void f10() { String r = M.entrySet().stream().map(e -> e.getKey() + "=" + e.getValue()).sorted().collect(Collectors.joining("&")); System.out.println("10 " + show(r)); }
    static void f11() { Map<String, Integer> r = M.entrySet().stream().filter(e -> e.getValue() > 1).collect(Collectors.toMap(Map.Entry::getKey, Map.Entry::getValue)); System.out.println("11 " + show(r)); }
    static void f12() { Map<Integer, String> r = M.entrySet().stream().collect(Collectors.toMap(e -> e.getValue(), e -> e.getKey(), (a, b) -> a + b)); System.out.println("12 " + show(r)); }
    static void f13() { Map<String, Integer> r = M.entrySet().stream().sorted(Map.Entry.comparingByKey()).collect(Collectors.toMap(Map.Entry::getKey, Map.Entry::getValue, (a, b) -> a, LinkedHashMap::new)); System.out.println("13 " + show(r)); }
    static void f14() { Optional<Map.Entry<String, Integer>> r = M.entrySet().stream().max(Map.Entry.comparingByValue()); System.out.println("14 " + show(r)); }
    static void f15() { String r = M.entrySet().stream().max(Comparator.comparing(Map.Entry::getValue)).get().getKey(); System.out.println("15 " + show(r)); }
    static void f16() { String r = Collections.max(M.entrySet(), Map.Entry.comparingByValue()).getKey(); System.out.println("16 " + show(r)); }
    static void f17() { int r = M.values().stream().mapToInt(Integer::intValue).sum(); System.out.println("17 " + show(r)); }
    static void f18() { int r = M.values().stream().reduce(0, (a, b) -> a + b); System.out.println("18 " + show(r)); }
    static void f19() { Integer r = N.stream().reduce(1, (a, b) -> a * b % 1000); System.out.println("19 " + show(r)); }
    static void f20() { double r = N.stream().mapToInt(x -> x).average().orElse(Double.NaN); System.out.println("20 " + show(r)); }
    static void f21() { List<Integer> r = N.stream().sorted((a, b) -> b - a).collect(Collectors.toList()); System.out.println("21 " + show(r)); }
    static void f22() { List<String> r = W.stream().sorted(Comparator.comparing(String::length)).collect(Collectors.toList()); System.out.println("22 " + show(r)); }
    static void f23() { List<String> r = W.stream().sorted(Comparator.comparing(String::length, Comparator.reverseOrder())).toList(); System.out.println("23 " + show(r)); }
    static void f24() { List<String> r = W.stream().sorted(Comparator.comparing((String w) -> w.length()).reversed().thenComparing(Comparator.naturalOrder())).toList(); System.out.println("24 " + show(r)); }
    static void f25() { List<String> r = W.stream().sorted(Comparator.comparingInt(String::length).thenComparing(w -> w.charAt(0))).toList(); System.out.println("25 " + show(r)); }
    static void f26() { List<P> r = PS.stream().sorted(Comparator.comparing(P::name).thenComparing(P::age, Comparator.reverseOrder())).toList(); System.out.println("26 " + show(r)); }
    static void f27() { List<String> r = PS.stream().filter(p -> p.age() > 20).map(P::name).map(String::toUpperCase).toList(); System.out.println("27 " + show(r)); }
    static void f28() { Map<String, List<Integer>> r = PS.stream().collect(Collectors.groupingBy(P::name, Collectors.mapping(P::age, Collectors.toList()))); System.out.println("28 " + show(r)); }
    static void f29() { Map<String, Integer> r = PS.stream().collect(Collectors.groupingBy(P::name, Collectors.summingInt(P::age))); System.out.println("29 " + show(r)); }
    static void f30() { Map<String, Double> r = PS.stream().collect(Collectors.groupingBy(P::name, Collectors.averagingDouble(P::age))); System.out.println("30 " + show(r)); }
    static void f31() { Map<String, Long> r = PS.stream().collect(Collectors.groupingBy(p -> p.name(), LinkedHashMap::new, Collectors.counting())); System.out.println("31 " + show(r)); }
    static void f32() { Map<String, Optional<P>> r = PS.stream().collect(Collectors.groupingBy(P::name, Collectors.minBy(Comparator.comparing(P::age)))); System.out.println("32 " + show(r)); }
    static void f33() { Map<String, P> r = PS.stream().collect(Collectors.toMap(P::name, p -> p, BinaryOperator.maxBy(Comparator.comparingInt(P::age)))); System.out.println("33 " + show(r)); }
    static void f34() { Map<String, P> r = PS.stream().collect(Collectors.groupingBy(P::name, Collectors.collectingAndThen(Collectors.maxBy(Comparator.comparingInt(P::age)), Optional::get))); System.out.println("34 " + show(r)); }
    static void f35() { Map<Boolean, Long> r = N.stream().collect(Collectors.partitioningBy(n -> n % 2 == 0, Collectors.counting())); System.out.println("35 " + show(r)); }
    static void f36() { List<Integer> r = N.stream().collect(Collectors.partitioningBy(n -> n > 3)).get(true); System.out.println("36 " + show(r)); }
    static void f37() { Map<Boolean, Map<Integer, List<String>>> r = W.stream().collect(Collectors.partitioningBy(w -> w.length() > 2, Collectors.groupingBy(String::length))); System.out.println("37 " + show(r)); }
    static void f38() { List<Integer> r = Stream.of(N, N).flatMap(Collection::stream).distinct().collect(Collectors.toList()); System.out.println("38 " + show(r)); }
    static void f39() { List<List<Integer>> r = IntStream.range(0, 3).mapToObj(i -> N.subList(i, i + 2)).collect(Collectors.toList()); System.out.println("39 " + show(r)); }
    static void f40() { List<String> r = IntStream.range(0, W.size()).filter(i -> i % 2 == 0).mapToObj(W::get).collect(Collectors.toList()); System.out.println("40 " + show(r)); }
    static void f41() { List<String> r = IntStream.range(0, W.size()).mapToObj(i -> i + ":" + W.get(i)).toList(); System.out.println("41 " + show(r)); }
    static void f42() { String r = "hello".chars().mapToObj(c -> String.valueOf((char) c)).collect(Collectors.joining(",")); System.out.println("42 " + show(r)); }
    static void f43() { String r = IntStream.rangeClosed(1, 3).mapToObj(i -> "*".repeat(i)).collect(Collectors.joining("\n")); System.out.println("43 " + show(r)); }
    static void f44() { Map<Character, Long> r = "banana".chars().mapToObj(c -> (char) c).collect(Collectors.groupingBy(Function.identity(), Collectors.counting())); System.out.println("44 " + show(r)); }
    static void f45() { Map<Character, Integer> r = "banana".chars().mapToObj(c -> (char) c).collect(Collectors.toMap(c -> c, c -> 1, Integer::sum, TreeMap::new)); System.out.println("45 " + show(r)); }
    static void f46() { char r = "aabbbc".chars().mapToObj(c -> (char) c).collect(Collectors.groupingBy(c -> c, Collectors.counting())).entrySet().stream().max(Map.Entry.comparingByValue()).get().getKey(); System.out.println("46 " + show(r)); }
    static void f47() { boolean r = IntStream.rangeClosed(0, 3).allMatch(i -> "abcddcba".charAt(i) == "abcddcba".charAt(7 - i)); System.out.println("47 " + show(r)); }
    static void f48() { int[] r = N.stream().mapToInt(Integer::intValue).toArray(); System.out.println("48 " + show(r)); }
    static void f49() { Integer[] r = N.stream().filter(x -> x > 2).toArray(Integer[]::new); System.out.println("49 " + show(r)); }
    static void f50() { int[] r = Arrays.stream(new int[] {3, 1, 2}).map(x -> x * x).sorted().toArray(); System.out.println("50 " + show(r)); }
    static void f51() { int[][] r = IntStream.range(0, 3).mapToObj(i -> new int[] {i, i * i}).toArray(int[][]::new); System.out.println("51 " + show(r)); }
    static void f52() { String[] r = Stream.of("b", "a").sorted().toArray(size -> new String[size]); System.out.println("52 " + show(r)); }
    static void f53() { double r = Stream.of(1, 2, 3).mapToDouble(x -> x / 2.0).sum(); System.out.println("53 " + show(r)); }
    static void f54() { double[] r = DoubleStream.iterate(1, x -> x / 2).limit(4).toArray(); System.out.println("54 " + show(r)); }
    static void f55() { long r = Stream.iterate(new long[] {0, 1}, f -> new long[] {f[1], f[0] + f[1]}).limit(50).reduce((a, b) -> b).get()[0]; System.out.println("55 " + show(r)); }
    static void f56() { List<Long> r = Stream.iterate(new long[] {0, 1}, f -> new long[] {f[1], f[0] + f[1]}).limit(8).map(f -> f[0]).toList(); System.out.println("56 " + show(r)); }
    static void f57() { Optional<String> r = W.stream().filter(w -> w.length() == 9).findFirst().or(() -> Optional.of("none")); System.out.println("57 " + show(r)); }
    static void f58() { String r = W.stream().filter(w -> w.startsWith("z")).findFirst().map(String::toUpperCase).orElseGet(() -> "none"); System.out.println("58 " + show(r)); }
    static void f59() { Integer r = Stream.of("1", "2").map(Integer::parseInt).reduce(0, Integer::sum); System.out.println("59 " + show(r)); }
    static void f60() { List<Integer> r = Stream.of("1", "2").map(Integer::valueOf).toList(); System.out.println("60 " + show(r)); }
    static void f61() { Object r = Stream.<Object>of(1, "a", 2.5).filter(o -> o instanceof Integer).map(o -> (Integer) o).findFirst().get(); System.out.println("61 " + show(r)); }
    static void f63() { List<Integer> r = new ArrayList<>(); N.stream().map(n -> n + 1).forEach(r::add); System.out.println("63 " + show(r)); }
    static void f64() { Set<Integer> r = Stream.of(3, 1, 2).collect(Collectors.toCollection(() -> new TreeSet<Integer>(Comparator.reverseOrder()))); System.out.println("64 " + show(r)); }
    static void f65() { int r = W.stream().map(String::length).max(Comparator.comparing(Function.identity())).get(); System.out.println("65 " + show(r)); }
    static void f66() { List<Integer> r = N.stream().filter(((Predicate<Integer>) n -> n > 2).negate()).toList(); System.out.println("66 " + show(r)); }
    static void f67() { List<Integer> r = N.stream().filter(Predicate.not(n -> n > 2)).toList(); System.out.println("67 " + show(r)); }
    static void f68() { Function<List<Integer>, Integer> f = l -> l.stream().mapToInt(x -> x).sum(); int r = f.apply(N); System.out.println("68 " + show(r)); }
    static void f69() { Supplier<Stream<Integer>> s = () -> N.stream().filter(x -> x > 1); long r = s.get().count() + s.get().mapToInt(x -> x).sum(); System.out.println("69 " + show(r)); }
    static void f70() { Collection<List<String>> r = W.stream().collect(Collectors.groupingBy(String::length)).values(); System.out.println("70 " + show(r)); }
    static void f71() { boolean r = W.stream().map(w -> w.length()).collect(Collectors.toSet()).containsAll(List.of(1, 2)); System.out.println("71 " + show(r)); }
    static void f72() { Map<String, Map<Boolean, Long>> r = PS.stream().collect(Collectors.groupingBy(P::name, Collectors.partitioningBy(p -> p.age() > 30, Collectors.counting()))); System.out.println("72 " + show(r)); }
    static void f73() { double r = PS.stream().collect(Collectors.teeing(Collectors.summingInt(P::age), Collectors.counting(), (a, b) -> (double) a / b)); System.out.println("73 " + show(r)); }
    static void f74() { List<String> r = Stream.of("a,b", "c").map(x -> x.split(",")).flatMap(Arrays::stream).toList(); System.out.println("74 " + show(r)); }
    static void f75() { String r = Stream.of("x", "y").reduce("", (a, b) -> b + a); System.out.println("75 " + show(r)); }
    static void f76() { Map<Integer, Long> r = N.stream().collect(Collectors.groupingBy(n -> n % 3, Collectors.filtering(n -> n > 1, Collectors.counting()))); System.out.println("76 " + show(r)); }
    static void f77() { int r = N.stream().mapToInt(n -> n).filter(n -> n > 1).boxed().map(n -> n * 2).mapToInt(Integer::intValue).max().orElseThrow(); System.out.println("77 " + show(r)); }
    static void f78() { List<P> r = PS.stream().map(p -> new P(p.name() + "!", p.age() + 1)).sorted((a, b) -> Integer.compare(a.age(), b.age())).toList(); System.out.println("78 " + show(r)); }
    static void f79() { var r = PS.stream().collect(Collectors.groupingBy(P::name)).entrySet().stream().map(e -> Map.entry(e.getKey(), e.getValue().size())).sorted(Map.Entry.comparingByKey()).toList(); System.out.println("79 " + show(r)); }
    static void f80() { List<String> r = Arrays.asList(5, 3).stream().map(n -> { if (n > 4) return "big"; return "small"; }).toList(); System.out.println("80 " + show(r)); }
    static void f81() { long r = Stream.of(1, 2, 3).filter(n -> { int m = n * n; return m > 2; }).count(); System.out.println("81 " + show(r)); }
    public static void main(String[] args) {
        f0(); f1(); f2(); f3(); f4(); f5(); f6(); f7(); f8(); f9(); f10(); f11(); f12(); f13(); f14(); f15(); f16(); f17(); f18(); f19(); f20(); f21(); f22(); f23(); f24(); f25(); f26(); f27(); f28(); f29(); f30(); f31(); f32(); f33(); f34(); f35(); f36(); f37(); f38(); f39(); f40(); f41(); f42(); f43(); f44(); f45(); f46(); f47(); f48(); f49(); f50(); f51(); f52(); f53(); f54(); f55(); f56(); f57(); f58(); f59(); f60(); f61(); f63(); f64(); f65(); f66(); f67(); f68(); f69(); f70(); f71(); f72(); f73(); f74(); f75(); f76(); f77(); f78(); f79(); f80(); f81();
    }
}
