import java.io.*;
import java.util.*;

public class OldCollections {
    enum Day { MONDAY, TUESDAY, WEDNESDAY, THURSDAY, FRIDAY, SATURDAY, SUNDAY }
    enum Operation {
        ADD { int apply(int a, int b) { return a + b; } },
        TIMES { int apply(int a, int b) { return a * b; } };
        abstract int apply(int a, int b);
    }
    enum Quiet { A, B; static { System.out.println("Quiet starts"); } }
    static void fails(Runnable action) {
        try {
            action.run();
            System.out.println("no exception");
        } catch (RuntimeException e) {
            System.out.println(e.getClass().getName() + (e instanceof NullPointerException ? "" : ": " + e.getMessage()));
        }
    }
    static <E extends Enum<E>> String constants(Class<E> type) {
        return type.getSimpleName() + Arrays.toString(type.getEnumConstants());
    }

    public static void main(String[] args) throws Exception {
        Vector<Integer> vector = new Vector<>();
        for (int i = 0; i < 12; i++) vector.add(i * i);
        System.out.println(vector + " " + vector.size() + " " + vector.capacity());
        vector.insertElementAt(-1, 3);
        vector.addElement(7);
        vector.removeElementAt(0);
        vector.removeElement(9);
        vector.setElementAt(100, 0);
        vector.remove(Integer.valueOf(16));
        System.out.println(vector + " " + vector.firstElement() + " " + vector.lastElement() + " " + vector.elementAt(2) + " " + vector.indexOf(25, 1) + " " + vector.lastIndexOf(7) + " " + vector.contains(4));
        vector.addAll(2, List.of(5, 6));
        vector.removeIf(n -> n % 2 == 0);
        vector.sort(Comparator.reverseOrder());
        vector.setSize(6);
        System.out.println(vector + " " + vector.equals(new ArrayList<>(vector)) + " " + vector.hashCode() + " " + vector.subList(1, 3));
        for (Enumeration<Integer> e = vector.elements(); e.hasMoreElements(); ) System.out.print(e.nextElement() + ";");
        System.out.println(Collections.list(vector.elements()) + " " + new Vector<>(5, 3).capacity());
        fails(() -> vector.get(6));
        fails(() -> vector.get(-1));
        fails(() -> vector.elementAt(7));
        fails(() -> vector.add(9, 1));
        fails(() -> vector.set(8, 1));
        fails(() -> vector.remove(8));
        fails(() -> vector.removeElementAt(-3));
        fails(() -> { for (Integer i : vector) vector.add(1); });
        fails(() -> new Vector<String>().firstElement());
        fails(() -> new Vector<String>(-1));
        Stack<String> stack = new Stack<>();
        stack.push("a");
        stack.push("b");
        System.out.println(stack + " " + stack.peek() + stack.search("a") + stack.pop() + stack.pop() + stack.empty() + (stack instanceof Vector));
        fails(stack::pop);
        fails(() -> stack.get(0));

        Hashtable<String, Integer> table = new Hashtable<>();
        Random random = new Random(3);
        for (int i = 0; i < 40; i++) table.put("k" + random.nextInt(50), i);
        for (int i = 0; i < 9; i++) table.remove("k" + i);
        System.out.println(table + " " + table.size());
        System.out.println(table.keySet() + " " + table.values() + " " + table.contains(5) + " " + table.containsKey("k20"));
        StringBuilder order = new StringBuilder();
        for (Enumeration<String> keys = table.keys(); keys.hasMoreElements(); ) order.append(keys.nextElement());
        for (Enumeration<Integer> values = table.elements(); values.hasMoreElements(); ) order.append(values.nextElement());
        System.out.println(order);
        table.merge("k20", 1, Integer::sum);
        table.computeIfAbsent("new", String::length);
        table.entrySet().removeIf(e -> e.getValue() > 20);
        System.out.println(table + " " + table.equals(new HashMap<>(table)) + " " + new Hashtable<>(Map.of("one", 1)) + " " + table.getOrDefault("none", -1));
        fails(() -> table.put(null, 1));
        fails(() -> table.put("x", null));
        fails(() -> table.get(null));
        fails(() -> { for (String key : table.keySet()) table.put(key + "x", 1); });
        Hashtable<Object, Integer> collisions = new Hashtable<>(3, 0.5f);
        for (int i = -10; i < 10; i++) collisions.put(i * 7, i);
        System.out.println(collisions);

        Properties defaults = new Properties();
        defaults.setProperty("color", "red");
        defaults.setProperty("size", "10");
        Properties properties = new Properties(defaults);
        properties.load(new StringReader("# comment \\\n! another\n\n  name = Neon Multi  \nurl:http://x.y/z?a=b\nempty\nspaced   value here\n"
                + "long = one, \\\n   two, \\\r\n\tthree\nesc\\ aped\\=key = tab\\there \\u0041\\\\ \\q\nsize=20\nlast=1\\"));
        for (String name : new TreeSet<>(properties.stringPropertyNames())) System.out.println("[" + name + "]=[" + properties.getProperty(name) + "]");
        System.out.println(properties.getProperty("none") + properties.getProperty("none", "other") + properties.getProperty("color") + properties.size() + properties.containsKey("color") + properties.get("size"));
        System.out.println(properties);
        System.out.println(Collections.list(properties.propertyNames()).size() + " " + properties.keySet());
        fails(() -> { try { new Properties().load(new StringReader("a=\\u12")); } catch (IOException e) { } });
        fails(() -> properties.setProperty("a", null));
        fails(() -> properties.getProperty(null));

        EnumMap<Day, String> map = new EnumMap<>(Day.class);
        map.put(Day.FRIDAY, "fish");
        map.put(Day.MONDAY, "moon");
        map.put(Day.SUNDAY, null);
        System.out.println(map + " " + map.size() + " " + map.get(Day.FRIDAY) + map.get(Day.TUESDAY) + map.containsKey(Day.SUNDAY) + map.containsValue(null) + map.get("x") + map.containsKey(null));
        for (Map.Entry<Day, String> e : map.entrySet()) if (e.getValue() == null) e.setValue("sun");
        map.merge(Day.MONDAY, "!", String::concat);
        map.computeIfAbsent(Day.TUESDAY, d -> d.name().toLowerCase());
        map.keySet().remove(Day.FRIDAY);
        System.out.println(map + " " + map.remove(Day.SUNDAY) + map.remove(Day.SUNDAY) + " " + map.equals(new HashMap<>(map)) + " " + new EnumMap<>(map).size() + new EnumMap<Day, String>(new HashMap<>(map)));
        fails(() -> map.put(null, ""));
        fails(() -> new EnumMap<Day, String>(new HashMap<Day, String>()));

        EnumSet<Day> weekend = EnumSet.of(Day.SUNDAY, Day.SATURDAY), work = EnumSet.complementOf(weekend);
        System.out.println(weekend + " " + work + " " + EnumSet.range(Day.TUESDAY, Day.THURSDAY) + EnumSet.noneOf(Day.class) + EnumSet.allOf(Day.class).size());
        work.removeAll(EnumSet.of(Day.MONDAY, Day.FRIDAY, Day.SUNDAY));
        work.add(Day.SATURDAY);
        System.out.println(work + " " + work.contains(Day.MONDAY) + work.contains(null) + work.add(Day.SATURDAY) + work.equals(Set.of(Day.TUESDAY, Day.WEDNESDAY, Day.THURSDAY, Day.SATURDAY)) + EnumSet.copyOf(List.of(Day.FRIDAY, Day.MONDAY)) + EnumSet.copyOf(work).size());
        fails(() -> EnumSet.range(Day.FRIDAY, Day.MONDAY));
        fails(() -> EnumSet.copyOf(new ArrayList<Day>()));
        System.out.println(EnumSet.allOf(Operation.class) + " " + EnumSet.of(Operation.TIMES) + " " + Operation.ADD.getDeclaringClass() + " " + Operation.ADD.getClass() + " " + Day.MONDAY.getDeclaringClass());
        System.out.println(constants(Day.class) + constants(Operation.class) + Day.class.isEnum() + Operation.ADD.getClass().isEnum() + String.class.isEnum() + (String.class.getEnumConstants() == null));
        Class<Quiet> quiet = Quiet.class;
        System.out.println("Quiet is known");
        System.out.println(quiet.getEnumConstants().length);
    }
}
