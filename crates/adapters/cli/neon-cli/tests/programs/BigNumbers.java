// Calculates with random numbers. A hash of all results is printed after every 200.
import java.math.*;
import java.util.*;
public class BigNumbers {
    static long seed = 42;
    static int next(int n) { seed = seed * 6364136223846793005L + 1442695040888963407L; return (int) ((seed >>> 33) % n); }
    static long hash = 7; static int lines;
    static void show(String what, Object o) {
        String s = what + " " + o; for (int i = 0; i < s.length(); i++) hash = hash * 31 + s.charAt(i);
        if (lines++ % 40 == 0) System.out.println(s); 
        if (lines % 200 == 0) System.out.println(lines + " " + hash);
    }
    interface Op { Object run(); }
    static void t(String what, Op op) {
        try { Object o = op.run(); show(what, o + " " + o.hashCode()); }
        catch (ArithmeticException | NumberFormatException e) { show(what, e.getClass().getName() + e.getMessage()); }
    }
    static String digits(int n) { StringBuilder b = new StringBuilder(); for (int i = 0; i < n; i++) b.append((char) ('0' + (next(4) == 0 ? 0 : next(5) == 0 ? 9 : next(10)))); return b.toString(); }
    static BigInteger big() {
        switch (next(6)) {
            case 0: return BigInteger.valueOf(next(21) - 10);
            case 1: { BigInteger p = BigInteger.ONE.shiftLeft(next(200)); p = p.add(BigInteger.valueOf(next(3) - 1)); return next(2) == 0 ? p : p.negate(); }
            case 2: return BigInteger.valueOf(seed);
            default: return new BigInteger((next(2) == 0 ? "-" : "") + digits(1 + next(90)));
        }
    }
    static String dec() {
        String s = (next(3) == 0 ? "-" : "") + digits(1 + next(next(3) == 0 ? 40 : 6));
        if (next(3) > 0) s += "." + digits(next(12));
        if (next(4) == 0) s += "e" + (next(41) - 20);
        return s;
    }
    static void ints() {
        BigInteger a = big(), b = big(); int k = next(130) - 10, r = 2 + next(35);
        t("add", () -> a.add(b)); t("sub", () -> a.subtract(b)); t("mul", () -> a.multiply(b));
        t("div", () -> a.divide(b)); t("rem", () -> a.remainder(b)); t("mod", () -> a.mod(b)); t("gcd", () -> a.gcd(b));
        t("mul-div", () -> a.multiply(b).divide(b).equals(a));
        t("shl", () -> a.shiftLeft(k)); t("shr", () -> a.shiftRight(k)); t("bits", () -> a.bitLength() + " " + a.getLowestSetBit() + " " + a.testBit(Math.abs(k)));
        t("cmp", () -> a.compareTo(b) + " " + a.equals(b) + " " + a.min(b) + a.max(b) + a.signum() + a.negate() + a.abs());
        t("conv", () -> a.intValue() + " " + a.longValue() + " " + a.doubleValue() + " " + a.floatValue());
        t("exact", () -> a.longValueExact()); t("exact", () -> a.intValueExact());
        t("radix", () -> a.toString(r) + " " + new BigInteger(a.toString(r), r).equals(a));
        t("pow", () -> a.pow(next(6))); t("sqrt", () -> a.sqrt()); 
        t("modpow", () -> a.modPow(BigInteger.valueOf(next(50) - 5), b)); t("inv", () -> a.modInverse(b));
    }
    static void decs() {
        BigDecimal a = new BigDecimal(dec()), b = new BigDecimal(dec()); int k = next(30) - 8; RoundingMode m = RoundingMode.values()[next(8)];
        t("new", () -> a + " " + a.toPlainString() + " " + a.toEngineeringString() + " " + a.scale() + " " + a.precision() + " " + a.unscaledValue());
        t("add", () -> a.add(b)); t("sub", () -> a.subtract(b)); t("mul", () -> a.multiply(b)); 
        t("div " + a + " " + b, () -> a.divide(b)); t("div " + m + a + " " + b + " " + k, () -> a.divide(b, k, m)); t("div " + m, () -> a.divide(b, m));
        t("rem " + a + " " + b, () -> a.remainder(b)); t("whole " + a + " " + b, () -> a.divideToIntegralValue(b));
        t("scale" + m + a + " " + k, () -> a.setScale(k, m)); t("scale", () -> a.setScale(k));
        t("strip", () -> a.stripTrailingZeros()); t("left", () -> a.movePointLeft(k)); t("right", () -> a.movePointRight(k)); t("ten", () -> a.scaleByPowerOfTen(k));
        t("cmp", () -> a.compareTo(b) + " " + a.equals(b) + " " + a.min(b) + a.max(b) + a.signum() + a.negate() + a.abs());
        t("conv " + a, () -> a.intValue() + " " + a.longValue() + " " + a.doubleValue() + " " + a.floatValue() + " " + a.toBigInteger());
        t("exact " + a, () -> a.longValueExact()); t("exact", () -> a.intValueExact()); t("exact", () -> a.toBigIntegerExact()); t("pow", () -> a.pow(next(5)));
    }
    public static void main(String[] args) {
        for (int i = 0; i < 150; i++) { ints(); decs(); }
        double[] ds = {0, -0.0, 1, 0.1, -2.5, 1e300, 4.9e-324, 1.7976931348623157e308, 123456789.125, 1e22, 1.0/3, 100, Double.NaN, 1/0.0};
        for (double d : ds) { t("d" + d, () -> new BigDecimal(d)); t("v" + d, () -> BigDecimal.valueOf(d)); }
        String[] bad = {"", "-", "+", "+5", "--5", "5-", "1.2.3", ".", ".5", "5.", "-.5", "e5", "1e", "1e+", "1e5x", "1E+5", "abc", "1a", "1e99999999999", "1e00000000000005", "0x10", " 1", "1_0", "0e10", "0.000", "-0", "-0.00", "00012", "1e2147483647", "1e-2147483647", "1e2147483648", "1e-2147483648", "\u0661\u0662", "123456789012345678901234567890x", "12345678x", "1e5.5"};
        for (String s : bad) {
            try { BigDecimal d = new BigDecimal(s); System.out.println(s + " = " + d + " " + d.scale() + " " + d.hashCode() + " " + d.intValue()); } catch (NumberFormatException e) { System.out.println(s + " ! " + e.getMessage()); }
            try { System.out.println(s + " = " + new BigInteger(s)); } catch (NumberFormatException e) { System.out.println(s + " ! " + e.getMessage()); }
            try { System.out.println(s + " = " + new BigInteger(s, 16)); } catch (NumberFormatException e) { System.out.println(s + " ! " + e.getMessage()); }
        }
        System.out.println(lines + " " + hash);
    }
}
