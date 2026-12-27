import java.util.*;

/** Maps and sets, whose order of iteration has to be that of Java. */
public class Maps {
    enum Color { RED, GREEN, BLUE }
    record Point(int x, int y) { }
    static class Clash implements Comparable<Clash> {
        final int id; Clash(int id) { this.id = id; }
        public int hashCode() { return id % 3; }
        public boolean equals(Object o) { return o instanceof Clash c && c.id == id; }
        public int compareTo(Clash c) { return id - c.id; }
        public String toString() { return "c" + id; }
    }
    static class Cache<K, V> extends LinkedHashMap<K, V> {
        final int limit;
        Cache(int limit) { super(16, 0.75f, true); this.limit = limit; }
        @Override protected boolean removeEldestEntry(Map.Entry<K, V> e) { return size() > limit; }
    }
    static String attempt(Runnable r) { try { r.run(); return "ok"; } catch (RuntimeException e) { return e.toString(); } }

    static void maps(Map<String, Integer> m) {
        String text = "the quick brown fox jumps over the lazy dog and the cat while another quick fox watches from afar";
        String word = "";
        for (char c : (text + " ").toCharArray()) { if (c == ' ') { m.merge(word, 1, Integer::sum); word = ""; } else word += c; }
        System.out.println(m + " " + m.size() + m.get("the") + m.get("none") + m.getOrDefault("none", 7) + m.containsKey("fox") + m.containsValue(3) + m.hashCode());
        System.out.print(m.put("the", 10) + "" + m.put("zebra", 1) + m.remove("dog") + m.remove("dog") + m.putIfAbsent("cat", 5) + m.putIfAbsent("cow", 5) + m.replace("cow", 6) + m.replace("ox", 6) + m.remove("cow", 5) + m.replace("cow", 6, 8));
        System.out.println(m.computeIfAbsent("ant", String::length) + "" + m.computeIfPresent("ant", (k, v) -> v + 1) + m.computeIfPresent("bee", (k, v) -> v) + m.compute("fox", (k, v) -> v == null ? 1 : null) + m.compute("gnu", (k, v) -> v == null ? 1 : null) + m.merge("gnu", 1, (a, b) -> null) + m.containsKey("gnu"));
        for (Map.Entry<String, Integer> e : m.entrySet()) { if (e.getValue() == 10) e.setValue(11); System.out.print(e.getKey() + e.getValue() + " "); }
        for (Iterator<String> i = m.keySet().iterator(); i.hasNext(); ) if (i.next().length() == 5) i.remove();
        m.values().removeIf(v -> v == 2); m.replaceAll((k, v) -> v * 2); m.keySet().remove("cat");
        System.out.println("\n" + m.keySet() + m.values() + m.entrySet() + m.equals(new HashMap<>(m)) + new TreeMap<>(m).equals(m));
        System.out.println(attempt(() -> { for (String k : m.keySet()) m.put(k + "!", 1); }) + attempt(() -> m.forEach((k, v) -> m.remove(k))) + attempt(() -> m.entrySet().iterator().remove()));
        m.clear(); System.out.println(m + "" + m.isEmpty());
    }

    public static void main(String[] args) {
        maps(new HashMap<>()); maps(new LinkedHashMap<>()); maps(new TreeMap<>()); maps(new TreeMap<>(Comparator.comparing(String::length).thenComparing(Comparator.reverseOrder())));
        Map<Object, Object> mixed = new HashMap<>();
        for (int i = -5; i < 40; i += 3) mixed.put(i * 1000003, i); for (long l = 1L << 30; l > 0; l /= 7) mixed.put(l, "l"); for (double d = 0.1; d < 100; d *= 3) mixed.put(d, d);
        mixed.put(null, null); mixed.put('x', true); mixed.put(true, 'x'); mixed.put(new Point(3, 4), "point"); mixed.put(List.of(1, 2), "list"); mixed.put("text", new int[0].length); mixed.put(new HashSet<>(List.of("s", "t")), 1f);
        System.out.println(mixed);
        Set<Integer> set = new HashSet<>(); for (int i = 0; i < 60; i++) set.add(i * i * 31 % 257); System.out.println(set + "" + set.size());
        Set<Integer> copy = new HashSet<>(set), small = new HashSet<>(Arrays.asList(100, 33, 17, 1, 49)); copy.retainAll(Set.of(1, 2, 4, 8, 16, 31)); set.removeAll(copy); System.out.println(copy + "" + set.contains(31) + small + new LinkedHashSet<>(small).equals(small) + small.hashCode() + small.add(1) + small.add(65) + small);
        Map<Clash, Integer> clashes = new HashMap<>(4); for (int i = 0; i < 9; i++) clashes.put(new Clash(i * 5 % 9), i); clashes.remove(new Clash(4)); System.out.println(clashes + "" + clashes.get(new Clash(8)) + clashes.get(new Clash(4)));
        TreeMap<Integer, String> tree = new TreeMap<>(); for (int i = 0; i < 200; i++) tree.put(i * 37 % 211, "v" + i); for (int i = 0; i < 211; i += 2) tree.remove(i);
        System.out.println(tree.size() + " " + tree.firstKey() + tree.lastEntry() + tree.floorKey(100) + tree.ceilingKey(100) + tree.lowerKey(1) + tree.higherEntry(5) + tree.pollFirstEntry() + tree.pollLastEntry().getKey() + tree.size());
        TreeSet<Clash> sorted = new TreeSet<>(clashes.keySet()); System.out.println(sorted + "" + sorted.first() + sorted.last() + sorted.higher(new Clash(2)) + sorted.floor(new Clash(4)) + sorted.pollFirst()); Iterator<Clash> down = sorted.descendingIterator(); while (down.hasNext()) System.out.print(down.next()); System.out.println();
        Cache<String, Integer> cache = new Cache<>(3); for (String s : new String[] {"a", "b", "c", "a", "d", "e", "a", "f"}) cache.put(s, cache.getOrDefault(s, 0) + 1); System.out.println(cache + "" + cache.get("e") + cache);
        Map<Color, List<String>> groups = new TreeMap<>(); for (String s : List.of("rose", "leaf", "sky", "sea", "tomato")) groups.computeIfAbsent(s.length() == 4 ? s.equals("leaf") ? Color.GREEN : Color.RED : s.length() == 3 ? Color.BLUE : Color.RED, k -> new ArrayList<>()).add(s); System.out.println(groups);
        Map<String, Integer> fixed = Map.of("k", 1), view = Collections.unmodifiableMap(groups.isEmpty() ? null : new HashMap<>(fixed));
        System.out.println(fixed + "" + view + attempt(() -> fixed.put("a", 1)) + attempt(() -> view.remove("k")) + attempt(() -> Map.of("a", 1, "a", 2)) + attempt(() -> Set.of(1, 1)) + attempt(() -> new TreeMap<String, String>().put(null, "")).startsWith("java.lang.NullPointerException") + attempt(() -> new TreeSet<Object>().add(new Object() { public String toString() { return "o"; } }) ).startsWith("java.lang.ClassCastException: class Maps$") + fixed.equals(view) + Map.entry("e", 2) + new HashMap<>(Map.of(1, Map.of(2, 3))));
        List<Map.Entry<String, Integer>> entries = new ArrayList<>(Map.of("one", 1, "two", 2, "three", 3).entrySet()); entries.sort(Map.Entry.comparingByValue(Comparator.reverseOrder())); System.out.print(entries); entries.sort(Map.Entry.comparingByKey()); System.out.println(entries);
        Map<Integer, Integer> big = new HashMap<>(); long sum = 0; for (int i = 0; i < 100000; i++) big.merge(i * 7919 % 50021, 1, Integer::sum); for (Map.Entry<Integer, Integer> e : big.entrySet()) sum = sum * 31 + e.getKey() * e.getValue(); System.out.println(big.size() + " " + sum);
        Map<String, Map<String, Integer>> nested = new HashMap<>(); nested.computeIfAbsent("a", k -> new HashMap<>()).put("b", 1); nested.computeIfAbsent("a", k -> new HashMap<>()).merge("b", 5, Integer::sum); System.out.println(nested + "" + nested.get("a").get("b"));
        mixed.clear(); mixed.put("self", mixed); System.out.println(mixed);
    }
}
