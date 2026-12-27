import java.util.*;
import java.util.function.*;

/** Lists, queues, `Arrays` and `Collections`. */
public class Collections1 {
    static class Range implements Iterable<Integer> {
        final int from, to;
        Range(int from, int to) { this.from = from; this.to = to; }
        public Iterator<Integer> iterator() {
            return new Iterator<Integer>() {
                int next = from;
                public boolean hasNext() { return next < to; }
                public Integer next() { if (!hasNext()) throw new NoSuchElementException("end"); return next++; }
            };
        }
    }
    record Person(String name, int age) { }

    static String attempt(Runnable r) { try { r.run(); return "ok"; } catch (RuntimeException e) { return e.toString(); } }
    static <T extends Collection<Integer>> T filled(T c) { for (int i : new Range(0, 6)) c.add(i * 7 % 5); return c; }
    static int total(Iterable<? extends Number> all) { int t = 0; for (Number n : all) t += n.intValue(); return t; }

    static void lists(List<String> a) {
        a.add("b"); a.add("a"); a.add(1, "c"); a.addAll(Arrays.asList("d", null, "a")); a.addAll(2, List.of("x", "y"));
        System.out.print(a + " " + a.size() + a.indexOf("a") + a.lastIndexOf("a") + a.contains(null) + a.contains("q") + a.get(3) + a.set(3, "z") + a.remove(0) + a.remove("a") + a.remove("nope"));
        a.remove(null);
        System.out.print(a + "" + a.equals(new LinkedList<>(a)) + a.hashCode() + a.isEmpty());
        ListIterator<String> i = a.listIterator();
        while (i.hasNext()) { int k = i.nextIndex(); String s = i.next(); if (s.equals("z")) i.remove(); else if (s.equals("x")) i.add("new" + k); else i.set(s + k); }
        while (i.hasPrevious()) System.out.print(i.previous() + i.previousIndex() + ",");
        a.sort(null); System.out.print(a); a.sort(Comparator.comparing(String::length).thenComparing(Comparator.reverseOrder())); System.out.print(a);
        a.replaceAll(String::toUpperCase); a.removeIf(s -> s.startsWith("D")); a.forEach(s -> System.out.print(s + ";"));
        List<String> sub = a.subList(1, 3); sub.set(0, "sub"); sub.add("end"); System.out.print(sub + "" + a + sub.size()); sub.clear(); System.out.println(a + "" + sub.isEmpty());
        System.out.println(attempt(() -> a.get(9)) + attempt(() -> a.get(-1)) + attempt(() -> a.add(7, "")) + attempt(() -> a.subList(2, 1)) + attempt(() -> { for (String s : a) a.add("more"); }) + attempt(() -> a.iterator().remove()) + attempt(() -> a.set(20, "")));
        a.clear(); System.out.println(a + attempt(() -> a.iterator().next()) + a.equals(List.of()));
    }

    static void deques(Deque<Integer> d) {
        d.push(1); d.add(2); d.offerFirst(0); d.addLast(3); d.offer(4);
        System.out.print(d + " " + d.peek() + d.peekLast() + d.pop() + d.pollLast() + d.poll() + d.getFirst() + d.getLast() + d.size());
        for (int i = 0; i < 20; i++) { d.addLast(i); if (i % 3 == 0) d.removeFirst(); }
        System.out.print(d); d.remove(12); d.removeLastOccurrence(9); d.removeIf(x -> x % 5 == 0);
        for (Iterator<Integer> i = d.descendingIterator(); i.hasNext(); ) { int x = i.next(); if (x == 14) i.remove(); System.out.print(x + ","); }
        System.out.print(d + "" + d.contains(14) + total(d)); d.clear();
        System.out.println(d.poll() + "" + d.peekFirst() + attempt(d::pop) + attempt(d::getLast) + attempt(d::element));
    }

    public static void main(String[] args) {
        lists(new ArrayList<>()); lists(new LinkedList<>()); lists(new Stack<>());
        deques(new ArrayDeque<>()); deques(new LinkedList<>());
        System.out.println(attempt(() -> new ArrayDeque<String>().add(null)) + filled(new ArrayList<>()) + filled(new PriorityQueue<>()) + filled(new Stack<>()).peek());
        PriorityQueue<Person> q = new PriorityQueue<>(Comparator.comparingInt(Person::age).thenComparing(Person::name));
        for (String s : new String[] {"eve", "bob", "al", "dora", "cy", "fay"}) q.add(new Person(s, s.length() * 10 % 7));
        System.out.print(q.size() + "" + q.peek() + q.contains(new Person("al", 6)) + q.remove(new Person("cy", 6)) + q);
        while (!q.isEmpty()) System.out.print(q.poll().name() + " ");
        System.out.println(attempt(q::remove));
        PriorityQueue<Integer> heap = new PriorityQueue<>(List.of(5, 3, 8, 1, 9, 2, 7));
        for (Iterator<Integer> i = heap.iterator(); i.hasNext(); ) if (i.next() % 2 == 1) i.remove();
        System.out.println(heap + " " + new PriorityQueue<>(Collections.reverseOrder()) + filled(new PriorityQueue<Integer>(Collections.reverseOrder())));
        Stack<Character> stack = new Stack<>();
        for (char c : "([x]{y})".toCharArray()) { if ("([{".indexOf(c) >= 0) stack.push(c); else if (")]}".indexOf(c) >= 0) System.out.print(stack.pop()); }
        System.out.println(stack.empty() + attempt(stack::pop) + attempt(stack::peek));

        List<Integer> numbers = new ArrayList<>(List.of(5, 1, 4, 1, 5, 9, 2, 6));
        numbers.remove(Integer.valueOf(4)); numbers.remove(4);
        System.out.println(numbers + " " + Collections.max(numbers) + Collections.min(numbers) + Collections.frequency(numbers, 5) + total(numbers) + Collections.max(numbers, Comparator.reverseOrder()));
        Collections.sort(numbers); System.out.print(numbers + "" + Collections.binarySearch(numbers, 5) + Collections.binarySearch(numbers, 3));
        Collections.reverse(numbers); Collections.swap(numbers, 0, 2); Collections.addAll(numbers, 7, 8); System.out.println(numbers + "" + Collections.nCopies(3, "ab") + Collections.emptyList() + Collections.singletonList(null) + Collections.disjoint(numbers, List.of(100)));
        List<Integer> fixed = List.of(1, 2), view = Collections.unmodifiableList(numbers), array = Arrays.asList(3, 1, 2);
        numbers.set(0, 77); array.set(0, 30); Collections.sort(array);
        System.out.println(view + "" + array + attempt(() -> fixed.add(1)) + attempt(() -> view.set(0, 1)) + attempt(() -> array.add(1)) + attempt(() -> List.of(1, null)) + attempt(() -> fixed.contains(null)) + attempt(() -> array.remove(0)) + attempt(() -> fixed.get(5)));
        int count = 0;
        outer:
        for (int x : new Range(0, 5)) for (long y : new Range(0, 5)) { if (y > x) continue outer; if (x == 4) break outer; count += y; }
        System.out.println(count + "" + total(new Range(1, 5)) + attempt(() -> { Iterator<Integer> i = new Range(0, 0).iterator(); i.next(); }) + attempt(() -> new Range(0, 1).iterator().remove()));

        int[] a = {5, 3, 9, -1, 3}; double[] d = {0.0, -0.0, Double.NaN, 1.5, -2}; char[] c = "hello".toCharArray(); String[] s = {"b", "C", "a"};
        int[] copy = a.clone(); Arrays.sort(a); Arrays.sort(d); Arrays.sort(c); Arrays.sort(s, String::compareTo);
        System.out.println(Arrays.toString(a) + Arrays.toString(copy) + Arrays.toString(d) + new String(c) + Arrays.toString(s) + Arrays.binarySearch(a, 5) + Arrays.equals(a, copy) + Arrays.hashCode(a) + Arrays.hashCode(s) + Arrays.hashCode(d));
        int[][] grid = {{1, 2}, {3}}, other = {{1, 2}, {3}}; long[] big = new long[1000];
        for (int i = 0; i < big.length; i++) big[i] = i * 7919L % 1009; Arrays.sort(big); boolean sorted = true; for (int i = 1; i < big.length; i++) sorted &= big[i - 1] <= big[i];
        String[] grown = Arrays.copyOf(s, 5); Arrays.fill(copy, 1, 3, 0); Integer[] boxed = {3, 1, 2}; Arrays.sort(boxed, Collections.reverseOrder());
        System.out.println(Arrays.deepToString(grid) + Arrays.deepEquals(grid, other) + Arrays.equals(grid, other) + sorted + Arrays.toString(grown) + Arrays.toString(copy) + Arrays.toString(Arrays.copyOfRange(a, 1, 7)) + Arrays.asList(boxed) + (grown instanceof String[]) + grid.clone()[1][0]);
        String[] back = new ArrayList<>(List.of("p", "q")).toArray(new String[0]); Object[] plain = numbers.toArray(); Integer[] made = numbers.toArray(Integer[]::new);
        System.arraycopy(a, 0, a, 1, 4); System.out.println(back.length + back[1] + plain.length + made[1] + Arrays.toString(a) + String.join("-", back) + String.join("+", List.of("1", "2")) + attempt(() -> System.arraycopy(a, 0, a, 3, 4)));
        List<Person> people = new ArrayList<>();
        for (int i = 0; i < 40; i++) people.add(new Person("n" + i, i * 13 % 5));
        people.sort(Comparator.comparing(Person::age)); StringBuilder order = new StringBuilder(); for (Person p : people) order.append(p.name()).append(p.age()); System.out.println(order);
        Optional<String> some = Optional.of("v"), none = Optional.empty();
        System.out.println(some + "" + none + some.map(String::length).get() + none.map(String::length).orElse(-1) + some.filter(x -> x.isEmpty()).isPresent() + none.orElseGet(() -> "gen") + attempt(none::get) + some.equals(Optional.of("v")) + some.flatMap(x -> Optional.of(x + 1)).get());
        some.ifPresent(System.out::println); none.ifPresentOrElse(System.out::println, () -> System.out.println("nothing"));
    }
}
