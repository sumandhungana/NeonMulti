package shop.model;

import java.util.Objects;

public class Item {
    protected String kind = "goods";
    private final String name;
    final Money price;

    public Item(String name, Money price) {
        this.name = Objects.requireNonNull(name);
        this.price = price;
        Secret.count++;
    }

    public String name() { return name; }

    protected Money total(int count) { return price.times(count); }

    // Code of this package can call what subclasses elsewhere override.
    public static Money totalOf(Item item, int count) { return item.total(count); }

    @Override
    public String toString() { return name + "@" + price; }
}
