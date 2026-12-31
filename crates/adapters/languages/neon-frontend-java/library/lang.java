// The part of java.lang that NeonMulti provides. The Java frontend compiles the
// methods that a program calls along with it. `native` methods are functions of
// the runtime; the frontend maps their names. Classes whose names start with `$` are
// used by the compiler, and programs cannot see them.

// Must stay the first class. Strings and arrays extend it as well.
class Object {
    public boolean equals(Object other) { return this == other; }
    public int hashCode() { return $Type.identity(this); }
    public String toString() {
        return $Type.type_name(this) + "@" + Integer.toHexString(hashCode());
    }
    public final Class<?> getClass() { return Class.$of($Type.type_name(this), false); }
    public final void wait() throws InterruptedException { Thread.$wait(this, -1); }
    public final void wait(long milliseconds) throws InterruptedException {
        if (milliseconds < 0) throw new IllegalArgumentException("timeout value is negative");
        Thread.$wait(this, milliseconds == 0 ? -1 : Thread.$nanoseconds(milliseconds));
    }
    public final void notify() { Thread.$notify(this, 0); }
    public final void notifyAll() { Thread.$notify(this, 1); }
    // Only for classes that override it. The compiler rejects calls of this one.
    protected Object clone() throws CloneNotSupportedException { return null; }
}

// The classes from here to `Boolean` must stay in this order. The compiler creates their
// objects with `valueOf` and reads the first field.
abstract class Number {
    public abstract int intValue();
    public abstract long longValue();
    public abstract float floatValue();
    public abstract double doubleValue();
    public byte byteValue() { return (byte) intValue(); }
    public short shortValue() { return (short) intValue(); }
}

final class Byte extends Number implements Comparable<Byte> {
    private final byte value;
    public Byte(byte value) { this.value = value; }
    public byte byteValue() { return (byte) value; }
    public short shortValue() { return (short) value; }
    public int intValue() { return (int) value; }
    public long longValue() { return (long) value; }
    public float floatValue() { return (float) value; }
    public double doubleValue() { return (double) value; }
    static Byte valueOf(byte a) {
            if ($Cache.bytes == null) $Cache.bytes = new Byte[256];
            Byte object = $Cache.bytes[(int) a + 128];
            if (object == null) $Cache.bytes[(int) a + 128] = object = new Byte(a);
            return object;
    }
    static int hashCode(byte a) { return a; }
    static int compare(byte a, byte b) { return a - b; }
    public boolean equals(Object other) { return other instanceof Byte that && value == that.value; }
    static String toString(byte a) { return "" + a; }
    public int hashCode() { return hashCode(value); }
    public String toString() { return "" + value; }
    public int compareTo(Byte other) { return compare(value, other.value); }

    static final byte MIN_VALUE = -128;
    static final byte MAX_VALUE = 127;
    static final int SIZE = 8;
    static final int BYTES = 1;
}

final class Short extends Number implements Comparable<Short> {
    private final short value;
    public Short(short value) { this.value = value; }
    public byte byteValue() { return (byte) value; }
    public short shortValue() { return (short) value; }
    public int intValue() { return (int) value; }
    public long longValue() { return (long) value; }
    public float floatValue() { return (float) value; }
    public double doubleValue() { return (double) value; }
    static Short valueOf(short a) {
        if (a >= -128 && a < 128) {
            if ($Cache.shorts == null) $Cache.shorts = new Short[256];
            Short object = $Cache.shorts[(int) a + 128];
            if (object == null) $Cache.shorts[(int) a + 128] = object = new Short(a);
            return object;
        }
        return new Short(a);
    }
    static int hashCode(short a) { return a; }
    static int compare(short a, short b) { return a - b; }
    public boolean equals(Object other) { return other instanceof Short that && value == that.value; }
    static String toString(short a) { return "" + a; }
    public int hashCode() { return hashCode(value); }
    public String toString() { return "" + value; }
    public int compareTo(Short other) { return compare(value, other.value); }

    static final short MIN_VALUE = -32768;
    static final short MAX_VALUE = 32767;
    static final int SIZE = 16;
    static final int BYTES = 2;
}

final class Character implements Comparable<Character> {
    private final char value;
    public Character(char value) { this.value = value; }
    public char charValue() { return value; }
    static Character valueOf(char a) {
        if (a < 128) {
            if ($Cache.characters == null) $Cache.characters = new Character[128];
            Character object = $Cache.characters[a];
            if (object == null) $Cache.characters[a] = object = new Character(a);
            return object;
        }
        return new Character(a);
    }
    static int hashCode(char a) { return a; }
    static int compare(char a, char b) { return a - b; }
    public boolean equals(Object other) { return other instanceof Character that && value == that.value; }
    public int hashCode() { return hashCode(value); }
    public String toString() { return "" + value; }
    public int compareTo(Character other) { return compare(value, other.value); }

    static final char MIN_VALUE = '\u0000';
    static final char MAX_VALUE = '\uffff';
    static final int SIZE = 16;
    static final int BYTES = 2;

    static boolean isDigit(char c) { return $Text.digit(c) >= 0; }
    static boolean isLetter(char c) { return ($Clock.letter(c) & 1) != 0; }
    static boolean isLetterOrDigit(char c) { return isLetter(c) || isDigit(c); }
    static boolean isAlphabetic(int c) { return ($Clock.letter(c) & 1) != 0; }
    static boolean isUpperCase(char c) { return ($Clock.letter(c) & 2) != 0; }
    static boolean isLowerCase(char c) { return ($Clock.letter(c) & 4) != 0; }
    static int digit(char c, int radix) {
        int value = getNumericValue(c);
        return radix >= 2 && radix <= 36 && value < radix ? value : -1;
    }
    static char forDigit(int digit, int radix) {
        if (radix < 2 || radix > 36 || digit < 0 || digit >= radix) return 0;
        return (char) (digit < 10 ? '0' + digit : 'a' + digit - 10);
    }
    static int charCount(int character) { return character >= 0x10000 ? 2 : 1; }
    static boolean isISOControl(char c) { return isISOControl((int) c); }
    static boolean isISOControl(int c) { return c >= 0 && c < 32 || c >= 127 && c < 160; }
    static int getNumericValue(char c) {
        int digit = $Text.digit(c), letter = c | 32;
        return digit >= 0 ? digit : c < 128 && letter >= 'a' && letter <= 'z' ? letter - 'a' + 10 : -1;
    }
    static boolean isWhitespace(char c) {
        return switch (c) {
            case 9, 10, 11, 12, 13, 28, 29, 30, 31, 32, 0x1680, 0x2028, 0x2029, 0x205f, 0x3000 -> true;
            default -> c >= 0x2000 && c <= 0x200a && c != 0x2007;
        };
    }
    static char toUpperCase(char c) {
        // Greek letters with an iota below become two letters in text, but one here.
        if (c >= 0x1f80 && c <= 0x1faf) return (char) (c | 8);
        if (c == 0x1fb3 || c == 0x1fc3 || c == 0x1ff3) return (char) (c + 9);
        String upper = $String.of(c).toUpperCase();
        return upper.length() == 1 ? upper.charAt(0) : c;
    }
    static char toLowerCase(char c) {
        if (c == 0x130) return 'i';
        String lower = $String.of(c).toLowerCase();
        return lower.length() == 1 ? lower.charAt(0) : c;
    }
    static String toString(char c) { return $String.of(c); }
}

final class Integer extends Number implements Comparable<Integer> {
    private final int value;
    public Integer(int value) { this.value = value; }
    public byte byteValue() { return (byte) value; }
    public short shortValue() { return (short) value; }
    public int intValue() { return (int) value; }
    public long longValue() { return (long) value; }
    public float floatValue() { return (float) value; }
    public double doubleValue() { return (double) value; }
    static Integer valueOf(int a) {
        if (a >= -128 && a < 128) {
            if ($Cache.integers == null) $Cache.integers = new Integer[256];
            Integer object = $Cache.integers[(int) a + 128];
            if (object == null) $Cache.integers[(int) a + 128] = object = new Integer(a);
            return object;
        }
        return new Integer(a);
    }
    static int hashCode(int a) { return a; }
    static int compare(int a, int b) { return a < b ? -1 : a == b ? 0 : 1; }
    public boolean equals(Object other) { return other instanceof Integer that && value == that.value; }
    static Integer valueOf(String text) { return valueOf(parseInt(text)); }
    static int signum(int a) { return a > 0 ? 1 : a < 0 ? -1 : 0; }
    public int hashCode() { return hashCode(value); }
    public String toString() { return "" + value; }
    public int compareTo(Integer other) { return compare(value, other.value); }

    static final int MIN_VALUE = 0x80000000;
    static final int MAX_VALUE = 0x7fffffff;
    static final int SIZE = 32;
    static final int BYTES = 4;

    static int max(int a, int b) { return Math.max(a, b); }
    static int min(int a, int b) { return Math.min(a, b); }
    static int sum(int a, int b) { return a + b; }
    static String toString(int a) { return "" + a; }
    static int parseInt(String text) {
        long value = $Text.parse(text);
        if (value != (int) value) $Throw.number(text);
        return (int) value;
    }
    static int bitCount(int a) { return Long.bitCount(a & 0xffffffffL); }
    static int parseInt(String text, int radix) {
        long value = $Text.parse(text, radix);
        if (value != (int) value) $Throw.number(text);
        return (int) value;
    }
    static String toString(int a, int radix) { return Long.toString(a, radix); }
    static String toBinaryString(int a) { return $Text.bits(a & 0xffffffffL, 1); }
    static String toOctalString(int a) { return $Text.bits(a & 0xffffffffL, 3); }
    static String toHexString(int a) { return $Text.bits(a & 0xffffffffL, 4); }
}

final class Long extends Number implements Comparable<Long> {
    private final long value;
    public Long(long value) { this.value = value; }
    public byte byteValue() { return (byte) value; }
    public short shortValue() { return (short) value; }
    public int intValue() { return (int) value; }
    public long longValue() { return (long) value; }
    public float floatValue() { return (float) value; }
    public double doubleValue() { return (double) value; }
    static Long valueOf(long a) {
        if (a >= -128 && a < 128) {
            if ($Cache.longs == null) $Cache.longs = new Long[256];
            Long object = $Cache.longs[(int) a + 128];
            if (object == null) $Cache.longs[(int) a + 128] = object = new Long(a);
            return object;
        }
        return new Long(a);
    }
    static int hashCode(long a) { return (int) (a ^ a >>> 32); }
    static int compare(long a, long b) { return a < b ? -1 : a == b ? 0 : 1; }
    public boolean equals(Object other) { return other instanceof Long that && value == that.value; }
    static Long valueOf(String text) { return valueOf(parseLong(text)); }
    static int signum(long a) { return a > 0 ? 1 : a < 0 ? -1 : 0; }
    public int hashCode() { return hashCode(value); }
    public String toString() { return "" + value; }
    public int compareTo(Long other) { return compare(value, other.value); }

    static final long MIN_VALUE = 0x8000000000000000L;
    static final long MAX_VALUE = 0x7fffffffffffffffL;
    static final int SIZE = 64;
    static final int BYTES = 8;

    static long max(long a, long b) { return Math.max(a, b); }
    static long min(long a, long b) { return Math.min(a, b); }
    static long sum(long a, long b) { return a + b; }
    static String toString(long a) { return "" + a; }
    static long parseLong(String text) { return $Text.parse(text); }
    static int bitCount(long a) {
        int count = 0;
        for (; a != 0; a &= a - 1) count++;
        return count;
    }
    static long parseLong(String text, int radix) { return $Text.parse(text, radix); }
    static String toString(long a, int radix) {
        if (radix < 2 || radix > 36 || radix == 10) return "" + a;
        String digits = "";
        long rest = a;
        do {
            int digit = (int) Math.abs(rest % radix);
            digits = (char) (digit < 10 ? '0' + digit : 'a' + digit - 10) + digits;
            rest /= radix;
        } while (rest != 0);
        return a < 0 ? "-" + digits : digits;
    }
    static String toBinaryString(long a) { return $Text.bits(a, 1); }
    static String toOctalString(long a) { return $Text.bits(a, 3); }
    static String toHexString(long a) { return $Text.bits(a, 4); }
}

final class Float extends Number implements Comparable<Float> {
    private final float value;
    public Float(float value) { this.value = value; }
    public byte byteValue() { return (byte) value; }
    public short shortValue() { return (short) value; }
    public int intValue() { return (int) value; }
    public long longValue() { return (long) value; }
    public float floatValue() { return (float) value; }
    public double doubleValue() { return (double) value; }
    static Float valueOf(float a) { return new Float(a); }
    static Float valueOf(String text) { return new Float(parseFloat(text)); }
    static float parseFloat(String text) {
        Double.$check(text);
        return $Text.parse_f32(text);
    }
    static int floatToIntBits(float a) { return $Text.bits_f32(a); }
    static int hashCode(float a) { return Record.$hash(a); }
    static int compare(float a, float b) {
        if (a < b) return -1;
        if (a > b) return 1;
        int x = floatToIntBits(a), y = floatToIntBits(b);
        return x == y ? 0 : x < y ? -1 : 1;
    }
    public boolean equals(Object other) { return other instanceof Float that && Record.$same(value, that.value); }
    public boolean isNaN() { return value != value; }
    public boolean isInfinite() { return isInfinite(value); }
    static String toString(float a) { return "" + a; }
    static float sum(float a, float b) { return a + b; }
    static float max(float a, float b) { return Math.max(a, b); }
    static float min(float a, float b) { return Math.min(a, b); }
    public int hashCode() { return hashCode(value); }
    public String toString() { return "" + value; }
    public int compareTo(Float other) { return compare(value, other.value); }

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

final class Double extends Number implements Comparable<Double> {
    private final double value;
    public Double(double value) { this.value = value; }
    public byte byteValue() { return (byte) value; }
    public short shortValue() { return (short) value; }
    public int intValue() { return (int) value; }
    public long longValue() { return (long) value; }
    public float floatValue() { return (float) value; }
    public double doubleValue() { return (double) value; }
    static Double valueOf(double a) { return new Double(a); }
    static long doubleToLongBits(double a) { return $Text.bits_f64(a); }
    static int hashCode(double a) { return Record.$hash(a); }
    static int compare(double a, double b) {
        if (a < b) return -1;
        if (a > b) return 1;
        long x = doubleToLongBits(a), y = doubleToLongBits(b);
        return x == y ? 0 : x < y ? -1 : 1;
    }
    public boolean equals(Object other) { return other instanceof Double that && Record.$same(value, that.value); }
    public boolean isNaN() { return value != value; }
    public boolean isInfinite() { return isInfinite(value); }
    static Double valueOf(String text) { return new Double(parseDouble(text)); }
    static double sum(double a, double b) { return a + b; }
    static double max(double a, double b) { return Math.max(a, b); }
    static double min(double a, double b) { return Math.min(a, b); }
    public int hashCode() { return hashCode(value); }
    public String toString() { return "" + value; }
    public int compareTo(Double other) { return compare(value, other.value); }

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
    static String toString(double a) { return "" + a; }
    static double parseDouble(String text) {
        $check(text);
        return $Text.parse_f64(text);
    }
    static void $check(String text) {
        if (text.trim().isEmpty()) {
            throw new NumberFormatException("empty String");
        }
        if ($Text.is_number(text) == 0) {
            throw new NumberFormatException("For input string: \"" + text.trim() + "\"");
        }
    }
}

final class Boolean implements Comparable<Boolean> {
    private final boolean value;
    public Boolean(boolean value) { this.value = value; }
    public boolean booleanValue() { return value; }
    static final Boolean TRUE = new Boolean(true);
    static final Boolean FALSE = new Boolean(false);
    static Boolean valueOf(boolean a) { return a ? TRUE : FALSE; }
    static Boolean valueOf(String text) { return valueOf(parseBoolean(text)); }
    static int hashCode(boolean a) { return Record.$hash(a); }
    static int compare(boolean a, boolean b) { return a == b ? 0 : a ? 1 : -1; }
    static boolean logicalAnd(boolean a, boolean b) { return a & b; }
    static boolean logicalOr(boolean a, boolean b) { return a | b; }
    static boolean logicalXor(boolean a, boolean b) { return a ^ b; }
    public boolean equals(Object other) { return other instanceof Boolean that && value == that.value; }
    public int hashCode() { return hashCode(value); }
    public String toString() { return "" + value; }
    public int compareTo(Boolean other) { return compare(value, other.value); }

    static boolean parseBoolean(String text) { return "true".equalsIgnoreCase(text); }
    static String toString(boolean a) { return "" + a; }
}

// The objects for small numbers, of which there is only one each.
class $Cache {
    static Byte[] bytes;
    static Short[] shorts;
    static Character[] characters;
    static Integer[] integers;
    static Long[] longs;
}

interface Comparable<T> { int compareTo(T other); }

// `String` implements this and `Comparable`, which the compiler knows.
interface CharSequence {
    int length();
    char charAt(int index);
    CharSequence subSequence(int start, int end);
    String toString();
    default boolean isEmpty() { return length() == 0; }
    default IntStream chars() {
        StringBuilder text = new StringBuilder();
        for (int i = 0; i < length(); i++) text.append(charAt(i));
        return text.toString().chars();
    }
    static int compare(CharSequence a, CharSequence b) {
        int length = Math.min(Objects.requireNonNull(a).length(), Objects.requireNonNull(b).length());
        for (int i = 0; i < length; i++) if (a.charAt(i) != b.charAt(i)) return a.charAt(i) - b.charAt(i);
        return a.length() - b.length();
    }
}

// There is one object for each class that a program asks for.
final class Class<T> {
    // Created when needed, since the compiler adds calls that do not initialize this class.
    private static Class<?>[] $all;
    private static int $count;
    private final String name;
    private final boolean isInterface;

    private Class(String name, boolean isInterface) {
        this.name = name;
        this.isInterface = isInterface;
    }
    static Class<?> $of(String name, boolean isInterface) {
        for (int i = 0; i < $count; i++) if ($all[i].name.equals(name)) return $all[i];
        Class<?> created = new Class<Object>(name, isInterface);
        if ($all == null) $all = new Class<?>[8];
        else if ($count == $all.length) $all = Arrays.copyOf($all, $count * 2);
        $all[$count++] = created;
        return created;
    }
    public String getName() { return name; }
    public String getTypeName() { return isArray() ? $element() + "[]".repeat($dimensions()) : name; }
    public String getSimpleName() {
        String simple = $element();
        simple = simple.substring(simple.lastIndexOf('.') + 1);
        // Classes within methods have a number in front of their names, and some nothing else.
        int start = simple.lastIndexOf('$') + 1;
        if (start > 0) while (start < simple.length() && Character.isDigit(simple.charAt(start))) start++;
        return simple.substring(start) + "[]".repeat($dimensions());
    }
    public String getPackageName() {
        String element = $element();
        int end = element.lastIndexOf('.');
        return end >= 0 ? element.substring(0, end) : isPrimitive() || isArray() && $dimensions() == name.length() - 1 ? "java.lang" : "";
    }
    public boolean isInterface() { return isInterface; }
    public boolean isEnum() { return $Type.enum_constants(name) != null; }
    // Null unless this is an enum.
    @SuppressWarnings("unchecked")
    public T[] getEnumConstants() { return (T[]) $Type.enum_constants(name); }
    @SuppressWarnings("unchecked")
    static <T> Class<T> $enclosing(String name) { return (Class<T>) $of(name.substring(0, name.lastIndexOf('$')), false); }
    public boolean isArray() { return name.startsWith("["); }
    public boolean isPrimitive() {
        switch (name) {
            case "boolean", "byte", "char", "short", "int", "long", "float", "double", "void": return true;
            default: return false;
        }
    }
    private int $dimensions() {
        int count = 0;
        while (name.charAt(count) == '[') count++;
        return count;
    }
    // The name of the innermost elements of an array, or of the class itself.
    private String $element() {
        int count = $dimensions();
        if (count == 0) return name;
        switch (name.charAt(count)) {
            case 'Z': return "boolean";
            case 'B': return "byte";
            case 'C': return "char";
            case 'S': return "short";
            case 'I': return "int";
            case 'J': return "long";
            case 'F': return "float";
            case 'D': return "double";
            default: return name.substring(count + 1, name.length() - 1);
        }
    }
    public String toString() { return (isInterface ? "interface " : isPrimitive() ? "" : "class ") + name; }
}

// The part of java.lang.reflect that needs no names at run time.
final class Array {
    static int getLength(Object array) {
        if (array instanceof Object[] a) return a.length;
        if (array instanceof int[] a) return a.length;
        if (array instanceof long[] a) return a.length;
        if (array instanceof double[] a) return a.length;
        if (array instanceof float[] a) return a.length;
        if (array instanceof byte[] a) return a.length;
        if (array instanceof char[] a) return a.length;
        if (array instanceof short[] a) return a.length;
        if (array instanceof boolean[] a) return a.length;
        Objects.requireNonNull(array);
        throw new IllegalArgumentException("Argument is not an array");
    }
    static Object get(Object array, int index) {
        if (index < 0 || index >= getLength(array)) throw new ArrayIndexOutOfBoundsException();
        if (array instanceof Object[] a) return a[index];
        if (array instanceof int[] a) return a[index];
        if (array instanceof long[] a) return a[index];
        if (array instanceof double[] a) return a[index];
        if (array instanceof float[] a) return a[index];
        if (array instanceof byte[] a) return a[index];
        if (array instanceof char[] a) return a[index];
        if (array instanceof short[] a) return a[index];
        return ((boolean[]) array)[index];
    }
}

class $Type {
    static native int identity(Object object);
    static native String type_name(Object object);
    static native void check_store(Object array, Object value);
    // Creates an array of the same type as another one.
    static native Object[] new_like(Object[] array, int length);
    static native int has_room(int length, int elementSize);
    static native Object[] enum_constants(String name);
}

// The superclass of all enums. The compiler assigns the fields before it calls the
// constructor of the enum. It also adds `values` and `valueOf`.
abstract class Enum<E extends Enum<E>> implements Comparable<E> {
    private String name;
    private int ordinal;

    public final String name() { return name; }
    public final int ordinal() { return ordinal; }
    public String toString() { return name; }
    public final boolean equals(Object other) { return this == other; }
    public final int hashCode() { return super.hashCode(); }
    public final int compareTo(E other) { return ordinal - ((Enum) other).ordinal; }
    // Constants with a body have a class of their own.
    @SuppressWarnings("unchecked")
    public final Class<E> getDeclaringClass() {
        Class<?> own = getClass();
        return own.isEnum() ? (Class<E>) (Object) own : Class.<E>$enclosing(own.getName());
    }

    public static <T extends Enum<T>> T valueOf(Class<T> type, String name) {
        T[] constants = type.getEnumConstants();
        if (constants == null) throw new IllegalArgumentException(type.getName() + " is not an enum class");
        for (T constant : constants) if (constant.name().equals(name)) return constant;
        $missing(name, type.getName().replace('$', '.'));
        return null;
    }

    // Ends `valueOf` for a name that no constant has.
    static void $missing(String name, String type) {
        if (name == null) throw new NullPointerException("Name is null");
        throw new IllegalArgumentException("No enum constant " + type + "." + name);
    }
}

// The superclass of all records. The methods that the compiler adds to records use the
// static ones here.
abstract class Record {
    public abstract boolean equals(Object other);
    public abstract int hashCode();
    public abstract String toString();

    static int $hash(boolean a) { return a ? 1231 : 1237; }
    static int $hash(int a) { return a; }
    static int $hash(long a) { return (int) (a ^ a >>> 32); }
    static int $hash(float a) { return $Text.bits_f32(a); }
    static int $hash(double a) { return $hash($Text.bits_f64(a)); }
    static int $hash(Object a) { return a == null ? 0 : a.hashCode(); }

    // Unlike `==`, these tell zeros of different signs apart, and NaN equals itself.
    static boolean $same(boolean a, boolean b) { return a == b; }
    static boolean $same(long a, long b) { return a == b; }
    static boolean $same(float a, float b) { return $Text.bits_f32(a) == $Text.bits_f32(b); }
    static boolean $same(double a, double b) { return $Text.bits_f64(a) == $Text.bits_f64(b); }
    static boolean $same(Object a, Object b) { return a == b || a != null && a.equals(b); }
}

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

    static double random() {
        if ($Random.$shared == null) $Random.$shared = new Random();
        return $Random.$shared.nextDouble();
    }
    static int addExact(int a, int b) { return toIntExact((long) a + b, "integer overflow"); }
    static int subtractExact(int a, int b) { return toIntExact((long) a - b, "integer overflow"); }
    static int multiplyExact(int a, int b) { return toIntExact((long) a * b, "integer overflow"); }
    static int toIntExact(long a) { return toIntExact(a, "integer overflow"); }
    private static int toIntExact(long a, String problem) {
        if (a != (int) a) throw new ArithmeticException(problem);
        return (int) a;
    }
    static long addExact(long a, long b) {
        long sum = a + b;
        if (((a ^ sum) & (b ^ sum)) < 0) throw new ArithmeticException("long overflow");
        return sum;
    }
    static long subtractExact(long a, long b) {
        long difference = a - b;
        if (((a ^ b) & (a ^ difference)) < 0) throw new ArithmeticException("long overflow");
        return difference;
    }
    static long multiplyExact(long a, long b) {
        long product = a * b;
        if (a != 0 && (product / a != b || a == -1 && b == Long.MIN_VALUE)) throw new ArithmeticException("long overflow");
        return product;
    }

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

class String {
    static String valueOf(boolean a) { return "" + a; }
    static String valueOf(char a) { return "" + a; }
    static String valueOf(int a) { return "" + a; }
    static String valueOf(long a) { return "" + a; }
    static String valueOf(float a) { return "" + a; }
    static String valueOf(double a) { return "" + a; }
    static String valueOf(String a) { return $String.of(a); }
    static String valueOf(Object a) { return "" + a; }
    static String format(String format, Object... arguments) { return $Format.format(format, arguments); }
    static String copyValueOf(char[] a) { return valueOf(a); }
    static String join(CharSequence separator, CharSequence... parts) { return join(separator, Arrays.asList(parts)); }
    static String join(CharSequence separator, Iterable<? extends CharSequence> parts) {
        Objects.requireNonNull(separator);
        StringBuilder text = new StringBuilder();
        boolean isFirst = true;
        for (CharSequence part : parts) {
            if (!isFirst) text.append(separator);
            isFirst = false;
            text.append(String.valueOf(part));
        }
        return text.toString();
    }
    static String valueOf(char[] a) {
        int length = a.length;
        return $Text.from_chars(a);
    }
    static String valueOf(char[] a, int start, int count) {
        if (start < 0 || count < 0 || start > a.length - count) {
            $Throw.part(start, count, a.length);
        }
        char[] part = new char[count];
        System.arraycopy(a, start, part, 0, count);
        return $Text.from_chars(part);
    }
    static String copyValueOf(char[] a, int start, int count) { return valueOf(a, start, count); }
}

// What the checks that the compiler adds do when they fail.
class $Throw {
    // Ends the program because nothing caught an exception.
    static native void fail(String message);
    static void uncaught(Throwable exception) { fail($Trace.text(exception)); }

    static void nullPointer() { throw new NullPointerException(); }
    static void noMatch() { throw new MatchException(null, null); }
    static void divisionByZero() { throw new ArithmeticException("/ by zero"); }
    static void arrayIndex(int index, int length) {
        throw new ArrayIndexOutOfBoundsException("Index " + index + " out of bounds for length "
                + length);
    }
    static void stringIndex(int index, int length) {
        throw new StringIndexOutOfBoundsException("Index " + index + " out of bounds for length "
                + length);
    }
    static void range(int begin, int end, int length) {
        throw new StringIndexOutOfBoundsException("Range [" + begin + ", " + end
                + ") out of bounds for length " + length);
    }
    // For code in other libraries that is not supported.
    static void unsupported(String message) { throw new Error(message); }
    static void part(int start, int count, int length) {
        throw new StringIndexOutOfBoundsException("Range [" + start + ", " + start + " + " + count
                + ") out of bounds for length " + length);
    }
    static void arrayStore(Object value) {
        throw new ArrayStoreException($Type.type_name(value));
    }
    static void negativeSize(int size) { throw new NegativeArraySizeException("" + size); }
    // Only called for lengths that are negative or very large.
    static void checkLength(int length, int elementSize) {
        if (length < 0) negativeSize(length);
        if (length >= Integer.MAX_VALUE - 1) throw new OutOfMemoryError("Requested array size exceeds VM limit");
        if ($Type.has_room(length, elementSize) == 0) throw new OutOfMemoryError("Java heap space");
    }
    static void classCast(Object object, String name) {
        throw new ClassCastException("class " + $Type.type_name(object)
                + " cannot be cast to class " + name);
    }
    static void number(String text) {
        throw new NumberFormatException("For input string: \"" + text + "\"");
    }

    // What the first use of a class throws because of an exception in its initialization, and
    // what later uses throw.
    static Throwable initialization(Throwable exception) {
        if (exception instanceof Error) return exception;
        // The initialization itself is not part of the calls that lead here.
        $Trace.depth--;
        exception = new ExceptionInInitializerError(exception);
        $Trace.depth++;
        return exception;
    }
    // What uses of a class do that is not ready, because its initialization has not ended yet or
    // has failed. The thread that initializes it can go on.
    static void notReady(int number, String name) {
        long[] frames = $Trace.frames;
        int depth = $Trace.depth;
        int hasFailed = class_wait(number);
        $Trace.frames = frames;
        $Trace.depth = depth;
        if (hasFailed != 0) uninitialized(name);
    }
    private static native int class_wait(int number);
    static void uninitialized(String name) {
        $Trace.depth--;
        Error error = new NoClassDefFoundError("Could not initialize class " + name);
        $Trace.depth++;
        throw error;
    }
}

// Describes the calls that lead to an exception. The compiler creates the array, and code
// to keep track of calls from methods of the program. In an element, the upper half is the
// number of the calling method, and the lower half the line.
class $Trace {
    static long[] frames;
    static int depth;

    // Copies the innermost calls, starting with the last one.
    static long[] capture() {
        long[] trace = new long[Math.min(depth, 1024)];
        for (int i = 0; i < trace.length; i++) trace[i] = frames[depth - 1 - i];
        return trace;
    }
    // The name of a method and its source file, as in `Main.main(Main.java`, after `!` for
    // constructors of exceptions.
    static native String describe(int method);
    static native void print_error(String text);
    static native String line_separator();

    // How many calls belong to the creation of the exception itself.
    static int hidden(long[] trace) {
        int count = 0;
        while (count < trace.length && describe((int) (trace[count] >>> 32)).startsWith("!")) count++;
        return count;
    }

    static String text(Throwable exception) {
        StringBuilder text = new StringBuilder();
        add(text, exception, new long[0], "", line_separator(), null);
        return text.toString();
    }
    // Adds an exception that happened because of or during another one. `line` begins a new line.
    private static void add(StringBuilder text, Throwable exception, long[] outer, String title,
            String line, $Seen seen) {
        text.append(title);
        for ($Seen other = seen; other != null; other = other.next) {
            if (other.exception == exception) {
                text.append("[CIRCULAR REFERENCE: ").append(exception).append(']');
                return;
            }
        }
        seen = new $Seen(exception, seen);
        text.append(exception);
        long[] trace = exception.$trace;
        int start = hidden(trace), end = trace.length, other = outer.length;
        while (end > start && other > hidden(outer) && trace[end - 1] == outer[other - 1]) {
            end--;
            other--;
        }
        for (int i = start; i < end; i++) {
            String method = describe((int) (trace[i] >>> 32));
            if (method.startsWith("!")) method = method.substring(1);
            text.append(line).append("\tat ").append(method);
            // Compiled classes do not always say it.
            if ((int) trace[i] != 0) text.append(':').append((int) trace[i]);
            text.append(')');
        }
        if (end < trace.length) {
            text.append(line).append("\t... ").append(trace.length - end).append(" more");
        }
        for (Throwable e : exception.getSuppressed()) {
            add(text, e, trace, line + "\tSuppressed: ", line + "\t", seen);
        }
        Throwable cause = exception.getCause();
        if (cause != null) add(text, cause, trace, line + "Caused by: ", line, seen);
    }
}
// Stands for types in the declarations of other libraries that are not known.
final class $Unknown {
    private $Unknown() { }
}
class $Seen {
    final Throwable exception;
    final $Seen next;
    $Seen(Throwable exception, $Seen next) {
        this.exception = exception;
        this.next = next;
    }
}

class Throwable {
    private String message;
    // The exception itself until it is known whether there is a cause.
    private Throwable cause = this;
    final long[] $trace = $Trace.capture();
    private Throwable[] suppressed = {};

    public Throwable() { }
    public Throwable(String message) { this.message = message; }
    public Throwable(String message, Throwable cause) {
        this.message = message;
        this.cause = cause;
    }
    public Throwable(Throwable cause) {
        this.message = cause == null ? null : cause.toString();
        this.cause = cause;
    }

    public String getMessage() { return message; }
    public String getLocalizedMessage() { return getMessage(); }
    public Throwable getCause() { return cause == this ? null : cause; }
    public Throwable initCause(Throwable cause) {
        if (this.cause != this) {
            throw new IllegalStateException("Can't overwrite cause with "
                    + Objects.toString(cause, "a null"), this);
        }
        if (cause == this) throw new IllegalArgumentException("Self-causation not permitted", this);
        this.cause = cause;
        return this;
    }
    public String toString() {
        String text = getLocalizedMessage(), name = $Type.type_name(this);
        return text != null ? name + ": " + text : name;
    }
    public final void addSuppressed(Throwable exception) {
        if (exception == this) throw new IllegalArgumentException("Self-suppression not permitted", exception);
        if (exception == null) throw new NullPointerException("Cannot suppress a null exception.");
        Throwable[] more = new Throwable[suppressed.length + 1];
        for (int i = 0; i < suppressed.length; i++) more[i] = suppressed[i];
        more[suppressed.length] = exception;
        suppressed = more;
    }
    public final Throwable[] getSuppressed() {
        Throwable[] copy = new Throwable[suppressed.length];
        for (int i = 0; i < copy.length; i++) copy[i] = suppressed[i];
        return copy;
    }
    public void printStackTrace() { $Trace.print_error($Trace.text(this) + $Trace.line_separator()); }
}

class Exception extends Throwable {
    public Exception() { }
    public Exception(String message) { super(message); }
    public Exception(String message, Throwable cause) { super(message, cause); }
    public Exception(Throwable cause) { super(cause); }
}

class RuntimeException extends Exception {
    public RuntimeException() { }
    public RuntimeException(String message) { super(message); }
    public RuntimeException(String message, Throwable cause) { super(message, cause); }
    public RuntimeException(Throwable cause) { super(cause); }
}

class Error extends Throwable {
    public Error() { }
    public Error(String message) { super(message); }
    public Error(String message, Throwable cause) { super(message, cause); }
    public Error(Throwable cause) { super(cause); }
}

class IllegalArgumentException extends RuntimeException {
    public IllegalArgumentException() { }
    public IllegalArgumentException(String message) { super(message); }
    public IllegalArgumentException(String message, Throwable cause) { super(message, cause); }
    public IllegalArgumentException(Throwable cause) { super(cause); }
}

class IllegalMonitorStateException extends RuntimeException {
    public IllegalMonitorStateException() { }
    public IllegalMonitorStateException(String message) { super(message); }
}

class IllegalStateException extends RuntimeException {
    public IllegalStateException() { }
    public IllegalStateException(String message) { super(message); }
    public IllegalStateException(String message, Throwable cause) { super(message, cause); }
    public IllegalStateException(Throwable cause) { super(cause); }
}

class UnsupportedOperationException extends RuntimeException {
    public UnsupportedOperationException() { }
    public UnsupportedOperationException(String message) { super(message); }
    public UnsupportedOperationException(String message, Throwable cause) { super(message, cause); }
    public UnsupportedOperationException(Throwable cause) { super(cause); }
}

class NumberFormatException extends IllegalArgumentException {
    public NumberFormatException() { }
    public NumberFormatException(String message) { super(message); }
}

class ArithmeticException extends RuntimeException {
    public ArithmeticException() { }
    public ArithmeticException(String message) { super(message); }
}

class MatchException extends RuntimeException {
    public MatchException(String message, Throwable cause) { super(message, cause); }
}

class NullPointerException extends RuntimeException {
    public NullPointerException() { }
    public NullPointerException(String message) { super(message); }
}

class ClassCastException extends RuntimeException {
    public ClassCastException() { }
    public ClassCastException(String message) { super(message); }
}

class NegativeArraySizeException extends RuntimeException {
    public NegativeArraySizeException() { }
    public NegativeArraySizeException(String message) { super(message); }
}

class ArrayStoreException extends RuntimeException {
    public ArrayStoreException() { }
    public ArrayStoreException(String message) { super(message); }
}

class IndexOutOfBoundsException extends RuntimeException {
    public IndexOutOfBoundsException() { }
    public IndexOutOfBoundsException(String message) { super(message); }
    public IndexOutOfBoundsException(int index) { super("Index out of range: " + index); }
    public IndexOutOfBoundsException(long index) { super("Index out of range: " + index); }
}

class ArrayIndexOutOfBoundsException extends IndexOutOfBoundsException {
    public ArrayIndexOutOfBoundsException() { }
    public ArrayIndexOutOfBoundsException(String message) { super(message); }
    public ArrayIndexOutOfBoundsException(int index) { super("Array index out of range: " + index); }
}

class StringIndexOutOfBoundsException extends IndexOutOfBoundsException {
    public StringIndexOutOfBoundsException() { }
    public StringIndexOutOfBoundsException(String message) { super(message); }
    public StringIndexOutOfBoundsException(int index) { super("String index out of range: " + index); }
}

class CloneNotSupportedException extends Exception {
    public CloneNotSupportedException() { }
    public CloneNotSupportedException(String message) { super(message); }
}

class ReflectiveOperationException extends Exception {
    public ReflectiveOperationException() { }
    public ReflectiveOperationException(String message) { super(message); }
    public ReflectiveOperationException(String message, Throwable cause) { super(message, cause); }
    public ReflectiveOperationException(Throwable cause) { super(cause); }
}

class ClassNotFoundException extends ReflectiveOperationException {
    public ClassNotFoundException() { }
    public ClassNotFoundException(String message) { super(message); }
    public ClassNotFoundException(String message, Throwable cause) { super(message, cause); }
}

class InterruptedException extends Exception {
    public InterruptedException() { }
    public InterruptedException(String message) { super(message); }
}

class LinkageError extends Error {
    public LinkageError() { }
    public LinkageError(String message) { super(message); }
    public LinkageError(String message, Throwable cause) { super(message, cause); }
}

class ExceptionInInitializerError extends LinkageError {
    public ExceptionInInitializerError() { }
    public ExceptionInInitializerError(Throwable cause) { super(null, cause); }
    public ExceptionInInitializerError(String message) { super(message); }
}

class NoClassDefFoundError extends LinkageError {
    public NoClassDefFoundError() { }
    public NoClassDefFoundError(String message) { super(message); }
}

abstract class VirtualMachineError extends Error {
    public VirtualMachineError() { }
    public VirtualMachineError(String message) { super(message); }
    public VirtualMachineError(String message, Throwable cause) { super(message, cause); }
    public VirtualMachineError(Throwable cause) { super(cause); }
}

class OutOfMemoryError extends VirtualMachineError {
    public OutOfMemoryError() { }
    public OutOfMemoryError(String message) { super(message); }
}

class StackOverflowError extends VirtualMachineError {
    public StackOverflowError() { }
    public StackOverflowError(String message) { super(message); }
}

class AssertionError extends Error {
    public AssertionError() { }
    public AssertionError(String message, Throwable cause) { super(message, cause); }
    public AssertionError(boolean detail) { super("" + detail); }
    public AssertionError(char detail) { super("" + detail); }
    public AssertionError(int detail) { super("" + detail); }
    public AssertionError(long detail) { super("" + detail); }
    public AssertionError(float detail) { super("" + detail); }
    public AssertionError(double detail) { super("" + detail); }
    public AssertionError(Object detail) {
        super("" + detail);
        if (detail instanceof Throwable cause) initCause(cause);
    }
}

class NoSuchElementException extends RuntimeException {
    public NoSuchElementException() { }
    public NoSuchElementException(String message) { super(message); }
    public NoSuchElementException(String message, Throwable cause) { super(message, cause); }
    public NoSuchElementException(Throwable cause) { super(cause); }
}

class InputMismatchException extends NoSuchElementException {
    public InputMismatchException() { }
    public InputMismatchException(String message) { super(message); }
}

class ConcurrentModificationException extends RuntimeException {
    public ConcurrentModificationException() { }
    public ConcurrentModificationException(String message) { super(message); }
    public ConcurrentModificationException(String message, Throwable cause) { super(message, cause); }
    public ConcurrentModificationException(Throwable cause) { super(cause); }
}

class EmptyStackException extends RuntimeException {
    public EmptyStackException() { }
}

class IOException extends Exception {
    public IOException() { }
    public IOException(String message) { super(message); }
    public IOException(String message, Throwable cause) { super(message, cause); }
    public IOException(Throwable cause) { super(cause); }
}

class FileNotFoundException extends IOException {
    public FileNotFoundException() { }
    public FileNotFoundException(String message) { super(message); }
}

class UnsupportedEncodingException extends IOException {
    public UnsupportedEncodingException() { }
    public UnsupportedEncodingException(String message) { super(message); }
}
class UncheckedIOException extends RuntimeException {
    public UncheckedIOException(String message, IOException cause) { super(message, cause); }
    public UncheckedIOException(IOException cause) { super(cause); }
}

// Conversions between text and numbers.
class $Text {
    static native String from_chars(char[] characters);
    static native String from_part(char[] characters, int start, int length);
    static native char[] to_chars(String text);
    static native int is_number(String text);
    static native double parse_f64(String text);
    static native float parse_f32(String text);
    static native int bits_f32(float a);
    static native long bits_f64(double a);

    // The zeros of all decimal digits. The other nine always follow.
    static final String ZEROS = "0\u0660\u06f0\u07c0\u0966\u09e6\u0a66\u0ae6\u0b66\u0be6\u0c66"
            + "\u0ce6\u0d66\u0de6\u0e50\u0ed0\u0f20\u1040\u1090\u17e0\u1810\u1946\u19d0\u1a80"
            + "\u1a90\u1b50\u1bb0\u1c40\u1c50\ua620\ua8d0\ua900\ua9d0\ua9f0\uaa50\uabf0\uff10";

    // The value of a decimal digit, or -1.
    static int digit(char c) {
        if (c < 128) return c >= '0' && c <= '9' ? c - '0' : -1;
        for (int i = 0; i < ZEROS.length(); i++) {
            int value = c - ZEROS.charAt(i);
            if (value >= 0 && value < 10) return value;
        }
        return -1;
    }

    static long parse(String text, int radix) {
        if (radix == 10) return parse(text);
        if (text == null) throw new NumberFormatException("Cannot parse null string: null");
        if (radix < 2 || radix > 36) throw new NumberFormatException("radix " + radix + " out of range");
        boolean isNegative = text.startsWith("-");
        String digits = isNegative || text.startsWith("+") ? text.substring(1) : text;
        String problem = "For input string: \"" + text + "\"" + (text.isEmpty() ? "" : " under radix " + radix);
        if (digits.isEmpty()) throw new NumberFormatException(problem);
        long value = 0;
        for (char c : digits.toCharArray()) {
            int digit = Character.getNumericValue(c);
            if (digit < 0 || digit >= radix || value < (Long.MIN_VALUE + digit) / radix) throw new NumberFormatException(problem);
            value = value * radix - digit;
        }
        if (!isNegative && value == Long.MIN_VALUE) throw new NumberFormatException(problem);
        return isNegative ? value : -value;
    }
    static long parse(String text) {
        if (text == null) throw new NumberFormatException("Cannot parse null string");
        int length = text.length();
        boolean isNegative = length > 0 && text.charAt(0) == '-';
        int start = isNegative || length > 0 && text.charAt(0) == '+' ? 1 : 0;
        if (start == length) $Throw.number(text);
        // Negative numbers have the larger range, so this counts down.
        long value = 0;
        for (int i = start; i < length; i++) {
            int digit = digit(text.charAt(i));
            if (digit < 0 || value < Long.MIN_VALUE / 10 || value * 10 < Long.MIN_VALUE + digit) {
                $Throw.number(text);
            }
            value = value * 10 - digit;
        }
        if (!isNegative && value == Long.MIN_VALUE) $Throw.number(text);
        return isNegative ? value : -value;
    }

    // Writes a number in base 2, 8 or 16, given the bits for each digit.
    static String bits(long value, int size) {
        int count = 1;
        for (long rest = value >>> size; rest != 0; rest >>>= size) count++;
        char[] digits = new char[count];
        for (int i = count - 1; i >= 0; i--) {
            int digit = (int) value & (1 << size) - 1;
            digits[i] = (char) (digit < 10 ? '0' + digit : 'a' + digit - 10);
            value >>>= size;
        }
        return from_chars(digits);
    }
}

// The methods of strings. `text.name(...)` calls `$String.name(text, ...)`.
class $String {
    static native int units(String text);
    static native char unit(String text, int index);
    static native String slice(String text, int start, int length);
    static native String join(String left, String right);
    static native String upper(String text);
    static native String lower(String text);

    // What `+` converts values to.
    static String of(boolean a) { return a ? "true" : "false"; }
    static String of(char a) {
        char[] characters = {a};
        return $Text.from_chars(characters);
    }
    static String of(String a) { return a == null ? "null" : a; }

    static int length(String text) { return units(text); }
    static boolean isEmpty(String text) { return units(text) == 0; }
    static String toString(String text) { return text; }
    static char charAt(String text, int index) {
        if (index < 0 || index >= units(text)) $Throw.stringIndex(index, units(text));
        return unit(text, index);
    }
    static int codePointAt(String text, int index) {
        char high = charAt(text, index);
        if (high < 0xd800 || high > 0xdbff || index + 1 == units(text)) return high;
        char low = unit(text, index + 1);
        return low < 0xdc00 || low > 0xdfff ? high : (high - 0xd800 << 10) + (low - 0xdc00) + 0x10000;
    }
    // What `new String(...)` does with the numbers of characters.
    static String $characters(int[] characters, int start, int count) {
        if (start < 0 || count < 0 || start > characters.length - count) {
            $Throw.part(start, count, characters.length);
        }
        StringBuilder text = new StringBuilder();
        for (int i = start; i < start + count; i++) {
            int c = characters[i];
            if (c < 0 || c > 0x10ffff) throw new IllegalArgumentException("" + c);
            text.appendCodePoint(c);
        }
        return text.toString();
    }
    static char[] toCharArray(String text) { return $Text.to_chars(text); }
    static void getChars(String text, int start, int end, char[] target, int at) {
        int length = units(text);
        if (start < 0 || start > end || end > length) $Throw.range(start, end, length);
        if (at < 0 || at > target.length - (end - start)) $Throw.part(at, end - start, target.length);
        for (int i = start; i < end; i++) target[at++] = unit(text, i);
    }
    static Class<?> getClass(String text) { return Class.$of("java.lang.String", false); }
    static IntStream chars(String text) {
        return new IntStream(null, false) {
            private int next;
            boolean $advance() {
                if (next == text.length()) return false;
                $value = text.charAt(next++);
                return true;
            }
            long $count() { return text.length(); }
        };
    }
    static Stream<String> lines(String text) {
        return new Stream<String>(null, false) {
            private int next;
            boolean $advance() {
                int length = text.length(), end = next;
                if (next == length) return false;
                while (end < length && text.charAt(end) != '\n' && text.charAt(end) != '\r') end++;
                $value = text.substring(next, end);
                if (end + 1 < length && text.charAt(end) == '\r' && text.charAt(end + 1) == '\n') end++;
                next = Math.min(end + 1, length);
                return true;
            }
        };
    }
    static String concat(String text, String other) {
        return other.length() == 0 ? text : join(text, other);
    }
    static String toUpperCase(String text) { return upper(text); }
    static String toLowerCase(String text) { return lower(text); }
    static String toUpperCase(String text, Locale locale) {
        Objects.requireNonNull(locale);
        return upper(text);
    }
    static String toLowerCase(String text, Locale locale) {
        Objects.requireNonNull(locale);
        return lower(text);
    }

    static boolean equals(String text, Object other) {
        return other instanceof String string && same(text, string);
    }
    static boolean same(String text, String other) {
        return units(text) == units(other) && matches(text, 0, other);
    }
    static boolean equalsIgnoreCase(String text, String other) {
        if (other == null || units(text) != units(other)) return false;
        for (int i = 0; i < units(text); i++) {
            char a = unit(text, i), b = unit(other, i);
            if (a != b) {
                a = Character.toUpperCase(a);
                b = Character.toUpperCase(b);
                if (a != b && Character.toLowerCase(a) != Character.toLowerCase(b)) return false;
            }
        }
        return true;
    }
    static int compareTo(String text, String other) {
        int length = Math.min(units(text), other.length());
        for (int i = 0; i < length; i++) {
            if (unit(text, i) != unit(other, i)) return unit(text, i) - unit(other, i);
        }
        return units(text) - units(other);
    }
    static int hashCode(String text) {
        int hash = 0;
        for (int i = 0; i < units(text); i++) hash = 31 * hash + unit(text, i);
        return hash;
    }

    // Whether `other` is at a position where it fits.
    private static boolean matches(String text, int start, String other) {
        for (int i = 0; i < units(other); i++) {
            if (unit(text, start + i) != unit(other, i)) return false;
        }
        return true;
    }
    static boolean startsWith(String text, String other) { return startsWith(text, other, 0); }
    static boolean startsWith(String text, String other, int start) {
        return start >= 0 && start <= units(text) - other.length() && matches(text, start, other);
    }
    static boolean endsWith(String text, String other) {
        return startsWith(text, other, units(text) - other.length());
    }
    static boolean contains(String text, CharSequence other) { return indexOf(text, other.toString()) >= 0; }
    static boolean contentEquals(String text, CharSequence other) {
        if (units(text) != other.length()) return false;
        for (int i = 0; i < units(text); i++) if (unit(text, i) != other.charAt(i)) return false;
        return true;
    }
    static CharSequence subSequence(String text, int start, int end) { return substring(text, start, end); }
    static String $text(CharSequence text) { return text.toString(); }
    static String $text(StringBuilder text) { return text.toString(); }
    static String $text(StringBuffer text) { return text.toString(); }
    static byte[] getBytes(String text) { return $Bytes.encode(text, 0); }
    static byte[] getBytes(String text, Charset encoding) { return $Bytes.encode(text, encoding.$kind); }
    static byte[] getBytes(String text, String encoding) throws UnsupportedEncodingException {
        return $Bytes.encode(text, $Bytes.kind(encoding));
    }

    static int indexOf(String text, String other) { return indexOf(text, other, 0); }
    static int indexOf(String text, String other, int start) {
        int last = units(text) - other.length();
        start = Math.min(Math.max(start, 0), units(text));
        for (int i = start; i <= last; i++) {
            if (matches(text, i, other)) return i;
        }
        return -1;
    }
    static int lastIndexOf(String text, String other) {
        return lastIndexOf(text, other, units(text));
    }
    static int lastIndexOf(String text, String other, int start) {
        for (int i = Math.min(start, units(text) - other.length()); i >= 0; i--) {
            if (matches(text, i, other)) return i;
        }
        return -1;
    }
    static int indexOf(String text, int character) { return indexOf(text, character, 0); }
    static int indexOf(String text, int character, int start) {
        if (character > 0xffff) {
            return character > 0x10ffff ? -1 : indexOf(text, pair(character), start);
        }
        for (int i = Math.max(start, 0); i < units(text); i++) {
            if (unit(text, i) == character) return i;
        }
        return -1;
    }
    static int lastIndexOf(String text, int character) {
        return lastIndexOf(text, character, units(text));
    }
    static int lastIndexOf(String text, int character, int start) {
        if (character > 0xffff) {
            return character > 0x10ffff ? -1 : lastIndexOf(text, pair(character), start);
        }
        for (int i = Math.min(start, units(text) - 1); i >= 0; i--) {
            if (unit(text, i) == character) return i;
        }
        return -1;
    }
    // The two code units of a character beyond the first 65536.
    static String pair(int character) {
        int rest = character - 0x10000;
        char[] units = {(char) (0xd800 + (rest >> 10)), (char) (0xdc00 + (rest & 0x3ff))};
        return $Text.from_chars(units);
    }

    static String substring(String text, int start) { return substring(text, start, units(text)); }
    static String substring(String text, int start, int end) {
        int length = units(text);
        if (start < 0 || start > end || end > length) $Throw.range(start, end, length);
        return start == 0 && end == length ? text : slice(text, start, end - start);
    }
    static String trim(String text) {
        int start = 0, end = units(text);
        while (start < end && unit(text, start) <= ' ') start++;
        while (start < end && unit(text, end - 1) <= ' ') end--;
        return substring(text, start, end);
    }
    static String strip(String text) {
        int start = 0, end = units(text);
        while (start < end && Character.isWhitespace(unit(text, start))) start++;
        while (start < end && Character.isWhitespace(unit(text, end - 1))) end--;
        return substring(text, start, end);
    }
    static String stripLeading(String text) {
        int start = 0;
        while (start < units(text) && Character.isWhitespace(unit(text, start))) start++;
        return substring(text, start);
    }
    static String stripTrailing(String text) {
        int end = units(text);
        while (end > 0 && Character.isWhitespace(unit(text, end - 1))) end--;
        return substring(text, 0, end);
    }
    static int compareToIgnoreCase(String text, String other) {
        int length = Math.min(units(text), other.length());
        for (int i = 0; i < length; i++) {
            char a = unit(text, i), b = unit(other, i);
            if (a == b) continue;
            a = Character.toLowerCase(Character.toUpperCase(a));
            b = Character.toLowerCase(Character.toUpperCase(b));
            if (a != b) return a - b;
        }
        return units(text) - units(other);
    }
    static String formatted(String text, Object... arguments) { return $Format.format(text, arguments); }
    static String[] split(String text, String pattern) { return split(text, pattern, 0); }
    static String[] split(String text, String pattern, int limit) { return Pattern.compile(pattern).split(text, limit); }
    static boolean matches(String text, String pattern) { return Pattern.matches(pattern, text); }
    static String replaceAll(String text, String pattern, String replacement) {
        return Pattern.compile(pattern).matcher(text).replaceAll(replacement);
    }
    static String replaceFirst(String text, String pattern, String replacement) {
        return Pattern.compile(pattern).matcher(text).replaceFirst(replacement);
    }
    static boolean isBlank(String text) { return strip(text).length() == 0; }
    static String repeat(String text, int count) {
        if (count < 0) {
            throw new IllegalArgumentException("count is negative: " + count);
        }
        if (count == 1) return text;
        long length = (long) units(text) * count;
        if (length > Integer.MAX_VALUE) {
            throw new OutOfMemoryError("Required length exceeds implementation limit");
        }
        char[] result = new char[(int) length];
        for (int i = 0; i < result.length; i++) result[i] = unit(text, i % units(text));
        return $Text.from_chars(result);
    }

    static String replace(String text, char from, char to) {
        if (indexOf(text, from) < 0) return text;
        char[] result = $Text.to_chars(text);
        for (int i = 0; i < result.length; i++) {
            if (result[i] == from) result[i] = to;
        }
        return $Text.from_chars(result);
    }
    static String replace(String text, CharSequence from, CharSequence to) { return $replace(text, from.toString(), to.toString()); }
    private static String $replace(String text, String from, String to) {
        int count = 0, step = Math.max(from.length(), 1), added = to.length();
        for (int i = indexOf(text, from); i >= 0; i = next(text, from, i + step)) count++;
        if (count == 0) return text;
        char[] result = new char[units(text) + count * (added - units(from))];
        int position = 0, copied = 0;
        for (int i = indexOf(text, from); i >= 0; i = next(text, from, i + step)) {
            while (copied < i) result[position++] = unit(text, copied++);
            for (int k = 0; k < added; k++) result[position++] = unit(to, k);
            copied += units(from);
        }
        while (copied < units(text)) result[position++] = unit(text, copied++);
        return $Text.from_chars(result);
    }
    // Like `indexOf`, but finds an empty string only up to the end.
    private static int next(String text, String other, int start) {
        return start > units(text) ? -1 : indexOf(text, other, start);
    }
}

final class StringBuilder implements Appendable, CharSequence, Comparable<StringBuilder> {
    private char[] units;
    private int count;

    StringBuilder() { this(16); }
    StringBuilder(int capacity) { units = new char[capacity]; }
    StringBuilder(String text) {
        this(text.length() + 16);
        append(text);
    }
    StringBuilder(CharSequence text) {
        this(text.length() + 16);
        append(text);
    }

    // Makes room for more characters.
    private void reserve(int added) {
        int needed = count + added;
        if (needed < 0) throw new OutOfMemoryError("Required length exceeds implementation limit");
        if (needed <= units.length) return;
        char[] larger = new char[Math.max(needed, units.length < 1 << 29 ? units.length * 2 + 2 : needed)];
        for (int i = 0; i < count; i++) larger[i] = units[i];
        units = larger;
    }
    // Moves the characters from `start` on, making or closing a gap.
    private void move(int start, int distance) {
        if (distance > 0) {
            reserve(distance);
            for (int i = count - 1; i >= start; i--) units[i + distance] = units[i];
        } else {
            for (int i = start; i < count; i++) units[i + distance] = units[i];
        }
        count += distance;
    }
    private void check(int index) {
        if (index < 0 || index >= count) $Throw.stringIndex(index, count);
    }

    StringBuilder append(String text) {
        if (text == null) text = "null";
        int length = $String.units(text);
        reserve(length);
        for (int i = 0; i < length; i++) units[count + i] = $String.unit(text, i);
        count += length;
        return this;
    }
    // Other classes can use this for their own `toString`, so that must not be called.
    public StringBuilder append(CharSequence text) {
        if (text == null || text instanceof String || text instanceof StringBuilder || text instanceof StringBuffer) return append("" + text);
        return append(text, 0, text.length());
    }
    StringBuilder append(StringBuffer text) { return append((CharSequence) text); }
    public StringBuilder append(CharSequence text, int start, int end) {
        if (text == null) text = "null";
        if (start < 0 || start > end || end > text.length()) {
            throw new IndexOutOfBoundsException("Range [" + start + ", " + end
                    + ") out of bounds for length " + text.length());
        }
        reserve(end - start);
        for (int i = start; i < end; i++) units[count++] = text.charAt(i);
        return this;
    }
    public StringBuilder append(char a) {
        reserve(1);
        units[count++] = a;
        return this;
    }
    StringBuilder appendCodePoint(int a) {
        if (a < 0 || a > 0x10ffff) {
            throw new IllegalArgumentException("Not a valid Unicode code point: 0x" + Integer.toHexString(a).toUpperCase());
        }
        return a < 0x10000 ? append((char) a) : append($String.pair(a));
    }
    StringBuilder append(char[] a) {
        reserve(a.length);
        for (char c : a) units[count++] = c;
        return this;
    }
    StringBuilder append(char[] a, int start, int length) {
        int end = start + length;
        if (start < 0 || start > end || end > a.length) {
            throw new IndexOutOfBoundsException("Range [" + start + ", " + end
                    + ") out of bounds for length " + a.length);
        }
        reserve(length);
        System.arraycopy(a, start, units, count, length);
        count += length;
        return this;
    }
    StringBuilder append(Object a) { return append("" + a); }
    StringBuilder append(boolean a) { return append("" + a); }
    StringBuilder append(int a) { return append("" + a); }
    StringBuilder append(long a) { return append("" + a); }
    StringBuilder append(float a) { return append("" + a); }
    StringBuilder append(double a) { return append("" + a); }

    StringBuilder insert(int offset, String text) {
        if (offset < 0 || offset > count) $Throw.range(offset, count, count);
        if (text == null) text = "null";
        move(offset, text.length());
        for (int i = 0; i < text.length(); i++) units[offset + i] = $String.unit(text, i);
        return this;
    }
    StringBuilder insert(int offset, char[] a) { return insert(offset, String.valueOf(a)); }
    StringBuilder insert(int offset, CharSequence a) { return insert(offset, new StringBuilder().append(a).toString()); }
    StringBuilder insert(int offset, Object a) { return insert(offset, "" + a); }
    StringBuilder insert(int offset, boolean a) { return insert(offset, "" + a); }
    StringBuilder insert(int offset, char a) { return insert(offset, "" + a); }
    StringBuilder insert(int offset, int a) { return insert(offset, "" + a); }
    StringBuilder insert(int offset, long a) { return insert(offset, "" + a); }
    StringBuilder insert(int offset, float a) { return insert(offset, "" + a); }
    StringBuilder insert(int offset, double a) { return insert(offset, "" + a); }

    StringBuilder delete(int start, int end) {
        end = Math.min(end, count);
        if (start < 0 || start > end) $Throw.range(start, end, count);
        move(end, start - end);
        return this;
    }
    StringBuilder deleteCharAt(int index) {
        check(index);
        return delete(index, index + 1);
    }
    StringBuilder replace(int start, int end, String text) {
        end = Math.min(end, count);
        if (start < 0 || start > end) $Throw.range(start, end, count);
        move(end, text.length() - (end - start));
        for (int i = 0; i < text.length(); i++) units[start + i] = $String.unit(text, i);
        return this;
    }
    StringBuilder reverse() {
        for (int i = 0, j = count - 1; i < j; i++, j--) {
            char c = units[i];
            units[i] = units[j];
            units[j] = c;
        }
        // The halves of characters beyond the first 65536 keep their order.
        for (int i = 0; i < count - 1; i++) {
            char low = units[i], high = units[i + 1];
            if (low >= 0xdc00 && low <= 0xdfff && high >= 0xd800 && high <= 0xdbff) {
                units[i++] = high;
                units[i] = low;
            }
        }
        return this;
    }

    public int length() { return count; }
    int capacity() { return units.length; }
    void ensureCapacity(int capacity) { if (capacity > units.length) reserve(capacity - count); }
    void trimToSize() { if (count < units.length) units = $Text.to_chars(toString()); }
    public IntStream chars() { return toString().chars(); }
    public boolean isEmpty() { return count == 0; }
    int codePointAt(int index) {
        check(index);
        return toString().codePointAt(index);
    }
    void getChars(int start, int end, char[] target, int at) { toString().getChars(start, end, target, at); }
    public CharSequence subSequence(int start, int end) { return substring(start, end); }
    public char charAt(int index) {
        check(index);
        return units[index];
    }
    void setCharAt(int index, char c) {
        check(index);
        units[index] = c;
    }
    void setLength(int length) {
        if (length < 0) {
            throw new StringIndexOutOfBoundsException("String index out of range: " + length);
        }
        if (length > count) reserve(length - count);
        for (int i = count; i < length; i++) units[i] = 0;
        count = length;
    }
    String substring(int start) { return substring(start, count); }
    String substring(int start, int end) {
        if (start < 0 || start > end || end > count) $Throw.range(start, end, count);
        return $Text.from_part(units, start, end - start);
    }
    int indexOf(String text) { return toString().indexOf(text); }
    int indexOf(String text, int start) { return toString().indexOf(text, start); }
    int lastIndexOf(String text) { return toString().lastIndexOf(text); }
    int lastIndexOf(String text, int start) { return toString().lastIndexOf(text, start); }
    public int compareTo(StringBuilder other) { return toString().compareTo(other.toString()); }
    public String toString() { return $Text.from_part(units, 0, count); }
}

// Like StringBuilder, but threads can share it.
final class StringBuffer implements Appendable, CharSequence, Comparable<StringBuffer> {
    private final StringBuilder text;

    StringBuffer() { text = new StringBuilder(); }
    StringBuffer(int capacity) { text = new StringBuilder(capacity); }
    StringBuffer(String text) { this.text = new StringBuilder(text); }
    StringBuffer(CharSequence text) { this.text = new StringBuilder(text); }
    synchronized StringBuffer append(String a) {
        text.append(a);
        return this;
    }
    public synchronized StringBuffer append(CharSequence a) {
        text.append(a);
        return this;
    }
    synchronized StringBuffer append(StringBuffer a) {
        text.append(a);
        return this;
    }
    synchronized StringBuffer append(Object a) {
        text.append(a);
        return this;
    }
    synchronized StringBuffer append(char[] a) {
        text.append(a);
        return this;
    }
    synchronized StringBuffer append(boolean a) {
        text.append(a);
        return this;
    }
    public synchronized StringBuffer append(char a) {
        text.append(a);
        return this;
    }
    synchronized StringBuffer append(int a) {
        text.append(a);
        return this;
    }
    synchronized StringBuffer append(long a) {
        text.append(a);
        return this;
    }
    synchronized StringBuffer append(float a) {
        text.append(a);
        return this;
    }
    synchronized StringBuffer append(double a) {
        text.append(a);
        return this;
    }
    public synchronized StringBuffer append(CharSequence a, int start, int end) {
        text.append(a, start, end);
        return this;
    }
    synchronized StringBuffer append(char[] a, int start, int length) {
        text.append(a, start, length);
        return this;
    }
    synchronized StringBuffer appendCodePoint(int a) {
        text.appendCodePoint(a);
        return this;
    }
    synchronized StringBuffer insert(int offset, String a) {
        text.insert(offset, a);
        return this;
    }
    synchronized StringBuffer insert(int offset, CharSequence a) {
        text.insert(offset, a);
        return this;
    }
    synchronized StringBuffer insert(int offset, Object a) {
        text.insert(offset, a);
        return this;
    }
    synchronized StringBuffer insert(int offset, char[] a) {
        text.insert(offset, a);
        return this;
    }
    synchronized StringBuffer insert(int offset, boolean a) {
        text.insert(offset, a);
        return this;
    }
    synchronized StringBuffer insert(int offset, char a) {
        text.insert(offset, a);
        return this;
    }
    synchronized StringBuffer insert(int offset, int a) {
        text.insert(offset, a);
        return this;
    }
    synchronized StringBuffer insert(int offset, long a) {
        text.insert(offset, a);
        return this;
    }
    synchronized StringBuffer insert(int offset, float a) {
        text.insert(offset, a);
        return this;
    }
    synchronized StringBuffer insert(int offset, double a) {
        text.insert(offset, a);
        return this;
    }
    synchronized StringBuffer delete(int start, int end) {
        text.delete(start, end);
        return this;
    }
    synchronized StringBuffer deleteCharAt(int index) {
        text.deleteCharAt(index);
        return this;
    }
    synchronized StringBuffer replace(int start, int end, String a) {
        text.replace(start, end, a);
        return this;
    }
    synchronized StringBuffer reverse() {
        text.reverse();
        return this;
    }
    public synchronized int length() { return text.length(); }
    public synchronized boolean isEmpty() { return text.isEmpty(); }
    public synchronized IntStream chars() { return text.chars(); }
    public synchronized char charAt(int index) { return text.charAt(index); }
    synchronized int codePointAt(int index) { return text.codePointAt(index); }
    synchronized void getChars(int start, int end, char[] target, int at) { text.getChars(start, end, target, at); }
    synchronized void setCharAt(int index, char c) { text.setCharAt(index, c); }
    synchronized void setLength(int length) { text.setLength(length); }
    synchronized int capacity() { return text.capacity(); }
    synchronized void ensureCapacity(int capacity) { text.ensureCapacity(capacity); }
    synchronized void trimToSize() { text.trimToSize(); }
    synchronized String substring(int start) { return text.substring(start); }
    synchronized String substring(int start, int end) { return text.substring(start, end); }
    public synchronized CharSequence subSequence(int start, int end) { return text.substring(start, end); }
    synchronized int indexOf(String a) { return text.indexOf(a); }
    synchronized int indexOf(String a, int start) { return text.indexOf(a, start); }
    synchronized int lastIndexOf(String a) { return text.lastIndexOf(a); }
    synchronized int lastIndexOf(String a, int start) { return text.lastIndexOf(a, start); }
    public synchronized int compareTo(StringBuffer other) { return toString().compareTo(other.toString()); }
    public synchronized String toString() { return text.toString(); }
}

interface Iterable<T> {
    Iterator<T> iterator();
    default void forEach(Consumer<? super T> action) {
        Objects.requireNonNull(action);
        for (T e : this) action.accept(e);
    }
}

final class Void { private Void() { } }

class Runtime {
    private static Runtime $current;
    private Runtime() { }
    static Runtime getRuntime() {
        if ($current == null) $current = new Runtime();
        return $current;
    }
    private static native int processors();
    private static native long memory(int kind);
    public int availableProcessors() { return processors(); }
    public long totalMemory() { return memory(0); }
    public long freeMemory() { return memory(0) - memory(1); }
    public long maxMemory() { return memory(2); }
    // Garbage is collected when it is necessary.
    public void gc() { }
    public void exit(int code) { System.exit(code); }
    public void halt(int code) { System.exit(code); }
}

// The compiler prints with `System.out.print` and `println` itself.
class System {
    static final InputStream in = new InputStream();
    static final PrintStream out = new PrintStream(false);
    static final PrintStream err = new PrintStream(true);

    static long currentTimeMillis() { return $Clock.millis(); }
    static long nanoTime() { return $Clock.nanos(); }
    static void exit(int code) { $Clock.exit(code); }
    static void gc() { }
    static int identityHashCode(Object a) { return a == null ? 0 : $Type.identity(a); }
    static String lineSeparator() { return $Trace.line_separator(); }
    static void arraycopy(Object source, int from, Object target, int to, int length) {
        if (source == null || target == null) throw new NullPointerException();
        if (source instanceof int[] a && target instanceof int[] b) {
            check("int", from, a.length, to, b.length, length);
            if (a != b || from >= to) for (int i = 0; i < length; i++) b[to + i] = a[from + i];
            else for (int i = length - 1; i >= 0; i--) b[to + i] = a[from + i];
            return;
        }
        if (source instanceof long[] a && target instanceof long[] b) {
            check("long", from, a.length, to, b.length, length);
            if (a != b || from >= to) for (int i = 0; i < length; i++) b[to + i] = a[from + i];
            else for (int i = length - 1; i >= 0; i--) b[to + i] = a[from + i];
            return;
        }
        if (source instanceof double[] a && target instanceof double[] b) {
            check("double", from, a.length, to, b.length, length);
            if (a != b || from >= to) for (int i = 0; i < length; i++) b[to + i] = a[from + i];
            else for (int i = length - 1; i >= 0; i--) b[to + i] = a[from + i];
            return;
        }
        if (source instanceof char[] a && target instanceof char[] b) {
            check("char", from, a.length, to, b.length, length);
            if (a != b || from >= to) for (int i = 0; i < length; i++) b[to + i] = a[from + i];
            else for (int i = length - 1; i >= 0; i--) b[to + i] = a[from + i];
            return;
        }
        if (source instanceof byte[] a && target instanceof byte[] b) {
            check("byte", from, a.length, to, b.length, length);
            if (a != b || from >= to) for (int i = 0; i < length; i++) b[to + i] = a[from + i];
            else for (int i = length - 1; i >= 0; i--) b[to + i] = a[from + i];
            return;
        }
        if (source instanceof short[] a && target instanceof short[] b) {
            check("short", from, a.length, to, b.length, length);
            if (a != b || from >= to) for (int i = 0; i < length; i++) b[to + i] = a[from + i];
            else for (int i = length - 1; i >= 0; i--) b[to + i] = a[from + i];
            return;
        }
        if (source instanceof float[] a && target instanceof float[] b) {
            check("float", from, a.length, to, b.length, length);
            if (a != b || from >= to) for (int i = 0; i < length; i++) b[to + i] = a[from + i];
            else for (int i = length - 1; i >= 0; i--) b[to + i] = a[from + i];
            return;
        }
        if (source instanceof boolean[] a && target instanceof boolean[] b) {
            check("boolean", from, a.length, to, b.length, length);
            if (a != b || from >= to) for (int i = 0; i < length; i++) b[to + i] = a[from + i];
            else for (int i = length - 1; i >= 0; i--) b[to + i] = a[from + i];
            return;
        }
        if (source instanceof Object[] a && target instanceof Object[] b) {
            check("object array", from, a.length, to, b.length, length);
            if (a != b || from >= to) for (int i = 0; i < length; i++) b[to + i] = a[from + i];
            else for (int i = length - 1; i >= 0; i--) b[to + i] = a[from + i];
            return;
        }
        throw new ArrayStoreException("arraycopy: these are not arrays of the same type");
    }
    private static void check(String kind, int from, int a, int to, int b, int length) {
        String problem = from < 0 ? "source index " + from + " out of bounds for " + kind + "[" + a + "]"
                : to < 0 ? "destination index " + to + " out of bounds for " + kind + "[" + b + "]"
                : length < 0 ? "length " + length + " is negative"
                : from > a - length ? "last source index " + (from + length) + " out of bounds for " + kind + "[" + a + "]"
                : to > b - length ? "last destination index " + (to + length) + " out of bounds for " + kind + "[" + b + "]" : null;
        if (problem != null) throw new ArrayIndexOutOfBoundsException("arraycopy: " + problem);
    }
}

// Functional interfaces of java.lang, java.util and java.util.function.
interface Runnable { void run(); }
interface Callable<V> { V call() throws Exception; }
interface Supplier<T> { T get(); }
interface Consumer<T> {
    void accept(T a);
    default Consumer<T> andThen(Consumer<? super T> after) { return a -> { accept(a); after.accept(a); }; }
}
interface BiConsumer<T, U> {
    void accept(T a, U b);
    default BiConsumer<T, U> andThen(BiConsumer<? super T, ? super U> after) { return (a, b) -> { accept(a, b); after.accept(a, b); }; }
}
interface ObjIntConsumer<T> { void accept(T a, int b); }
interface ObjLongConsumer<T> { void accept(T a, long b); }
interface ObjDoubleConsumer<T> { void accept(T a, double b); }
interface Function<T, R> {
    R apply(T a);
    default <V> Function<V, R> compose(Function<? super V, ? extends T> before) { return a -> apply(before.apply(a)); }
    default <V> Function<T, V> andThen(Function<? super R, ? extends V> after) { return a -> after.apply(apply(a)); }
    static <T> Function<T, T> identity() { return a -> a; }
}
interface BiFunction<T, U, R> {
    R apply(T a, U b);
    default <V> BiFunction<T, U, V> andThen(Function<? super R, ? extends V> after) { return (a, b) -> after.apply(apply(a, b)); }
}
interface UnaryOperator<T> extends Function<T, T> { static <T> UnaryOperator<T> identity() { return a -> a; } }
interface BinaryOperator<T> extends BiFunction<T, T, T> {
    static <T> BinaryOperator<T> minBy(Comparator<? super T> order) {
        Objects.requireNonNull(order);
        return (a, b) -> order.compare(a, b) <= 0 ? a : b;
    }
    static <T> BinaryOperator<T> maxBy(Comparator<? super T> order) {
        Objects.requireNonNull(order);
        return (a, b) -> order.compare(a, b) >= 0 ? a : b;
    }
}
interface Predicate<T> {
    boolean test(T a);
    default Predicate<T> and(Predicate<? super T> other) { return a -> test(a) && other.test(a); }
    default Predicate<T> or(Predicate<? super T> other) { return a -> test(a) || other.test(a); }
    default Predicate<T> negate() { return a -> !test(a); }
    static <T> Predicate<T> not(Predicate<? super T> other) { return a -> !other.test(a); }
    static <T> Predicate<T> isEqual(Object other) { return a -> Objects.equals(other, a); }
}
interface BiPredicate<T, U> { boolean test(T a, U b); }
interface BooleanSupplier { boolean getAsBoolean(); }
interface IntSupplier { int getAsInt(); }
interface IntConsumer { void accept(int a); }
interface IntFunction<R> { R apply(int a); }
interface ToIntFunction<T> { int applyAsInt(T a); }
interface ToIntBiFunction<T, U> { int applyAsInt(T a, U b); }
interface IntBinaryOperator { int applyAsInt(int a, int b); }
interface IntUnaryOperator {
    int applyAsInt(int a);
    default IntUnaryOperator andThen(IntUnaryOperator after) { return a -> after.applyAsInt(applyAsInt(a)); }
    default IntUnaryOperator compose(IntUnaryOperator before) { return a -> applyAsInt(before.applyAsInt(a)); }
}
interface IntPredicate {
    boolean test(int a);
    default IntPredicate and(IntPredicate other) { return a -> test(a) && other.test(a); }
    default IntPredicate or(IntPredicate other) { return a -> test(a) || other.test(a); }
    default IntPredicate negate() { return a -> !test(a); }
}
interface IntToLongFunction { long applyAsLong(int a); }
interface IntToDoubleFunction { double applyAsDouble(int a); }
interface LongSupplier { long getAsLong(); }
interface LongConsumer { void accept(long a); }
interface LongFunction<R> { R apply(long a); }
interface ToLongFunction<T> { long applyAsLong(T a); }
interface ToLongBiFunction<T, U> { long applyAsLong(T a, U b); }
interface LongBinaryOperator { long applyAsLong(long a, long b); }
interface LongUnaryOperator {
    long applyAsLong(long a);
    default LongUnaryOperator andThen(LongUnaryOperator after) { return a -> after.applyAsLong(applyAsLong(a)); }
    default LongUnaryOperator compose(LongUnaryOperator before) { return a -> applyAsLong(before.applyAsLong(a)); }
}
interface LongPredicate {
    boolean test(long a);
    default LongPredicate and(LongPredicate other) { return a -> test(a) && other.test(a); }
    default LongPredicate or(LongPredicate other) { return a -> test(a) || other.test(a); }
    default LongPredicate negate() { return a -> !test(a); }
}
interface LongToIntFunction { int applyAsInt(long a); }
interface LongToDoubleFunction { double applyAsDouble(long a); }
interface DoubleSupplier { double getAsDouble(); }
interface DoubleConsumer { void accept(double a); }
interface DoubleFunction<R> { R apply(double a); }
interface ToDoubleFunction<T> { double applyAsDouble(T a); }
interface ToDoubleBiFunction<T, U> { double applyAsDouble(T a, U b); }
interface DoubleBinaryOperator { double applyAsDouble(double a, double b); }
interface DoubleUnaryOperator {
    double applyAsDouble(double a);
    default DoubleUnaryOperator andThen(DoubleUnaryOperator after) { return a -> after.applyAsDouble(applyAsDouble(a)); }
    default DoubleUnaryOperator compose(DoubleUnaryOperator before) { return a -> applyAsDouble(before.applyAsDouble(a)); }
}
interface DoublePredicate {
    boolean test(double a);
    default DoublePredicate and(DoublePredicate other) { return a -> test(a) && other.test(a); }
    default DoublePredicate or(DoublePredicate other) { return a -> test(a) || other.test(a); }
    default DoublePredicate negate() { return a -> !test(a); }
}
interface DoubleToIntFunction { int applyAsInt(double a); }
interface DoubleToLongFunction { long applyAsLong(double a); }
interface Comparator<T> {
    int compare(T a, T b);
    boolean equals(Object other);
    default Comparator<T> reversed() { return (a, b) -> compare(b, a); }
    default Comparator<T> thenComparing(Comparator<? super T> other) {
        return (a, b) -> {
            int order = compare(a, b);
            return order != 0 ? order : other.compare(a, b);
        };
    }
    default <U extends Comparable<? super U>> Comparator<T> thenComparing(Function<? super T, ? extends U> key) {
        return thenComparing(comparing(key));
    }
    default <U> Comparator<T> thenComparing(Function<? super T, ? extends U> key, Comparator<? super U> order) {
        return thenComparing(comparing(key, order));
    }
    default Comparator<T> thenComparingLong(ToLongFunction<? super T> key) { return thenComparing(comparingLong(key)); }
    default Comparator<T> thenComparingInt(ToIntFunction<? super T> key) { return thenComparing(comparingInt(key)); }
    default Comparator<T> thenComparingDouble(ToDoubleFunction<? super T> key) { return thenComparing(comparingDouble(key)); }
    static <T extends Comparable<? super T>> Comparator<T> naturalOrder() { return (a, b) -> a.compareTo(b); }
    static <T extends Comparable<? super T>> Comparator<T> reverseOrder() { return (a, b) -> b.compareTo(a); }
    static <T, U extends Comparable<? super U>> Comparator<T> comparing(Function<? super T, ? extends U> key) {
        return (a, b) -> key.apply(a).compareTo(key.apply(b));
    }
    static <T, U> Comparator<T> comparing(Function<? super T, ? extends U> key, Comparator<? super U> order) {
        return (a, b) -> order.compare(key.apply(a), key.apply(b));
    }
    static <T> Comparator<T> comparingInt(ToIntFunction<? super T> key) {
        return (a, b) -> Integer.compare(key.applyAsInt(a), key.applyAsInt(b));
    }
    static <T> Comparator<T> comparingLong(ToLongFunction<? super T> key) {
        return (a, b) -> Long.compare(key.applyAsLong(a), key.applyAsLong(b));
    }
    static <T> Comparator<T> comparingDouble(ToDoubleFunction<? super T> key) {
        return (a, b) -> Double.compare(key.applyAsDouble(a), key.applyAsDouble(b));
    }
    static <T> Comparator<T> nullsFirst(Comparator<? super T> order) {
        return (a, b) -> a == null ? b == null ? 0 : -1 : b == null ? 1 : order == null ? 0 : order.compare(a, b);
    }
    static <T> Comparator<T> nullsLast(Comparator<? super T> order) {
        return (a, b) -> a == null ? b == null ? 0 : 1 : b == null ? -1 : order == null ? 0 : order.compare(a, b);
    }
}

class Objects {
    static int hash(Object... values) {
        if (values == null) return 0;
        int hash = 1;
        for (Object value : values) hash = 31 * hash + hashCode(value);
        return hash;
    }
    static boolean equals(Object a, Object b) { return a == b || a != null && a.equals(b); }
    static int hashCode(Object a) { return a == null ? 0 : a.hashCode(); }
    static String toString(Object a) { return "" + a; }
    static String toString(Object a, String other) { return a == null ? other : a.toString(); }
    static <T> T requireNonNull(T a) {
        if (a == null) throw new NullPointerException();
        return a;
    }
    static <T> T requireNonNull(T a, String message) {
        if (a == null) throw new NullPointerException(message);
        return a;
    }
    static <T> T requireNonNullElse(T a, T other) {
        return a != null ? a : requireNonNull(other, "defaultObj");
    }
    static boolean isNull(Object a) { return a == null; }
    static boolean nonNull(Object a) { return a != null; }
}
