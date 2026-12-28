package shop.model;

public final class Money {
    public enum Unit {
        CENT(1), EURO(100);

        final int cents;

        Unit(int cents) { this.cents = cents; }
    }

    private final long cents;

    private Money(long cents) { this.cents = cents; }

    public static Money of(long amount, Unit unit) { return new Money(amount * unit.cents); }

    public Money times(int factor) { return new Money(cents * factor); }
    public Money dividedBy(int divisor) { return new Money(cents / divisor); }
    public Money minus(Money other) { return new Money(cents - other.cents); }

    @Override
    public String toString() { return String.format("%d.%02d", cents / 100, cents % 100); }
}
