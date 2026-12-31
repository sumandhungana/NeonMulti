import java.util.*;
import java.util.concurrent.*;
import java.util.stream.*;

public class OrderedViews {
    static void fails(Runnable action) {
        try {
            action.run();
            System.out.println("no exception");
        } catch (RuntimeException e) {
            System.out.println(e.getClass().getName() + ": " + e.getMessage());
        }
    }
    static String show(NavigableMap<Integer, String> m, int key) {
        return m + " " + m.size() + m.isEmpty() + " " + m.firstEntry() + m.lastEntry() + m.lowerKey(key) + "," + m.floorKey(key) + "," + m.ceilingKey(key) + "," + m.higherKey(key) + "," + m.get(key) + m.containsKey(key) + m.navigableKeySet() + m.descendingKeySet() + m.values();
    }
    // Follows a chain of random views and changes, and prints what each step does.
    static long random(long seed) {
        Random random = new Random(seed);
        boolean isReversed = random.nextBoolean();
        NavigableMap<Integer, String> map = isReversed ? new TreeMap<>(Comparator.reverseOrder()) : new TreeMap<>(), base = map;
        long hash = 0;
        for (int step = 0; step < 60; step++) {
            int a = random.nextInt(30), b = random.nextInt(30);
            boolean x = random.nextBoolean(), y = random.nextBoolean();
            String result;
            try {
                switch (random.nextInt(14)) {
                    case 0 -> { map = map.headMap(a, x); result = "head"; }
                    case 1 -> { map = map.tailMap(a, x); result = "tail"; }
                    case 2 -> { map = map.subMap(a, x, b, y); result = "sub"; }
                    case 3 -> { map = map.descendingMap(); result = "down"; }
                    case 4 -> result = "" + map.remove(a);
                    case 5 -> result = "" + map.pollFirstEntry() + map.keySet().remove(b);
                    case 6 -> result = "" + map.pollLastEntry() + map.entrySet().contains(Map.entry(a, "v" + a));
                    case 7 -> { map = base; result = "base"; }
                    case 8 -> { Iterator<Integer> i = map.keySet().iterator(); i.next(); i.next(); i.remove(); result = "" + i.hasNext(); }
                    default -> result = "" + map.put(a, "v" + b);
                }
            } catch (RuntimeException e) {
                result = e.getClass().getName() + e.getMessage();
            }
            hash = hash * 31 + (result + show(map, b) + (map.comparator() == null) + base).hashCode();
        }
        return hash;
    }
    static long randomLists(long seed) {
        Random random = new Random(seed);
        List<List<Integer>> pairs = List.of(new ArrayList<>(), new LinkedList<>(), new Vector<>());
        long hash = 0;
        for (List<Integer> base : pairs) {
            List<Integer> list = base;
            for (int step = 0; step < 60; step++) {
                int a = random.nextInt(8), b = random.nextInt(50);
                String result;
                try {
                    switch (random.nextInt(16)) {
                        case 0, 1 -> { list = list.reversed(); result = "r"; }
                        case 2 -> result = "" + list.remove(a);
                        case 3 -> { list.addFirst(b); result = "f"; }
                        case 4 -> { list.addLast(b); result = "l"; }
                        case 5 -> result = "" + list.removeFirst();
                        case 6 -> result = "" + list.removeLast() + list.getFirst() + list.getLast();
                        case 7 -> { list.add(a, b); result = "a"; }
                        case 8 -> result = "" + list.set(a, b);
                        case 9 -> result = "" + list.addAll(a, List.of(b, b + 1));
                        case 10 -> { list.sort(null); result = "s"; }
                        case 11 -> result = "" + list.remove((Object) b) + list.indexOf(b) + list.lastIndexOf(b);
                        case 12 -> { ListIterator<Integer> i = list.listIterator(a); i.next(); i.set(b); i.add(b + 1); i.previous(); i.previous(); i.remove(); result = "" + i.nextIndex(); }
                        default -> result = "" + list.add(b);
                    }
                } catch (RuntimeException e) {
                    result = e.getClass().getName();
                }
                hash = hash * 31 + (result + list + base + list.hashCode()).hashCode();
            }
        }
        return hash;
    }

    public static void main(String[] args) {
        TreeMap<Integer, String> map = new TreeMap<>();
        for (int i = 0; i < 10; i++) map.put(i * 10, "v" + i);
        System.out.println(show(map.subMap(15, true, 60, false), 40));
        System.out.println(show(map.descendingMap().headMap(30, true), 50));
        System.out.println(map.headMap(20) + " " + map.tailMap(80) + " " + map.subMap(20, 40));
        SortedMap<Integer, String> tail = map.tailMap(50);
        tail.put(55, "new");
        map.remove(60);
        System.out.println(tail + " " + tail.firstKey() + " " + tail.lastKey() + " " + tail.comparator());
        fails(() -> tail.put(5, ""));
        fails(() -> map.subMap(5, 1));
        fails(() -> map.headMap(50).headMap(60));
        fails(() -> map.headMap(50).tailMap(60));
        fails(() -> map.headMap(-1).firstKey());
        fails(() -> { for (Integer key : map.headMap(50).keySet()) map.remove(key); });
        tail.clear();
        System.out.println(map + " " + map.reversed() + " " + map.sequencedKeySet().reversed());

        TreeSet<String> set = new TreeSet<>(List.of("pear", "apple", "fig", "kiwi", "plum"));
        System.out.println(set.headSet("kiwi") + " " + set.tailSet("kiwi", false) + " " + set.subSet("b", "l") + " " + set.descendingSet() + " " + set.reversed().first() + set.getFirst() + set.getLast());
        NavigableSet<String> down = set.descendingSet().tailSet("kiwi", true);
        down.add("banana");
        System.out.println(down + " " + down.ceiling("grape") + down.lower("grape") + down.pollFirst() + down.pollLast() + " " + set + down.contains("plum") + set.descendingIterator().next());
        fails(() -> down.add("zebra"));
        System.out.println(set.stream().map(String::length).toList() + " " + set.headSet("g").stream().sorted().collect(Collectors.joining()));
        System.out.println(new TreeSet<>(set.descendingSet()) + " " + new TreeMap<>(map.descendingMap()));

        long hash = 0;
        for (int seed = 0; seed < 300; seed++) hash = hash * 31 + random(seed);
        System.out.println("views " + hash);
        hash = 0;
        for (int seed = 0; seed < 300; seed++) hash = hash * 31 + randomLists(seed);
        System.out.println("lists " + hash);

        List<Integer> list = new ArrayList<>(List.of(3, 1, 2));
        List<Integer> back = list.reversed();
        System.out.println(back + " " + list.getFirst() + list.getLast() + back.getFirst() + " " + back.stream().map(i -> i * 2).toList() + back.subList(0, 2) + (back.reversed() == list) + back.equals(List.of(2, 1, 3)));
        fails(() -> new ArrayList<Integer>().getFirst());
        fails(() -> List.of(1).removeFirst());
        fails(() -> List.of(1).addFirst(1));
        fails(() -> back.get(3));
        fails(() -> { for (int i : back) list.add(i); });

        Deque<Integer> deque = new ArrayDeque<>(List.of(1, 2, 3)), other = deque.reversed();
        other.addFirst(4);
        other.push(5);
        other.offerLast(0);
        System.out.println(deque + " " + other + " " + other.pop() + other.peekLast() + other.pollLast() + other.getFirst() + " " + deque + other.contains(2) + other.remove(3) + deque);
        LinkedList<Integer> linked = new LinkedList<>(List.of(1, 2, 3));
        linked.reversed().add(0);
        System.out.println(linked + " " + linked.reversed() + linked.reversed().peek() + linked.reversed().poll() + linked);

        LinkedHashMap<String, Integer> ordered = new LinkedHashMap<>();
        for (String s : "one two three four".split(" ")) ordered.put(s, s.length());
        ordered.putFirst("zero", 0);
        ordered.putFirst("three", 33);
        ordered.putLast("one", 11);
        System.out.println(ordered + " " + ordered.firstEntry() + ordered.lastEntry() + ordered.reversed() + ordered.sequencedValues().reversed() + ordered.sequencedKeySet().getFirst());
        ordered.reversed().put("five", 5);
        ordered.reversed().putFirst("six", 6);
        System.out.println(ordered + " " + ordered.pollFirstEntry() + ordered.reversed().pollFirstEntry() + ordered.sequencedEntrySet().removeLast() + ordered + ordered.reversed().equals(ordered));
        fails(() -> ordered.firstEntry().setValue(1));
        fails(() -> { for (String s : ordered.reversed().keySet()) ordered.remove(s); });
        LinkedHashSet<Integer> numbers = new LinkedHashSet<>(List.of(5, 6, 7));
        numbers.addFirst(7);
        numbers.addLast(5);
        numbers.reversed().add(9);
        numbers.reversed().addLast(1);
        System.out.println(numbers + " " + numbers.reversed() + numbers.getFirst() + numbers.getLast() + numbers.removeFirst() + numbers.removeLast() + numbers.reversed().contains(6) + numbers);
        SequencedCollection<Integer> sequence = numbers;
        System.out.println(sequence.reversed() + " " + new LinkedHashMap<Integer, Integer>().firstEntry());
        fails(() -> new LinkedHashSet<Integer>().getFirst());
        fails(() -> new TreeSet<Integer>().addFirst(1));
    }
}
