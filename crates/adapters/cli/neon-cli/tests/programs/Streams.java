import java.util.*;
import java.util.function.*;
import java.util.stream.*;

/** Streams as programs use them every day. */
public class Streams {
    enum Kind { FRUIT, VEGETABLE, OTHER }
    record Item(String name, Kind kind, double price, int count, List<String> tags) { double total() { return price * count; } }
    static class Person {
        private final String name, city; private final int age;
        Person(String name, String city, int age) { this.name = name; this.city = city; this.age = age; }
        String getName() { return name; } String getCity() { return city; } int getAge() { return age; }
        @Override public String toString() { return name + "(" + age + ")"; }
    }
    static final List<Item> ITEMS = List.of(
        new Item("apple", Kind.FRUIT, 0.5, 10, List.of("red", "sweet")), new Item("leek", Kind.VEGETABLE, 1.25, 3, List.of("green")),
        new Item("pear", Kind.FRUIT, 0.7, 4, List.of("green", "sweet")), new Item("beet", Kind.VEGETABLE, 0.9, 7, List.of("red")),
        new Item("salt", Kind.OTHER, 0.35, 1, List.of()));
    static final List<Person> PEOPLE = Arrays.asList(new Person("Ann", "Oslo", 34), new Person("Bob", "Rome", 27), new Person("Cid", "Oslo", 19),
        new Person("Dee", "Bern", 45), new Person("Eve", "Rome", 27));

    static boolean isPrime(int n) { return n > 1 && IntStream.rangeClosed(2, (int) Math.sqrt(n)).noneMatch(d -> n % d == 0); }
    static <T, R> List<R> convert(Collection<? extends T> all, Function<? super T, ? extends R> f) { return all.stream().<R>map(f).collect(Collectors.toList()); }

    static void basics() {
        List<Integer> numbers = Arrays.asList(5, 3, 8, 1, 9, 2, 8);
        System.out.println(numbers.stream().filter(n -> n % 2 == 0).map(n -> n * n).collect(Collectors.toList()));
        System.out.println(numbers.stream().mapToInt(Integer::intValue).sum() + " " + numbers.stream().mapToInt(i -> i).max().getAsInt() + " " + numbers.stream().reduce(0, Integer::sum) + " " + numbers.stream().reduce(Integer::max).get());
        System.out.println(numbers.stream().sorted().distinct().map(String::valueOf).collect(Collectors.joining(", ", "[", "]")));
        System.out.println(numbers.stream().sorted(Comparator.reverseOrder()).limit(3).toList() + " " + numbers.stream().skip(5).toList());
        System.out.println(Stream.of("one", "two", "three", "four").collect(Collectors.toMap(w -> w, String::length)));
        System.out.println(Arrays.stream(new int[] {3, 1, 2}).boxed().sorted(Collections.reverseOrder()).map(Object::toString).collect(Collectors.joining("-")));
        System.out.println(IntStream.range(0, 5).mapToObj(i -> "x" + i).toList() + " " + IntStream.rangeClosed(1, 5).reduce(1, (a, b) -> a * b));
        System.out.println(IntStream.range(0, 60).filter(Streams::isPrime).boxed().collect(Collectors.toList()));
        String[] words = "the quick brown fox jumps over the lazy dog".split(" ");
        System.out.println(Arrays.stream(words).map(String::toUpperCase).filter(w -> w.length() > 3).toList() + Arrays.toString(Stream.of(words).sorted(Comparator.comparing(String::length).thenComparing(Comparator.naturalOrder())).toArray(String[]::new)));
        Map<String, Long> counts = Arrays.stream(words).collect(Collectors.groupingBy(Function.identity(), Collectors.counting()));
        counts.entrySet().stream().sorted(Map.Entry.<String, Long>comparingByValue().reversed().thenComparing(Map.Entry.comparingByKey())).limit(3).forEach(e -> System.out.print(e.getKey() + "=" + e.getValue() + " "));
        System.out.println();
        System.out.println("hello world".chars().filter(c -> "aeiou".indexOf(c) >= 0).count() + " " + "banana".chars().mapToObj(c -> (char) c).collect(Collectors.groupingBy(c -> c, TreeMap::new, Collectors.counting())));
        System.out.println(new StringBuilder("abc").chars().sum() + " " + "a\nb\r\n\nc".lines().map(l -> "<" + l + ">").collect(Collectors.joining()));
        System.out.println(Stream.of(List.of(1, 2), List.of(3), List.<Integer>of()).flatMap(List::stream).map(i -> i + 1).toList() + " " + Stream.of("a b", "c").flatMap(s -> Arrays.stream(s.split(" "))).toList());
        System.out.println(numbers.stream().anyMatch(n -> n > 8) + " " + numbers.stream().allMatch(n -> n > 0) + " " + numbers.stream().noneMatch(n -> n > 9) + " " + numbers.stream().filter(n -> n > 5).findFirst().orElse(-1) + " " + numbers.stream().filter(n -> n > 50).findAny().isPresent());
        System.out.println(numbers.stream().min(Comparator.naturalOrder()).get() + " " + numbers.stream().max(Integer::compare).get() + " " + numbers.stream().count());
        System.out.println(convert(List.of(1.5, 2.5), d -> d * 2) + " " + Stream.iterate(1, x -> x * 2).limit(10).toList() + Stream.iterate(1, x -> x < 50, x -> x * 3).toList());
    }
    static void items() {
        System.out.println(ITEMS.stream().collect(Collectors.groupingBy(Item::kind, () -> new EnumLikeMap<>(), Collectors.mapping(Item::name, Collectors.toList()))));
        System.out.printf("%.2f %.3f%n", ITEMS.stream().mapToDouble(Item::total).sum(), ITEMS.stream().mapToDouble(Item::price).average().orElse(0));
        System.out.println(ITEMS.stream().max(Comparator.comparingDouble(Item::total)).map(Item::name).orElse("none"));
        System.out.println(ITEMS.stream().flatMap(i -> i.tags().stream()).distinct().sorted().collect(Collectors.joining("|")));
        Map<Boolean, List<String>> parts = ITEMS.stream().collect(Collectors.partitioningBy(i -> i.count() > 3, Collectors.mapping(i -> i.name(), Collectors.toList())));
        System.out.println(parts + " " + parts.get(true).size());
        Map<Kind, Double> totals = ITEMS.stream().collect(Collectors.toMap(Item::kind, Item::total, Double::sum, TreeMap::new)); System.out.println(totals);
        for (Map.Entry<Kind, Integer> e : new TreeMap<>(ITEMS.stream().collect(Collectors.groupingBy(Item::kind, Collectors.summingInt(Item::count)))).entrySet()) System.out.print(e.getKey() + ":" + e.getValue() + " ");
        System.out.println(ITEMS.stream().collect(Collectors.summarizingDouble(Item::price)));
        System.out.println(ITEMS.stream().map(Item::count).collect(Collectors.reducing(0, (a, b) -> a + b)) + " " + ITEMS.stream().collect(Collectors.averagingInt(Item::count)));
    }
    static class EnumLikeMap<K, V> extends TreeMap<K, V> { }
    static void people() {
        Map<String, List<Person>> byCity = PEOPLE.stream().collect(Collectors.groupingBy(Person::getCity));
        byCity.forEach((city, all) -> System.out.print(city + all + " ")); System.out.println();
        System.out.println(PEOPLE.stream().sorted(Comparator.comparingInt(Person::getAge).thenComparing(Person::getName, Comparator.reverseOrder())).map(Person::getName).toList());
        Map<String, Double> average = PEOPLE.stream().collect(Collectors.groupingBy(p -> p.getCity(), TreeMap::new, Collectors.averagingInt(p -> p.getAge()))); System.out.println(average);
        Map<String, Optional<Person>> oldest = PEOPLE.stream().collect(Collectors.groupingBy(Person::getCity, Collectors.maxBy(Comparator.comparingInt(Person::getAge))));
        oldest.values().stream().map(o -> o.map(Person::getName).orElse("?")).sorted().forEach(System.out::print); System.out.println();
        System.out.println(PEOPLE.stream().collect(Collectors.collectingAndThen(Collectors.toList(), List::size)) + " " + PEOPLE.stream().map(Person::getName).collect(Collectors.toCollection(TreeSet::new)).first());
        IntSummaryStatistics ages = PEOPLE.stream().mapToInt(Person::getAge).summaryStatistics();
        System.out.println(ages + " " + ages.getAverage() + " " + ages.getMax());
        List<Map.Entry<String, List<Person>>> entries = new ArrayList<>(byCity.entrySet()); entries.sort((a, b) -> b.getValue().size() - a.getValue().size() != 0 ? b.getValue().size() - a.getValue().size() : a.getKey().compareTo(b.getKey()));
        System.out.println(entries.stream().map(e -> e.getKey() + e.getValue().size()).collect(Collectors.toList()));
        Set<Integer> ids = PEOPLE.stream().map(p -> p.getAge()).collect(Collectors.toSet()); System.out.println(ids.size() + " " + ids.contains(45));
    }
    public static void main(String[] args) {
        basics(); items(); people();
        int[][] grid = {{1, 2, 3}, {4, 5, 6}};
        System.out.println(Arrays.stream(grid).flatMapToInt(Arrays::stream).sum() + " " + Arrays.stream(grid).map(Arrays::toString).collect(Collectors.joining(";")) + " " + Arrays.stream(grid).mapToInt(row -> Arrays.stream(row).max().getAsInt()).boxed().toList());
        int[] squares = IntStream.iterate(1, i -> i + 1).map(i -> i * i).takeWhile(i -> i < 60).toArray(); System.out.println(Arrays.toString(squares));
        System.out.println(LongStream.rangeClosed(1, 20).reduce(1, (a, b) -> a * b) + " " + DoubleStream.of(1.5, 2.5, 4).map(Math::sqrt).sum() + " " + IntStream.of(1, 2, 4).average().getAsDouble());
    }
}
