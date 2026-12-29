// The part of java.math that NeonMulti provides: whole and decimal numbers of any size.

class BigInteger extends Number implements Comparable<BigInteger> {
    static final BigInteger ZERO = new BigInteger(0, new int[0]);
    static final BigInteger ONE = valueOf(1);
    static final BigInteger TWO = valueOf(2);
    static final BigInteger TEN = valueOf(10);

    // -1, 0 or 1.
    private final int sign;
    // The digits in base 2^32, starting with the lowest. The highest one is never zero.
    private final int[] digits;

    private BigInteger(int sign, int[] digits) {
        int length = digits.length;
        while (length > 0 && digits[length - 1] == 0) length--;
        this.digits = length == digits.length ? digits : Arrays.copyOf(digits, length);
        this.sign = length == 0 ? 0 : sign;
    }
    public BigInteger(String text) { this(text, 10); }
    public BigInteger(String text, int radix) {
        int length = text.length();
        if (radix < 2 || radix > 36) throw new NumberFormatException("Radix out of range");
        if (length == 0) throw new NumberFormatException("Zero length BigInteger");
        int minus = text.lastIndexOf('-'), plus = text.lastIndexOf('+');
        int position = 0;
        if (minus >= 0) {
            if (minus != 0 || plus >= 0) throw new NumberFormatException("Illegal embedded sign character");
            position = 1;
        } else if (plus >= 0) {
            if (plus != 0) throw new NumberFormatException("Illegal embedded sign character");
            position = 1;
        }
        if (position == length) throw new NumberFormatException("Zero length BigInteger");
        while (position < length && Character.digit(text.charAt(position), radix) == 0) position++;
        // As many characters at once as always fit into an `int`.
        int group = $group(radix);
        int[] result = new int[(int) ((length - position) * 5.17 / 32) + 2];
        int used = 0;
        int end = position + (length - position) % group;
        if (end == position) end += group;
        while (position < length) {
            String part = text.substring(position, end);
            int value = Integer.parseInt(part, radix);
            if (value < 0) throw new NumberFormatException("Illegal digit");
            long carry = value;
            long factor = 1;
            for (int i = 0; i < part.length(); i++) factor *= radix;
            for (int i = 0; i < used; i++) {
                carry += (result[i] & 0xffffffffL) * factor;
                result[i] = (int) carry;
                carry >>>= 32;
            }
            if (carry != 0) result[used++] = (int) carry;
            position = end;
            end += group;
        }
        digits = Arrays.copyOf(result, used);
        sign = used == 0 ? 0 : minus == 0 ? -1 : 1;
    }
    private static int $group(int radix) {
        int count = 0;
        for (long value = radix; value <= 0x7fffffff; value *= radix) count++;
        return count;
    }
    public static BigInteger valueOf(long value) {
        // The absolute value of the smallest number is right without a sign.
        long rest = value < 0 ? -value : value;
        return new BigInteger(value < 0 ? -1 : 1, new int[] {(int) rest, (int) (rest >>> 32)});
    }

    private static int compare(int[] a, int[] b) {
        if (a.length != b.length) return a.length < b.length ? -1 : 1;
        for (int i = a.length - 1; i >= 0; i--) {
            if (a[i] != b[i]) return (a[i] & 0xffffffffL) < (b[i] & 0xffffffffL) ? -1 : 1;
        }
        return 0;
    }
    private static int[] sum(int[] a, int[] b) {
        if (a.length < b.length) return sum(b, a);
        int[] result = new int[a.length + 1];
        long carry = 0;
        for (int i = 0; i < a.length; i++) {
            carry += (a[i] & 0xffffffffL) + (i < b.length ? b[i] & 0xffffffffL : 0);
            result[i] = (int) carry;
            carry >>>= 32;
        }
        result[a.length] = (int) carry;
        return result;
    }
    // `a` must not be smaller than `b`.
    private static int[] difference(int[] a, int[] b) {
        int[] result = new int[a.length];
        long borrow = 0;
        for (int i = 0; i < a.length; i++) {
            borrow += (a[i] & 0xffffffffL) - (i < b.length ? b[i] & 0xffffffffL : 0);
            result[i] = (int) borrow;
            borrow >>= 32;
        }
        return result;
    }
    private BigInteger add(int otherSign, int[] other) {
        if (otherSign == 0) return this;
        if (sign == 0) return new BigInteger(otherSign, other);
        if (sign == otherSign) return new BigInteger(sign, sum(digits, other));
        return compare(digits, other) >= 0 ? new BigInteger(sign, difference(digits, other))
                : new BigInteger(otherSign, difference(other, digits));
    }
    public BigInteger add(BigInteger other) { return add(other.sign, other.digits); }
    public BigInteger subtract(BigInteger other) { return add(-other.sign, other.digits); }
    public BigInteger multiply(BigInteger other) {
        int[] a = digits, b = other.digits;
        int[] result = new int[a.length + b.length];
        for (int i = 0; i < a.length; i++) {
            long factor = a[i] & 0xffffffffL;
            long carry = 0;
            for (int j = 0; j < b.length; j++) {
                carry += factor * (b[j] & 0xffffffffL) + (result[i + j] & 0xffffffffL);
                result[i + j] = (int) carry;
                carry >>>= 32;
            }
            result[i + b.length] = (int) carry;
        }
        return new BigInteger(sign * other.sign, result);
    }

    // Divides `a`, without its sign, by one digit. Writes the result to `a` and returns the rest.
    private static int divide(int[] a, int divisor) {
        long by = divisor & 0xffffffffL;
        long rest = 0;
        for (int i = a.length - 1; i >= 0; i--) {
            long value = rest << 32 | a[i] & 0xffffffffL;
            long part = $quotient(value, by);
            a[i] = (int) part;
            rest = value - part * by;
        }
        return (int) rest;
    }
    // Divides a number without a sign by one below 2^32.
    private static long $quotient(long value, long by) {
        if (value >= 0) return value / by;
        long part = (value >>> 1) / by << 1;
        return value - part * by >= by ? part + 1 : part;
    }
    public BigInteger[] divideAndRemainder(BigInteger other) {
        if (other.sign == 0) throw new ArithmeticException("BigInteger divide by zero");
        if (compare(digits, other.digits) < 0) return new BigInteger[] {ZERO, this};
        int count = other.digits.length;
        if (count == 1) {
            int[] parts = digits.clone();
            int rest = divide(parts, other.digits[0]);
            return new BigInteger[] {
                new BigInteger(sign * other.sign, parts), new BigInteger(sign, new int[] {rest})
            };
        }
        // Algorithm D of Knuth, "The Art of Computer Programming", volume 2. The highest bit of
        // the divisor must be set.
        int shift = 0;
        while (other.digits[count - 1] << shift >= 0) shift++;
        int[] by = shifted(other.digits, shift);
        int[] rest = shifted(digits, shift);
        int[] parts = new int[digits.length - count + 1];
        long first = by[count - 1] & 0xffffffffL, second = by[count - 2] & 0xffffffffL;
        for (int i = parts.length - 1; i >= 0; i--) {
            long high = (rest[i + count] & 0xffffffffL) << 32 | rest[i + count - 1] & 0xffffffffL;
            long part = $quotient(high, first);
            long left = high - part * first;
            while (left <= 0xffffffffL) {
                long exact = part * second;
                long limit = left << 32 | rest[i + count - 2] & 0xffffffffL;
                // Neither number has a sign.
                boolean isTooLarge = part > 0xffffffffL || exact + 0x8000000000000000L > limit + 0x8000000000000000L;
                if (!isTooLarge) break;
                part--;
                left += first;
            }
            long borrow = 0, carry = 0;
            for (int j = 0; j <= count; j++) {
                carry += j < count ? part * (by[j] & 0xffffffffL) : 0;
                borrow += (rest[i + j] & 0xffffffffL) - (carry & 0xffffffffL);
                rest[i + j] = (int) borrow;
                borrow >>= 32;
                carry >>>= 32;
            }
            if (borrow < 0) {
                part--;
                carry = 0;
                for (int j = 0; j <= count; j++) {
                    carry += (rest[i + j] & 0xffffffffL) + (j < count ? by[j] & 0xffffffffL : 0);
                    rest[i + j] = (int) carry;
                    carry >>>= 32;
                }
            }
            parts[i] = (int) part;
        }
        return new BigInteger[] {
            new BigInteger(sign * other.sign, parts), new BigInteger(sign, rest).$shifted(shift)
        };
    }
    // Moves digits to the left by less than 32 bits. The result has one more.
    private static int[] shifted(int[] digits, int shift) {
        int[] result = new int[digits.length + 1];
        long carry = 0;
        for (int i = 0; i < digits.length; i++) {
            carry |= (digits[i] & 0xffffffffL) << shift;
            result[i] = (int) carry;
            carry >>>= 32;
        }
        result[digits.length] = (int) carry;
        return result;
    }
    // Drops the lowest bits, without rounding down as `shiftRight` does.
    private BigInteger $shifted(int bits) {
        int words = bits >>> 5, shift = bits & 31;
        if (words >= digits.length) return ZERO;
        int[] result = new int[digits.length - words];
        for (int i = 0; i < result.length; i++) {
            long high = i + words + 1 < digits.length ? digits[i + words + 1] & 0xffffffffL : 0;
            result[i] = (int) ((high << 32 | digits[i + words] & 0xffffffffL) >>> shift);
        }
        return new BigInteger(sign, result);
    }
    public BigInteger divide(BigInteger other) { return divideAndRemainder(other)[0]; }
    public BigInteger remainder(BigInteger other) { return divideAndRemainder(other)[1]; }
    public BigInteger mod(BigInteger modulus) {
        if (modulus.sign <= 0) throw new ArithmeticException("BigInteger: modulus not positive");
        BigInteger rest = remainder(modulus);
        return rest.sign < 0 ? rest.add(modulus) : rest;
    }
    public BigInteger pow(int exponent) {
        if (exponent < 0) throw new ArithmeticException("Negative exponent");
        BigInteger result = ONE, square = this;
        for (int rest = exponent; rest != 0; rest >>= 1) {
            if ((rest & 1) != 0) result = result.multiply(square);
            if (rest > 1) square = square.multiply(square);
        }
        return result;
    }
    public BigInteger modPow(BigInteger exponent, BigInteger modulus) {
        if (modulus.sign <= 0) throw new ArithmeticException("BigInteger: modulus not positive");
        if (exponent.sign < 0) return modInverse(modulus).modPow(exponent.negate(), modulus);
        BigInteger result = ONE.mod(modulus), square = mod(modulus);
        int length = exponent.bitLength();
        for (int i = 0; i < length; i++) {
            if (exponent.testBit(i)) result = result.multiply(square).mod(modulus);
            square = square.multiply(square).mod(modulus);
        }
        return result;
    }
    public BigInteger modInverse(BigInteger modulus) {
        if (modulus.sign <= 0) throw new ArithmeticException("BigInteger: modulus not positive");
        if (modulus.equals(ONE)) return ZERO;
        BigInteger a = mod(modulus), b = modulus, x = ONE, y = ZERO;
        while (b.sign != 0) {
            BigInteger[] parts = a.divideAndRemainder(b);
            BigInteger next = x.subtract(parts[0].multiply(y));
            a = b;
            b = parts[1];
            x = y;
            y = next;
        }
        if (!a.equals(ONE)) throw new ArithmeticException("BigInteger not invertible.");
        return x.mod(modulus);
    }
    public BigInteger gcd(BigInteger other) {
        BigInteger a = abs(), b = other.abs();
        while (b.sign != 0) {
            BigInteger rest = a.remainder(b);
            a = b;
            b = rest;
        }
        return a;
    }
    public BigInteger sqrt() {
        if (sign < 0) throw new ArithmeticException("Negative BigInteger");
        if (sign == 0) return ZERO;
        // Newton's method, starting above the result.
        BigInteger root = ONE.shiftLeft((bitLength() + 1) / 2);
        while (true) {
            BigInteger next = root.add(divide(root)).shiftRight(1);
            if (next.compareTo(root) >= 0) return root;
            root = next;
        }
    }
    public BigInteger negate() { return new BigInteger(-sign, digits); }
    public BigInteger abs() { return sign < 0 ? negate() : this; }
    public int signum() { return sign; }
    public BigInteger min(BigInteger other) { return compareTo(other) < 0 ? this : other; }
    public BigInteger max(BigInteger other) { return compareTo(other) > 0 ? this : other; }

    public BigInteger shiftLeft(int count) {
        if (count < 0) return shiftRight(-count);
        if (sign == 0) return this;
        int words = count >>> 5;
        int[] moved = shifted(digits, count & 31);
        int[] result = new int[moved.length + words];
        System.arraycopy(moved, 0, result, words, moved.length);
        return new BigInteger(sign, result);
    }
    public BigInteger shiftRight(int count) {
        if (count < 0) return shiftLeft(-count);
        BigInteger result = $shifted(count);
        // Negative numbers are rounded down.
        return sign < 0 && getLowestSetBit() < count ? result.subtract(ONE) : result;
    }
    public int getLowestSetBit() {
        if (sign == 0) return -1;
        int bit = 0;
        while ((digits[bit >>> 5] >>> (bit & 31) & 1) == 0) bit++;
        return bit;
    }
    public boolean testBit(int bit) {
        if (bit < 0) throw new ArithmeticException("Negative bit address");
        int word = bit >>> 5;
        boolean isSet = word < digits.length && (digits[word] >>> (bit & 31) & 1) != 0;
        // Negative numbers are in two's complement, in which the bits above the lowest one differ.
        return sign < 0 && bit > getLowestSetBit() ? !isSet : isSet;
    }
    public int bitLength() {
        if (sign == 0) return 0;
        int highest = digits[digits.length - 1];
        int length = digits.length * 32;
        while (highest > 0) {
            highest <<= 1;
            length--;
        }
        return sign < 0 && getLowestSetBit() == length - 1 ? length - 1 : length;
    }

    public int intValue() { return digits.length == 0 ? 0 : digits[0] * sign; }
    public long longValue() {
        if (digits.length == 0) return 0;
        long high = digits.length > 1 ? digits[1] : 0;
        return (high << 32 | digits[0] & 0xffffffffL) * sign;
    }
    public float floatValue() { return bitLength() < 64 ? (float) longValue() : Float.parseFloat(toString()); }
    public double doubleValue() { return bitLength() < 64 ? (double) longValue() : Double.parseDouble(toString()); }
    public long longValueExact() {
        if (bitLength() > 63) throw new ArithmeticException("BigInteger out of long range");
        return longValue();
    }
    public int intValueExact() {
        if (bitLength() > 31) throw new ArithmeticException("BigInteger out of int range");
        return intValue();
    }
    public int compareTo(BigInteger other) {
        if (sign != other.sign) return sign < other.sign ? -1 : 1;
        return compare(digits, other.digits) * sign;
    }
    public boolean equals(Object other) { return other instanceof BigInteger that && compareTo(that) == 0; }
    public int hashCode() {
        int hash = 0;
        for (int i = digits.length - 1; i >= 0; i--) hash = 31 * hash + digits[i];
        return hash * sign;
    }
    public String toString() { return toString(10); }
    public String toString(int radix) {
        if (sign == 0) return "0";
        if (radix < 2 || radix > 36) radix = 10;
        int group = $group(radix);
        int factor = 1;
        for (int i = 0; i < group; i++) factor *= radix;
        StringBuilder text = new StringBuilder();
        int[] rest = digits.clone();
        int length = rest.length;
        while (length > 0) {
            int part = divide(rest, factor);
            while (length > 0 && rest[length - 1] == 0) length--;
            if (length < rest.length) rest = Arrays.copyOf(rest, length);
            for (int i = 0; i < group && (length > 0 || part != 0); i++) {
                int digit = part % radix;
                text.append((char) (digit < 10 ? '0' + digit : 'a' + digit - 10));
                part /= radix;
            }
        }
        if (sign < 0) text.append('-');
        return text.reverse().toString();
    }
}

enum RoundingMode { UP, DOWN, CEILING, FLOOR, HALF_UP, HALF_DOWN, HALF_EVEN, UNNECESSARY }

class BigDecimal extends Number implements Comparable<BigDecimal> {
    static final BigDecimal ZERO = new BigDecimal(BigInteger.ZERO, 0);
    static final BigDecimal ONE = new BigDecimal(BigInteger.ONE, 0);
    static final BigDecimal TWO = new BigDecimal(BigInteger.TWO, 0);
    static final BigDecimal TEN = new BigDecimal(BigInteger.TEN, 0);

    // The number is `unscaled` divided by 10 to the power of `scale`.
    private final BigInteger unscaled;
    private final int scale;

    public BigDecimal(BigInteger unscaled, int scale) {
        this.unscaled = Objects.requireNonNull(unscaled);
        this.scale = scale;
    }
    public BigDecimal(BigInteger value) { this(value, 0); }
    public BigDecimal(int value) { this(BigInteger.valueOf(value), 0); }
    public BigDecimal(long value) { this(BigInteger.valueOf(value), 0); }
    public BigDecimal(double value) {
        if (value - value != 0) throw new NumberFormatException("Infinite or NaN");
        long bits = Double.doubleToLongBits(value);
        int exponent = (int) (bits >> 52 & 0x7ff);
        long digits = bits & (1L << 52) - 1;
        if (exponent == 0) exponent = 1;
        else digits |= 1L << 52;
        exponent -= 1075;
        if (digits == 0) exponent = 0;
        while (digits != 0 && (digits & 1) == 0) {
            digits >>= 1;
            exponent++;
        }
        BigInteger exact = BigInteger.valueOf(bits < 0 ? -digits : digits);
        if (exponent > 0) exact = exact.shiftLeft(exponent);
        // Halves are fives divided by ten.
        if (exponent < 0) exact = exact.multiply(BigInteger.valueOf(5).pow(-exponent));
        unscaled = exact;
        scale = Math.max(-exponent, 0);
    }
    public BigDecimal(String text) {
        int length = text.length();
        int position = 0;
        if (length == 0) throw new NumberFormatException();
        boolean isNegative = text.charAt(0) == '-';
        if (isNegative || text.charAt(0) == '+') position++;
        StringBuilder digits = new StringBuilder(isNegative ? "-" : "");
        int count = 0;
        long places = 0;
        boolean hasPoint = false;
        long exponent = 0;
        for (; position < length; position++) {
            char c = text.charAt(position);
            int digit = Character.digit(c, 10);
            if (digit >= 0) {
                digits.append((char) ('0' + digit));
                count++;
                if (hasPoint) places++;
            } else if (c == '.') {
                if (hasPoint) throw new NumberFormatException("Character array contains more than one decimal point.");
                hasPoint = true;
            } else if (c == 'e' || c == 'E') {
                exponent = $exponent(text, position + 1);
                break;
            } else if (length - (isNegative || text.charAt(0) == '+' ? 1 : 0) > 18) {
                // Java reads long numbers in another way.
                throw new NumberFormatException("Character array is missing \"e\" notation exponential mark.");
            } else {
                throw new NumberFormatException("Character " + c
                        + " is neither a decimal digit number, decimal point, nor \"e\" notation exponential mark.");
            }
        }
        if (count == 0) throw new NumberFormatException("No digits found.");
        places -= exponent;
        if (places != (int) places) throw new NumberFormatException("Exponent overflow.");
        unscaled = new BigInteger(digits.toString());
        scale = (int) places;
    }
    private static long $exponent(String text, int position) {
        int length = text.length();
        boolean isNegative = position < length && text.charAt(position) == '-';
        if (isNegative || position < length && text.charAt(position) == '+') position++;
        if (position >= length) throw new NumberFormatException();
        while (length - position > 10 && Character.digit(text.charAt(position), 10) == 0) position++;
        if (length - position > 10) throw new NumberFormatException("Too many nonzero exponent digits.");
        long value = 0;
        for (; position < length; position++) {
            int digit = Character.digit(text.charAt(position), 10);
            if (digit < 0) throw new NumberFormatException("Not a digit.");
            value = value * 10 + digit;
        }
        return isNegative ? -value : value;
    }
    public static BigDecimal valueOf(long value) { return new BigDecimal(value); }
    public static BigDecimal valueOf(long unscaled, int scale) {
        return new BigDecimal(BigInteger.valueOf(unscaled), scale);
    }
    public static BigDecimal valueOf(double value) { return new BigDecimal(Double.toString(value)); }

    private static int $scale(long scale) {
        if (scale > 0x7fffffffL) throw new ArithmeticException("Underflow");
        if (scale < -0x80000000L) throw new ArithmeticException("Overflow");
        return (int) scale;
    }
    // The digits of this number for a scale that is not smaller.
    private BigInteger $at(int larger) {
        if (larger == scale || unscaled.signum() == 0) return unscaled;
        return unscaled.multiply(BigInteger.TEN.pow($scale((long) larger - scale)));
    }
    public BigDecimal add(BigDecimal other) {
        int common = Math.max(scale, other.scale);
        return new BigDecimal($at(common).add(other.$at(common)), common);
    }
    public BigDecimal subtract(BigDecimal other) { return add(other.negate()); }
    public BigDecimal multiply(BigDecimal other) {
        return new BigDecimal(unscaled.multiply(other.unscaled), $scale((long) scale + other.scale));
    }
    private static BigDecimal $divide(BigInteger number, BigInteger by, int scale, RoundingMode mode) {
        BigInteger[] parts = number.divideAndRemainder(by);
        BigInteger result = parts[0], rest = parts[1];
        if (rest.signum() == 0) return new BigDecimal(result, scale);
        int sign = number.signum() * by.signum();
        // Compares the rest with a half.
        int half = rest.abs().shiftLeft(1).compareTo(by.abs());
        boolean isAway = switch (mode) {
            case UP -> true;
            case DOWN -> false;
            case CEILING -> sign > 0;
            case FLOOR -> sign < 0;
            case HALF_UP -> half >= 0;
            case HALF_DOWN -> half > 0;
            case HALF_EVEN -> half > 0 || half == 0 && result.testBit(0);
            case UNNECESSARY -> throw new ArithmeticException("Rounding necessary");
        };
        return new BigDecimal(isAway ? result.add(BigInteger.valueOf(sign)) : result, scale);
    }
    public BigDecimal divide(BigDecimal other, int newScale, RoundingMode mode) {
        Objects.requireNonNull(mode);
        long shift = (long) newScale + other.scale - scale;
        BigInteger number = unscaled, by = other.unscaled;
        if (shift > 0) number = number.multiply(BigInteger.TEN.pow($scale(shift)));
        // Java computes small numbers in another way, with another message.
        if (by.signum() == 0 && Math.abs(shift) < 19 && number.abs().bitLength() < 64) throw new ArithmeticException("/ by zero");
        if (shift < 0) by = by.multiply(BigInteger.TEN.pow($scale(-shift)));
        return $divide(number, by, newScale, mode);
    }
    public BigDecimal divide(BigDecimal other, RoundingMode mode) { return divide(other, scale, mode); }
    public BigDecimal divide(BigDecimal other) {
        if (other.signum() == 0) {
            throw new ArithmeticException(signum() == 0 ? "Division undefined" : "Division by zero");
        }
        long preferred = (long) scale - other.scale;
        if (signum() == 0) {
            return new BigDecimal(BigInteger.ZERO, (int) Math.max(-0x80000000L, Math.min(0x7fffffffL, preferred)));
        }
        // Only twos and fives in the divisor lead to an end of the digits.
        BigInteger rest = other.unscaled.abs();
        rest = rest.divide(rest.gcd(unscaled));
        int twos = rest.getLowestSetBit(), fives = 0;
        rest = rest.shiftRight(twos);
        BigInteger five = BigInteger.valueOf(5);
        while (!rest.equals(BigInteger.ONE)) {
            BigInteger[] parts = rest.divideAndRemainder(five);
            if (parts[1].signum() != 0) {
                throw new ArithmeticException(
                        "Non-terminating decimal expansion; no exact representable decimal result.");
            }
            rest = parts[0];
            fives++;
        }
        int added = Math.max(twos, fives);
        BigInteger result = unscaled.multiply(BigInteger.TEN.pow(added)).divide(other.unscaled);
        return new BigDecimal(result, $scale(preferred + added));
    }
    public BigDecimal divideToIntegralValue(BigDecimal other) {
        if (other.signum() == 0) {
            throw new ArithmeticException(signum() == 0 ? "Division undefined" : "Division by zero");
        }
        int preferred = (int) Math.max(-0x80000000L, Math.min(0x7fffffffL, (long) scale - other.scale));
        BigInteger result = divide(other, 0, RoundingMode.DOWN).unscaled;
        if (preferred >= 0 || result.signum() == 0) return new BigDecimal(new BigDecimal(result).$at(Math.max(preferred, 0)), preferred);
        return new BigDecimal(result).$stripped(preferred);
    }
    public BigDecimal remainder(BigDecimal other) { return subtract(divideToIntegralValue(other).multiply(other)); }
    public BigDecimal[] divideAndRemainder(BigDecimal other) {
        BigDecimal whole = divideToIntegralValue(other);
        return new BigDecimal[] {whole, subtract(whole.multiply(other))};
    }
    public BigDecimal pow(int exponent) {
        if (exponent < 0 || exponent > 999999999) throw new ArithmeticException("Invalid operation");
        return new BigDecimal(unscaled.pow(exponent), $scale((long) scale * exponent));
    }
    public BigDecimal negate() { return new BigDecimal(unscaled.negate(), scale); }
    public BigDecimal plus() { return this; }
    public BigDecimal abs() { return signum() < 0 ? negate() : this; }
    public int signum() { return unscaled.signum(); }
    public int scale() { return scale; }
    public int precision() { return signum() == 0 ? 1 : unscaled.abs().toString().length(); }
    public BigInteger unscaledValue() { return unscaled; }
    public BigDecimal min(BigDecimal other) { return compareTo(other) <= 0 ? this : other; }
    public BigDecimal max(BigDecimal other) { return compareTo(other) >= 0 ? this : other; }

    public BigDecimal setScale(int newScale, RoundingMode mode) {
        Objects.requireNonNull(mode);
        if (newScale == scale) return this;
        if (newScale > scale || signum() == 0) return new BigDecimal($at(newScale), newScale);
        return $divide(unscaled, BigInteger.TEN.pow($scale((long) scale - newScale)), newScale, mode);
    }
    public BigDecimal setScale(int newScale) { return setScale(newScale, RoundingMode.UNNECESSARY); }
    public BigDecimal movePointLeft(int count) { return $moved((long) scale + count); }
    public BigDecimal movePointRight(int count) { return $moved((long) scale - count); }
    private BigDecimal $moved(long newScale) {
        BigDecimal moved = new BigDecimal(unscaled, $scale(newScale));
        return moved.scale < 0 ? moved.setScale(0) : moved;
    }
    public BigDecimal scaleByPowerOfTen(int count) { return new BigDecimal(unscaled, $scale((long) scale - count)); }
    public BigDecimal stripTrailingZeros() { return signum() == 0 ? ZERO : $stripped(-0x80000000L); }
    // Drops zeros at the end while the scale is larger than another one.
    private BigDecimal $stripped(long smallest) {
        BigInteger rest = unscaled;
        long last = scale;
        while (last > smallest) {
            BigInteger[] parts = rest.divideAndRemainder(BigInteger.TEN);
            if (parts[1].signum() != 0) break;
            rest = parts[0];
            last--;
        }
        return new BigDecimal(rest, (int) last);
    }

    public BigInteger toBigInteger() { return setScale(0, RoundingMode.DOWN).unscaled; }
    public BigInteger toBigIntegerExact() { return setScale(0).unscaled; }
    public long longValue() {
        // The lowest 64 bits do not depend on so many zeros at the end, nor on tiny numbers.
        return scale <= -64 || (long) precision() - scale <= 0 ? 0 : toBigInteger().longValue();
    }
    public int intValue() { return (int) longValue(); }
    public long longValueExact() {
        if (signum() == 0) return 0;
        if ((long) precision() - scale > 19) throw new ArithmeticException("Overflow");
        if ((long) precision() - scale <= 0) throw new ArithmeticException("Rounding necessary");
        BigInteger whole = toBigIntegerExact();
        if (whole.bitLength() > 63) throw new ArithmeticException("Overflow");
        return whole.longValue();
    }
    public int intValueExact() {
        long value = longValueExact();
        if (value != (int) value) throw new ArithmeticException("Overflow");
        return (int) value;
    }
    public float floatValue() { return Float.parseFloat(toString()); }
    public double doubleValue() { return Double.parseDouble(toString()); }

    public int compareTo(BigDecimal other) {
        if (signum() != other.signum() || signum() == 0) return Integer.compare(signum(), other.signum());
        // Numbers of different sizes can have scales that are far apart.
        long size = (long) precision() - scale, otherSize = (long) other.precision() - other.scale;
        if (size != otherSize) return size < otherSize ? -signum() : signum();
        int common = Math.max(scale, other.scale);
        return $at(common).compareTo(other.$at(common));
    }
    public boolean equals(Object other) {
        return other instanceof BigDecimal that && scale == that.scale && unscaled.equals(that.unscaled);
    }
    public int hashCode() { return 31 * unscaled.hashCode() + scale; }

    public String toString() { return $text(false); }
    public String toEngineeringString() { return $text(true); }
    private String $text(boolean isEngineering) {
        if (scale == 0) return unscaled.toString();
        String digits = unscaled.abs().toString();
        long exponent = -(long) scale + (digits.length() - 1);
        if (scale > 0 && exponent >= -6) return toPlainString();
        int whole = 1;
        if (isEngineering) {
            int shift = (int) (exponent % 3);
            if (shift < 0) shift += 3;
            exponent -= shift;
            whole += shift;
            if (signum() == 0) {
                // Zeros after the point make the exponent a multiple of three.
                if (whole == 2) digits = "000";
                if (whole == 3) digits = "00";
                if (whole > 1) exponent += 3;
                whole = 1;
            }
        }
        StringBuilder text = new StringBuilder(signum() < 0 ? "-" : "");
        text.append(digits);
        for (int i = digits.length(); i < whole; i++) text.append('0');
        if (digits.length() > whole) text.insert(signum() < 0 ? whole + 1 : whole, '.');
        if (exponent != 0) text.append('E').append(exponent > 0 ? "+" : "").append(exponent);
        return text.toString();
    }
    public String toPlainString() {
        String digits = unscaled.abs().toString();
        String sign = signum() < 0 ? "-" : "";
        if (scale == 0 || scale < 0 && signum() == 0) return sign + digits;
        if (scale < 0) return sign + digits + "0".repeat($scale(-(long) scale));
        int whole = digits.length() - scale;
        if (whole <= 0) return sign + "0." + "0".repeat(-whole) + digits;
        return sign + digits.substring(0, whole) + "." + digits.substring(whole);
    }
}
