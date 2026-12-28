package shop.model;

public enum Level {
    LOW { public Level next() { return HIGH; } },
    HIGH { public Level next() { return LOW; } };

    public abstract Level next();
}
