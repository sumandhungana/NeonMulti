package shop.model;

public abstract class Base {
    public static int created;
    int hidden = 1;
    protected int visible = 20;

    protected Base() { created++; }

    protected int superHidden() { return hidden; }
}
