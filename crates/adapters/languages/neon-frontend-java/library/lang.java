// The part of java.lang that NeonMulti provides. The Java frontend compiles the
// methods that a program calls along with it. `native` methods are functions of
// the runtime; the frontend maps their names.

class Math {
    static final double PI = 3.141592653589793;
    static final double E = 2.718281828459045;

    static int max(int a, int b) { return a >= b ? a : b; }
    static int min(int a, int b) { return a <= b ? a : b; }
    static int abs(int a) { return a < 0 ? -a : a; }
    static int floorDiv(int a, int b) {
        int quotient = a / b;
        return (a ^ b) < 0 && quotient * b != a ? quotient - 1 : quotient;
    }
    static int floorMod(int a, int b) {
        int remainder = a % b;
        return (remainder ^ b) < 0 && remainder != 0 ? remainder + b : remainder;
    }

    static long max(long a, long b) { return a >= b ? a : b; }
    static long min(long a, long b) { return a <= b ? a : b; }
    static long abs(long a) { return a < 0 ? -a : a; }
    static long floorDiv(long a, long b) {
        long quotient = a / b;
        return (a ^ b) < 0 && quotient * b != a ? quotient - 1 : quotient;
    }
    static long floorMod(long a, long b) {
        long remainder = a % b;
        return (remainder ^ b) < 0 && remainder != 0 ? remainder + b : remainder;
    }

    static int floorMod(long a, int b) { return (int) floorMod(a, (long) b); }
    static long floorDiv(long a, int b) { return floorDiv(a, (long) b); }

    // Zeros of different signs are equal, but the positive one is larger.
    static float max(float a, float b) {
        return a != a ? a : a == 0 && b == 0 ? a + b : a >= b ? a : b;
    }
    static float min(float a, float b) {
        return a != a ? a : a == 0 && b == 0 ? -(-a - b) : a <= b ? a : b;
    }
    static float abs(float a) { return a <= 0 ? 0 - a : a; }
    static float signum(float a) { return a > 0 ? 1 : a < 0 ? -1 : a; }

    // Zeros of different signs are equal, but the positive one is larger.
    static double max(double a, double b) {
        return a != a ? a : a == 0 && b == 0 ? a + b : a >= b ? a : b;
    }
    static double min(double a, double b) {
        return a != a ? a : a == 0 && b == 0 ? -(-a - b) : a <= b ? a : b;
    }
    static double abs(double a) { return a <= 0 ? 0 - a : a; }
    static double signum(double a) { return a > 0 ? 1 : a < 0 ? -1 : a; }

    // Adding 0.5 and rounding down could round twice.
    static long round(double a) {
        double floor = floor(a);
        return (long) (a - floor >= 0.5 ? floor + 1 : floor);
    }
    static int round(float a) {
        double floor = floor(a);
        return (int) (a - floor >= 0.5 ? floor + 1 : floor);
    }
    static double toRadians(double degrees) { return degrees * 0.017453292519943295; }
    static double toDegrees(double radians) { return radians * 57.29577951308232; }

    static native double sqrt(double a);
    static native double floor(double a);
    static native double ceil(double a);
    static native double rint(double a);
    static native double sin(double a);
    static native double cos(double a);
    static native double tan(double a);
    static native double asin(double a);
    static native double acos(double a);
    static native double atan(double a);
    static native double exp(double a);
    static native double log(double a);
    static native double log10(double a);
    static native double cbrt(double a);
    static native double atan2(double y, double x);
    static native double pow(double base, double exponent);
}

class Byte {
    static final byte MIN_VALUE = -128;
    static final byte MAX_VALUE = 127;
    static final int SIZE = 8;
    static final int BYTES = 1;
}

class Short {
    static final short MIN_VALUE = -32768;
    static final short MAX_VALUE = 32767;
    static final int SIZE = 16;
    static final int BYTES = 2;
}

class Character {
    static final char MIN_VALUE = '\u0000';
    static final char MAX_VALUE = '\uffff';
    static final int SIZE = 16;
    static final int BYTES = 2;
}

class Integer {
    static final int MIN_VALUE = 0x80000000;
    static final int MAX_VALUE = 0x7fffffff;
    static final int SIZE = 32;
    static final int BYTES = 4;

    static int max(int a, int b) { return Math.max(a, b); }
    static int min(int a, int b) { return Math.min(a, b); }
    static int sum(int a, int b) { return a + b; }
}

class Long {
    static final long MIN_VALUE = 0x8000000000000000L;
    static final long MAX_VALUE = 0x7fffffffffffffffL;
    static final int SIZE = 64;
    static final int BYTES = 8;

    static long max(long a, long b) { return Math.max(a, b); }
    static long min(long a, long b) { return Math.min(a, b); }
    static long sum(long a, long b) { return a + b; }
}

class Float {
    static final float MIN_VALUE = 1.4e-45f;
    static final float MAX_VALUE = 3.4028235e+38f;
    static final float MIN_NORMAL = 1.17549435e-38f;
    static final float POSITIVE_INFINITY = 1.0f / 0.0f;
    static final float NEGATIVE_INFINITY = -1.0f / 0.0f;
    static final float NaN = 0.0f / 0.0f;
    static final int SIZE = 32;
    static final int BYTES = 4;

    static boolean isNaN(float a) { return a != a; }
    static boolean isInfinite(float a) { return a == POSITIVE_INFINITY || a == NEGATIVE_INFINITY; }
    static boolean isFinite(float a) { return a - a == 0; }
}

class Double {
    static final double MIN_VALUE = 4.9e-324;
    static final double MAX_VALUE = 1.7976931348623157e+308;
    static final double MIN_NORMAL = 2.2250738585072014e-308;
    static final double POSITIVE_INFINITY = 1.0 / 0.0;
    static final double NEGATIVE_INFINITY = -1.0 / 0.0;
    static final double NaN = 0.0 / 0.0;
    static final int SIZE = 64;
    static final int BYTES = 8;

    static boolean isNaN(double a) { return a != a; }
    static boolean isInfinite(double a) { return a == POSITIVE_INFINITY || a == NEGATIVE_INFINITY; }
    static boolean isFinite(double a) { return a - a == 0; }
}
