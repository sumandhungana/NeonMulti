/** The supported part of Math and the wrapper classes. */
public class MathLibrary {
    static void doubles(double a, double b) {
        System.out.println(a + " " + b + ": " + Math.max(a, b) + " " + Math.min(a, b) + " "
                + Math.abs(a) + " " + Math.signum(a) + " " + Math.floor(a) + " " + Math.ceil(a) + " "
                + Math.rint(a) + " " + Math.round(a) + " " + Math.sqrt(a) + " " + Math.pow(a, b));
        float x = (float) a, y = (float) b;
        System.out.println(Math.max(x, y) + " " + Math.min(x, y) + " " + Math.abs(x) + " "
                + Math.signum(x) + " " + Math.round(x) + " " + Double.isNaN(a) + " "
                + Double.isInfinite(a) + " " + Double.isFinite(a) + " " + Float.isNaN(x));
    }

    static void ints(int a, int b) {
        System.out.println(Math.max(a, b) + " " + Math.min(a, b) + " " + Math.abs(a) + " "
                + Math.floorDiv(a, b) + " " + Math.floorMod(a, b) + " " + Math.floorMod((long) a, b)
                + " " + Math.floorDiv((long) a, b) + " " + Integer.sum(a, b));
    }

    public static void main(String[] args) {
        doubles(0.0, -0.0);
        doubles(0.0, 0.49999999999999994);
        doubles(-0.0, 0.5);
        doubles(-0.0, -3.7);
        doubles(0.5, -0.5);
        doubles(0.5, 1e300);
        doubles(-0.5, 1.5);
        doubles(-0.5, 4503599627370497.5);
        doubles(1.5, 2.5);
        doubles(1.5, 9e18);
        doubles(2.5, -2.5);
        doubles(2.5, -1e19);
        doubles(-2.5, 0.49999999999999994);
        doubles(-2.5, Double.NaN);
        doubles(0.49999999999999994, -3.7);
        doubles(0.49999999999999994, Double.POSITIVE_INFINITY);
        doubles(-3.7, 1e300);
        doubles(-3.7, Double.NEGATIVE_INFINITY);
        doubles(1e300, 4503599627370497.5);
        doubles(1e300, Double.MIN_VALUE);
        doubles(4503599627370497.5, 9e18);
        doubles(4503599627370497.5, 1.0);
        doubles(9e18, -1e19);
        doubles(9e18, -1.0);
        doubles(-1e19, Double.NaN);
        doubles(-1e19, 0.0);
        doubles(Double.NaN, Double.POSITIVE_INFINITY);
        doubles(Double.NaN, -0.0);
        doubles(Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY);
        doubles(Double.POSITIVE_INFINITY, 0.5);
        doubles(Double.NEGATIVE_INFINITY, Double.MIN_VALUE);
        doubles(Double.NEGATIVE_INFINITY, -0.5);
        doubles(Double.MIN_VALUE, 1.0);
        doubles(Double.MIN_VALUE, 1.5);
        doubles(1.0, -1.0);
        doubles(1.0, 2.5);
        doubles(-1.0, 0.0);
        doubles(-1.0, -2.5);
        ints(7, 3);
        ints(-7, 3);
        ints(7, -3);
        ints(-7, -3);
        ints(6, -3);
        ints(Integer.MIN_VALUE, -1);
        ints(Integer.MIN_VALUE, Integer.MAX_VALUE);
        ints(0, 5);
        System.out.println(Math.pow(1, Double.NaN) + " " + Math.pow(-1, Double.POSITIVE_INFINITY) + " " + Math.pow(Double.NaN, 0));
        System.out.println(Math.pow(2, 10) + " " + Math.log10(1000) + " " + Math.exp(0) + " " + Math.log(0) + " " + Math.sin(0) + " " + Math.cos(0) + " " + Math.atan2(0, -1) + " " + Math.cbrt(27));
        System.out.println(Math.PI + " " + Math.E + " " + Math.toRadians(180) + " " + Math.toDegrees(1));
        System.out.println(Byte.MIN_VALUE + " " + Byte.MAX_VALUE + " " + Byte.SIZE + " " + Byte.BYTES);
        System.out.println(Short.MIN_VALUE + " " + Short.MAX_VALUE + " " + Short.SIZE + " " + Short.BYTES);
        System.out.println(Integer.MIN_VALUE + " " + Integer.MAX_VALUE + " " + Integer.SIZE + " " + Integer.BYTES);
        System.out.println(Long.MIN_VALUE + " " + Long.MAX_VALUE + " " + Long.SIZE + " " + Long.BYTES);
        System.out.println(Float.MIN_VALUE + " " + Float.MAX_VALUE + " " + Float.SIZE + " " + Float.BYTES);
        System.out.println(Double.MIN_VALUE + " " + Double.MAX_VALUE + " " + Double.SIZE + " " + Double.BYTES);
        System.out.println((int) Character.MAX_VALUE + " " + Float.MIN_NORMAL + " " + Double.MIN_NORMAL + " " + Float.NEGATIVE_INFINITY);
    }
}
