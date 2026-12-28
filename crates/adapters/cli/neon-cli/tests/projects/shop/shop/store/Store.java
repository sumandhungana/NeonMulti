package shop.store;

import java.util.LinkedHashMap;
import java.util.Map;
import shop.model.Item;

public class Store {
    public interface Listener {
        void sold(Item item, int count);
    }

    public static class Missing extends RuntimeException {
        Missing(String name) { super("no " + name); }
    }

    private final Map<String, Shelf> shelves = new LinkedHashMap<>();
    private Listener listener = (item, count) -> { };

    public void listen(Listener listener) { this.listener = listener; }

    public void add(Item item, int count) { shelves.put(item.name(), new Shelf(item, count)); }

    public String sell(String name, int count) {
        Shelf shelf = shelves.get(name);
        if (shelf == null) throw new Missing(name);
        shelf.take(count);
        listener.sold(shelf.item, count);
        return shelf.item + ": " + Item.totalOf(shelf.item, count);
    }

    public Map<String, Integer> stock() {
        Map<String, Integer> stock = new LinkedHashMap<>();
        shelves.forEach((name, shelf) -> stock.put(name, shelf.count));
        return stock;
    }
}

class Shelf {
    final Item item;
    int count;

    Shelf(Item item, int count) {
        this.item = item;
        this.count = count;
    }

    void take(int wanted) {
        if (wanted > count) {
            throw new IllegalStateException("only " + count + " of " + item.name());
        }
        count -= wanted;
    }
}
