package zoo;

/** Inheritance, interfaces, abstract classes, Object, instanceof and casts. */
public class Inheritance {
    interface Named {
        String PREFIX = "the ";
        String name();
        default String title() { return PREFIX + name(); }
        static Named of(String s) { return new Label(s); }
    }

    interface Loud extends Named {
        int volume();
        @Override default String title() { return Named_title() + "!" + volume(); }
        private String Named_title() { return "LOUD " + name(); }
    }

    static final class Label implements Named {
        private final String text;
        Label(String text) { this.text = text; }
        public String name() { return text; }
        @Override public boolean equals(Object o) { return o instanceof Label l && l.text.equals(text); }
        @Override public int hashCode() { return text.hashCode(); }
    }

    static abstract class Animal implements Named {
        static int count;
        protected String name;
        int legs = 4;
        private int id = ++count;

        Animal(String name) {
            this.name = name;
            System.out.print("[" + describe() + "] ");
        }
        abstract String sound();
        String describe() { return name + " says " + sound(); }
        public String name() { return name; }
        int id() { return id; }
        static String kind() { return "animal"; }
        Animal self() { return this; }
        @Override public String toString() { return getName() + id; }
        private String getName() { return "Animal:" + name; }
    }

    static class Dog extends Animal implements Loud {
        String trick = "sit";
        Dog(String name) { super(name); }
        String sound() { return "woof" + trick; }
        public int volume() { return 9; }
        static String kind() { return "dog"; }
        @Override Dog self() { trick += "+"; return this; }
        private String getName() { return "hidden"; }
    }

    static class Puppy extends Dog {
        int legs = 3;
        Puppy() { this("tiny"); }
        Puppy(String name) { super(name + "!"); super.legs++; }
        @Override String sound() { return super.sound() + "?"; }
        String describe() { return super.describe() + legs + super.legs; }
        public String toString() { return "Puppy" + super.toString() + id(); }
    }

    static class Cat extends Animal {
        Cat() { super("cat"); }
        String sound() { return "meow"; }
    }

    static class Bare { }

    static String over(Object o) { return "object"; }
    static String over(Animal a) { return "animal"; }
    static String over(Dog d) { return "dog"; }
    static String over(String s) { return "string"; }

    static String classify(Object o) {
        if (o == null) return "null";
        if (!(o instanceof Animal a)) {
            if (o instanceof String s && s.length() > 2) return "long " + s;
            else if (o instanceof String s) return "short " + s;
            return o instanceof int[] n ? "ints " + n.length : o instanceof Named m ? m.title() : "other";
        }
        return (a instanceof Loud ? "loud " : "quiet ") + a.name + (a instanceof Puppy p && p.legs == 3 || a.legs > 4);
    }

    static int total(Named... all) {
        int sum = 0;
        for (Named n : all) sum += n.name().length();
        return sum;
    }

    public static void main(String[] args) {
        Animal dog = new Dog("rex"), cat = new Cat(), puppy = new Puppy();
        System.out.println();
        Animal[] all = {dog, cat, puppy, null};
        for (Animal a : all) {
            System.out.println(a + " " + over(a) + " " + classify(a) + (a == null ? "" : " " + a.describe() + " " + a.legs + a.title() + a.self()));
        }
        System.out.println(Animal.kind() + Dog.kind() + Puppy.kind() + Puppy.count + ((Puppy) puppy).legs + ((Dog) puppy).legs);
        Named label = Named.of("x");
        System.out.println(label.title() + label.equals(new Label("x")) + label.equals("x") + label.equals(null) + (label.hashCode() == "x".hashCode()) + (label == dog));
        Object[] things = {"text", "ab", label, new int[3], new Bare(), dog, new StringBuilder("sb"), null};
        for (Object o : things) System.out.print(classify(o) + over(o) + "; ");
        System.out.println();
        Object o = "str";
        System.out.println(o + ((String) o).toUpperCase() + o.equals("str") + o.hashCode() + "str".equals(o) + over("s") + over((Object) "s") + (o == "str"));
        o = new Bare();
        System.out.println(o.equals(o) + " " + o.equals(new Bare()) + " " + (o.hashCode() == o.hashCode()) + " " + o.toString().startsWith("zoo.Inheritance$Bare@") + (o instanceof Bare) + (o instanceof Object));
        Animal pick = args.length > 0 ? new Dog("d") : new Cat();
        System.out.println(pick + " " + (args.length == 0 ? dog : puppy) + total(new Named[] {dog, label}));
        Named n = args.length > 3 ? null : label;
        System.out.println(switch (n.name()) { case "x" -> dog; default -> n; });
        System.out.println("" + java(dog, cat) + Second.value + Second.base());
        StringBuilder b = new StringBuilder().append(dog).append((Object) null).insert(0, label.name());
        System.out.println(b);
    }

    static boolean java(Animal a, Animal b) { return a.id() < b.id(); }
}

class First {
    static int base = trace("First");
    static int trace(String s) { System.out.print(s + " "); return s.length(); }
    static int base() { return base; }
}

class Second extends First {
    static int value = trace("Second") + base;
}
