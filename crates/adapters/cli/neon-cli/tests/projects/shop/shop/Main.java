// A program of several packages. `java` runs it with `javac -sourcepath`.
package shop;

import static shop.model.Money.of;
import static shop.model.Money.Unit.*;

import java.util.*;
import shop.model.*;
import shop.store.Store;
import shop.store.Store.Listener;
import tools.text.Table;

public class Main {
    static int hidden = 7;

    // Has the name of a class in `shop.model`, which is not public.
    static class Secret {
        public String toString() { return "own secret"; }
    }

    static class Discounted extends Item {
        private final int percent;

        Discounted(String name, Money price, int percent) {
            super(name, price);
            this.percent = percent;
        }

        @Override
        protected Money total(int count) {
            Money full = super.total(count);
            return full.minus(full.times(percent).dividedBy(100));
        }

        @Override
        public String toString() { return super.toString() + " -" + percent + "% [" + kind + "]"; }
    }

    static class Counter extends Base {
        int hidden = 100;
        int sum() { return hidden + visible + superHidden(); }
    }

    public static void main(String[] args) {
        Store store = new Store();
        List<String> events = new ArrayList<>();
        store.listen(new Listener() {
            @Override public void sold(Item item, int count) { events.add(count + " x " + item.name()); }
        });
        store.add(new Item("Tea", of(4, EURO)), 10);
        store.add(new Discounted("Cup", of(9, EURO), 25), 4);
        store.add(new shop.model.Item("Pot", Money.of(1999, CENT)) { }, 1);
        System.out.println(store.sell("Tea", 3));
        System.out.println(store.sell("Cup", 2));
        System.out.println(store.sell("Pot", 1));
        System.out.println(events);

        Table table = new Table("name", "left");
        for (Map.Entry<String, Integer> entry : store.stock().entrySet()) {
            table.row(entry.getKey(), String.valueOf(entry.getValue()));
        }
        System.out.print(table);
        System.out.println(new Secret() + " " + hidden + " " + new Counter().sum());
        System.out.println(new Point(1, 2) + " " + new Point(1, 2).equals(new Point(1, 2)));
        System.out.println(Level.valueOf("HIGH").next() + " " + Level.values().length);

        Object[] objects = {
            store, new Discounted("a", of(1, EURO), 1), EURO, table, new Point(0, 0), new shop.store.Point()
        };
        for (Object object : objects) System.out.println(object.getClass().getName());
        try {
            store.sell("Milk", 1);
        } catch (Store.Missing problem) {
            System.out.println(problem.getMessage() + " " + problem);
        }
        System.out.println(Base.created + " " + tools.Tools.twice(21));
        store.sell("Tea", 99);
    }
}
