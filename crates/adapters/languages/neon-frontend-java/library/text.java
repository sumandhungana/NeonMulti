// Formatting, regular expressions, input and random numbers. This is our own code.

// ---- Formatting: `String.format` and `printf`, with the conventions of the English language

class IllegalFormatException extends IllegalArgumentException {
    IllegalFormatException(String message) { super(message); }
}
class UnknownFormatConversionException extends IllegalFormatException {
    public UnknownFormatConversionException(String conversion) { super("Conversion = '" + conversion + "'"); }
}
class MissingFormatArgumentException extends IllegalFormatException {
    public MissingFormatArgumentException(String specifier) { super("Format specifier '" + specifier + "'"); }
}
class IllegalFormatConversionException extends IllegalFormatException {
    IllegalFormatConversionException(char conversion, Object value) {
        super(conversion + " != " + $Type.type_name(value));
    }
}
class IllegalFormatPrecisionException extends IllegalFormatException {
    public IllegalFormatPrecisionException(int precision) { super("" + precision); }
}
class MissingFormatWidthException extends IllegalFormatException {
    public MissingFormatWidthException(String specifier) { super(specifier); }
}
class FormatFlagsConversionMismatchException extends IllegalFormatException {
    public FormatFlagsConversionMismatchException(String flags, char conversion) {
        super("Conversion = " + conversion + ", Flags = " + flags);
    }
}

class $Format {
    private final String format;
    private final Object[] arguments;
    private final StringBuilder result = new StringBuilder();
    // The parts of the current specifier. A width or precision of -1 is missing.
    private String flags;
    private int width, precision;
    private char conversion;

    $Format(String format, Object[] arguments) {
        this.format = format;
        this.arguments = arguments;
    }
    static String format(String format, Object[] arguments) { return new $Format(format, arguments).run(); }

    private boolean has(char flag) { return flags.indexOf(flag) >= 0; }
    private static boolean isDigit(char c) { return c >= '0' && c <= '9'; }

    private String run() {
        int next = 0, last = -1, length = format.length();
        for (int i = 0; i < length; ) {
            char c = format.charAt(i);
            if (c != '%') {
                result.append(c);
                i++;
                continue;
            }
            int start = i++;
            int index = -1;
            int digits = i;
            while (digits < length && isDigit(format.charAt(digits))) digits++;
            if (digits > i && digits < length && format.charAt(digits) == '$') {
                index = Integer.parseInt(format.substring(i, digits)) - 1;
                i = digits + 1;
            }
            int from = i;
            while (i < length && "-#+ 0,(<".indexOf(format.charAt(i)) >= 0) i++;
            flags = format.substring(from, i);
            from = i;
            while (i < length && isDigit(format.charAt(i))) i++;
            width = i > from ? Integer.parseInt(format.substring(from, i)) : -1;
            precision = -1;
            if (i < length && format.charAt(i) == '.') {
                from = ++i;
                while (i < length && isDigit(format.charAt(i))) i++;
                if (i == from) throw new UnknownFormatConversionException(i < length ? "" + format.charAt(i - 1) : ".");
                precision = Integer.parseInt(format.substring(from, i));
            }
            if (i >= length) throw new UnknownFormatConversionException("%");
            conversion = format.charAt(i++);
            String specifier = format.substring(start, i);
            if ((has('-') || has('0')) && width < 0) throw new MissingFormatWidthException(specifier);
            if (conversion == 'n') {
                result.append($Trace.line_separator());
                continue;
            }
            if (conversion == '%') {
                pad("%");
                continue;
            }
            if ("bBhHsScCdoxXeEfgG".indexOf(conversion) < 0) {
                if ("aAtT".indexOf(conversion) >= 0) {
                    throw new UnsupportedOperationException("not supported yet: the format specifier " + specifier);
                }
                throw new UnknownFormatConversionException("" + conversion);
            }
            if (has('<')) {
                index = last;
            } else if (index < 0) {
                index = next++;
            }
            last = index;
            if (index < 0 || arguments != null && index >= arguments.length) {
                throw new MissingFormatArgumentException(specifier);
            }
            convert(arguments == null ? null : arguments[index]);
        }
        return result.toString();
    }

    private void pad(String text) {
        if (conversion >= 'A' && conversion <= 'Z') text = text.toUpperCase();
        int missing = width - text.length();
        if (!has('-')) for (int i = 0; i < missing; i++) result.append(' ');
        result.append(text);
        if (has('-')) for (int i = 0; i < missing; i++) result.append(' ');
    }
    private void padPart(String text) { pad(precision >= 0 && precision < text.length() ? text.substring(0, precision) : text); }

    private void convert(Object value) {
        switch (conversion) {
            case 'b', 'B' -> padPart(value instanceof Boolean b ? "" + b : "" + (value != null));
            case 'h', 'H' -> padPart(value == null ? "null" : Integer.toHexString(value.hashCode()));
            case 's', 'S' -> {
                if (has('#')) throw new FormatFlagsConversionMismatchException("#", conversion);
                padPart("" + value);
            }
            case 'c', 'C' -> {
                if (precision >= 0) throw new IllegalFormatPrecisionException(precision);
                if (value == null) pad("null");
                else if (value instanceof Character c) pad("" + c);
                else if (value instanceof Integer || value instanceof Short || value instanceof Byte) {
                    int code = ((Number) value).intValue();
                    pad(code > 0xffff ? $String.pair(code) : "" + (char) code);
                } else throw new IllegalFormatConversionException(conversion, value);
            }
            case 'd', 'o', 'x', 'X' -> {
                if (precision >= 0) throw new IllegalFormatPrecisionException(precision);
                if (value == null) pad("null");
                else if (value instanceof Integer || value instanceof Long || value instanceof Short || value instanceof Byte) {
                    integer(((Number) value).longValue(), value);
                } else throw new IllegalFormatConversionException(conversion, value);
            }
            default -> {
                if (value == null) pad("null");
                else if (value instanceof Double || value instanceof Float) floating(((Number) value).doubleValue());
                else throw new IllegalFormatConversionException(conversion, value);
            }
        }
    }

    private void integer(long value, Object object) {
        if (conversion == 'd') {
            String digits = "" + value;
            number(value < 0, value < 0 ? digits.substring(1) : digits);
            return;
        }
        if (object instanceof Integer) value &= 0xffffffffL;
        if (object instanceof Short) value &= 0xffff;
        if (object instanceof Byte) value &= 0xff;
        String digits = conversion == 'o' ? Long.toOctalString(value) : Long.toHexString(value);
        String prefix = !has('#') ? "" : conversion == 'o' ? "0" : "0x";
        if (has('0')) digits = "0".repeat(Math.max(0, width - prefix.length() - digits.length())) + digits;
        pad(prefix + digits);
    }

    // Adds signs, separators and zeros to a number without a sign.
    private void number(boolean isNegative, String digits) {
        if (has(',')) {
            int end = 0;
            while (end < digits.length() && isDigit(digits.charAt(end))) end++;
            StringBuilder grouped = new StringBuilder();
            for (int i = 0; i < end; i++) {
                if (i > 0 && (end - i) % 3 == 0) grouped.append(',');
                grouped.append(digits.charAt(i));
            }
            digits = grouped + digits.substring(end);
        }
        String before = isNegative ? has('(') ? "(" : "-" : has('+') ? "+" : has(' ') ? " " : "";
        String after = isNegative && has('(') ? ")" : "";
        if (has('0')) {
            digits = "0".repeat(Math.max(0, width - before.length() - after.length() - digits.length())) + digits;
        }
        pad(before + digits + after);
    }

    private void floating(double value) {
        if (value != value || value - value != 0) {
            String text = value != value ? "NaN" : value < 0 ? has('(') ? "(Infinity)" : "-Infinity" : has('+') ? "+Infinity" : "Infinity";
            pad(text);
            return;
        }
        boolean isNegative = Double.compare(value, 0.0) < 0;
        // The digits of the number and how many of them come before the point.
        String digits = "" + Math.abs(value);
        int exponent = digits.indexOf('E'), point;
        int shift = exponent < 0 ? 0 : Integer.parseInt(digits.substring(exponent + 1));
        if (exponent >= 0) digits = digits.substring(0, exponent);
        point = digits.indexOf('.');
        digits = digits.substring(0, point) + digits.substring(point + 1);
        point += shift;
        int zeros = 0;
        while (zeros < digits.length() - 1 && digits.charAt(zeros) == '0') zeros++;
        digits = digits.substring(zeros);
        point -= zeros;
        boolean isZero = digits.equals("0");
        if (isZero) point = 1;

        int count = precision < 0 ? 6 : precision;
        char kind = conversion == 'E' ? 'e' : conversion == 'G' ? 'g' : conversion;
        if (kind == 'g') {
            if (count == 0) count = 1;
            String rounded = round(digits, count);
            int newPoint = rounded.length() > Math.max(count, 0) && !isZero ? point + 1 : point;
            if (isZero || newPoint > -4 && newPoint <= count) {
                kind = 'f';
                count = isZero ? count - 1 : count - newPoint;
            } else {
                kind = 'e';
                count--;
            }
        }
        if (kind == 'f') {
            // The digits up to the last one that is shown, starting with zeros if necessary.
            if (point < 1) {
                digits = "0".repeat(1 - point) + digits;
                point = 1;
            }
            String rounded = round(digits, point + count);
            if (rounded.length() > point + count) point++;
            String whole = rounded.substring(0, point);
            number(isNegative, count > 0 ? whole + "." + rounded.substring(point) : has('#') ? whole + "." : whole);
        } else {
            String rounded = round(digits, count + 1);
            if (rounded.length() > count + 1) {
                point++;
                rounded = rounded.substring(0, count + 1);
            }
            int power = isZero ? 0 : point - 1;
            String text = rounded.substring(0, 1) + (count > 0 ? "." + rounded.substring(1) : has('#') ? "." : "");
            String size = "" + Math.abs(power);
            text += "e" + (power < 0 ? "-" : "+") + (size.length() < 2 ? "0" + size : size);
            if (has(',') && (conversion | 32) == 'e') throw new FormatFlagsConversionMismatchException(",", conversion);
            number(isNegative, text);
        }
    }
    // Keeps some digits, rounding half up. The result has one more if all of them were nines.
    private static String round(String digits, int count) {
        if (digits.length() <= count) return digits + "0".repeat(count - digits.length());
        char[] kept = digits.substring(0, count).toCharArray();
        if (digits.charAt(count) < '5') return new String(kept);
        int i = count - 1;
        while (i >= 0 && kept[i] == '9') kept[i--] = '0';
        if (i < 0) return "1" + new String(kept);
        kept[i]++;
        return new String(kept);
    }
}

// ---- Regular expressions: a tree of nodes that tries one possibility after the other

class PatternSyntaxException extends IllegalArgumentException {
    private final String description, pattern;
    private final int index;
    public PatternSyntaxException(String description, String pattern, int index) {
        this.description = description;
        this.pattern = pattern;
        this.index = index;
    }
    public String getDescription() { return description; }
    public String getPattern() { return pattern; }
    public int getIndex() { return index; }
    public String getMessage() {
        String line = $Trace.line_separator();
        String text = description + (index >= 0 ? " near index " + index : "") + line + pattern;
        return index >= 0 && index < pattern.length() ? text + line + " ".repeat(index) + "^" : text;
    }
}

final class Pattern {
    static final int CASE_INSENSITIVE = 2;
    static final int MULTILINE = 8;
    static final int DOTALL = 32;

    private final String pattern;
    private final int flags;
    final $Node $start;
    int $groups = 1, $loops;
    final Map<String, Integer> $names = new HashMap<String, Integer>();
    private int next;

    private Pattern(String pattern, int flags) {
        this.pattern = pattern;
        this.flags = flags;
        if ((flags & ~(CASE_INSENSITIVE | MULTILINE | DOTALL)) != 0) throw unsupported("this flag");
        $start = alternatives(new $Last());
        if (next < pattern.length()) throw error("Unmatched closing ')'", next - 1);
    }
    static Pattern compile(String pattern) { return new Pattern(pattern, 0); }
    static Pattern compile(String pattern, int flags) { return new Pattern(pattern, flags); }
    static boolean matches(String pattern, CharSequence text) { return compile(pattern).matcher(text).matches(); }
    static String quote(String text) {
        StringBuilder quoted = new StringBuilder();
        for (char c : text.toCharArray()) {
            if ("\\[](){}.*+?^$|".indexOf(c) >= 0) quoted.append('\\');
            quoted.append(c);
        }
        return quoted.toString();
    }
    public String pattern() { return pattern; }
    public int flags() { return flags; }
    public String toString() { return pattern; }
    public Matcher matcher(CharSequence text) { return new Matcher(this, text.toString()); }
    public Predicate<String> asPredicate() { return s -> matcher(s).find(); }
    public Predicate<String> asMatchPredicate() { return s -> matcher(s).matches(); }

    public String[] split(CharSequence text) { return split(text, 0); }
    public Stream<String> splitAsStream(CharSequence text) { return Arrays.stream(split(text)); }
    public String[] split(CharSequence source, int limit) {
        String text = source.toString();
        List<String> parts = new ArrayList<String>();
        Matcher matcher = matcher(text);
        int start = 0;
        while ((limit <= 0 || parts.size() < limit - 1) && matcher.find()) {
            // Nothing at the start does not separate anything.
            if (matcher.end() == 0) continue;
            parts.add(text.substring(start, matcher.start()));
            start = matcher.end();
        }
        if (start == 0 && parts.isEmpty()) return new String[] {text};
        parts.add(text.substring(start));
        int size = parts.size();
        if (limit == 0) while (size > 0 && parts.get(size - 1).isEmpty()) size--;
        return parts.subList(0, size).toArray(new String[0]);
    }

    // Reading a pattern. Each method gets the node that follows and returns the first one.

    private PatternSyntaxException error(String message, int index) { return new PatternSyntaxException(message, pattern, index); }
    private static UnsupportedOperationException unsupported(String what) {
        return new UnsupportedOperationException("not supported yet: " + what + " in regular expressions");
    }
    private boolean isNext(char c) { return next < pattern.length() && pattern.charAt(next) == c; }
    private boolean eat(char c) {
        if (!isNext(c)) return false;
        next++;
        return true;
    }

    private $Node alternatives($Node after) {
        List<$Node> branches = new ArrayList<$Node>();
        do branches.add(sequence(after)); while (eat('|'));
        return branches.size() == 1 ? branches.get(0) : new $Branch(branches);
    }
    // Nodes are linked from the last one, but read from the first, so this keeps the parts.
    private $Node sequence($Node after) {
        List<$Part> parts = new ArrayList<$Part>();
        while (next < pattern.length() && !isNext('|') && !isNext(')')) parts.add(repeated(part()));
        $Node node = after;
        for (int i = parts.size() - 1; i >= 0; i--) node = parts.get(i).link(node);
        return node;
    }
    private $Part repeated($Part part) {
        if (next >= pattern.length()) return part;
        int min, max;
        char c = pattern.charAt(next);
        if (c == '*' || c == '+' || c == '?') {
            next++;
            min = c == '+' ? 1 : 0;
            max = c == '?' ? 1 : Integer.MAX_VALUE;
        } else if (c == '{') {
            next++;
            min = number();
            max = min;
            if (eat(',')) max = isNext('}') ? Integer.MAX_VALUE : number();
            if (!eat('}')) throw error("Unclosed counted closure", next);
            if (max < min) throw error("Illegal repetition range", next - 1);
        } else {
            return part;
        }
        int mode = eat('?') ? 1 : eat('+') ? 2 : 0;
        if (isNext('*') || isNext('+') || isNext('?')) throw error("Dangling meta character '" + pattern.charAt(next) + "'", next);
        if (part.set != null) return new $Part(part.set, null, min, max, mode);
        int loop = $loops++, least = min, most = max;
        return new $Part(null, after -> {
            $Loop node = new $Loop(loop, least, most, mode, after);
            node.body = part.link(node);
            return new $LoopStart(loop, node);
        }, 1, 1, 0);
    }
    private int number() {
        int start = next, value = 0;
        while (next < pattern.length() && pattern.charAt(next) >= '0' && pattern.charAt(next) <= '9') {
            value = value * 10 + pattern.charAt(next++) - '0';
        }
        if (next == start) throw error("Illegal repetition", start - 1);
        return value;
    }

    private $Part node(UnaryOperator<$Node> link) { return new $Part(null, link, 1, 1, 0); }
    private $Part set(IntPredicate set) { return new $Part(set, null, 1, 1, 0); }
    private IntPredicate one(int c) {
        if ((flags & CASE_INSENSITIVE) != 0 && c < 128 && Character.isLetter((char) c)) return x -> (x | 32) == (c | 32) && x < 128;
        return x -> x == c;
    }

    private $Part part() {
        int start = next;
        char c = pattern.charAt(next++);
        switch (c) {
            case '.': return set((flags & DOTALL) != 0 ? x -> true : x -> !isLineEnd(x));
            case '[': return set(characters());
            case '^': return (flags & MULTILINE) != 0
                    ? node(after -> new $Check(4, after)) : node(after -> new $Check(0, after));
            case '$': return (flags & MULTILINE) != 0
                    ? node(after -> new $Check(5, after)) : node(after -> new $Check(1, after));
            case '(': return group(start);
            case '*', '+', '?': throw error("Dangling meta character '" + c + "'", start);
            case '{': throw error("Illegal repetition", start);
            case '\\': break;
            default: return set(one(c));
        }
        if (next >= pattern.length()) throw error("Unexpected internal error", next);
        c = pattern.charAt(next);
        if (c >= '1' && c <= '9') {
            next++;
            int group = c - '0';
            return node(after -> new $Reference(group, after));
        }
        switch (c) {
            case 'b': next++; return node(after -> new $Check(2, after));
            case 'B': next++; return node(after -> new $Check(3, after));
            case 'A': next++; return node(after -> new $Check(0, after));
            case 'Z': next++; return node(after -> new $Check(1, after));
            case 'z': next++; return node(after -> new $Check(6, after));
            case 'Q': {
                int end = pattern.indexOf("\\E", ++next);
                String text = pattern.substring(next, end < 0 ? pattern.length() : end);
                next = end < 0 ? pattern.length() : end + 2;
                return node(after -> {
                    for (int i = text.length() - 1; i >= 0; i--) after = new $Repeat(one(text.charAt(i)), 1, 1, 0, after);
                    return after;
                });
            }
            default: return set(escape());
        }
    }
    static boolean isLineEnd(int c) { return c == '\n' || c == '\r' || c == 0x85 || c == 0x2028 || c == 0x2029; }

    // Reads what follows a backslash and stands for one character.
    private IntPredicate escape() {
        if (next >= pattern.length()) throw error("Illegal/unsupported escape sequence", next);
        char c = pattern.charAt(next++);
        switch (c) {
            case 'd': return x -> x >= '0' && x <= '9';
            case 'D': return x -> x < '0' || x > '9';
            case 's': return x -> isSpace(x);
            case 'S': return x -> !isSpace(x);
            case 'w': return x -> isWord(x);
            case 'W': return x -> !isWord(x);
            case 'h': return x -> x == ' ' || x == '\t' || x == 0xa0 || x == 0x1680 || x == 0x180e || x >= 0x2000 && x <= 0x200a || x == 0x202f || x == 0x205f || x == 0x3000;
            case 't': return one('\t');
            case 'n': return one('\n');
            case 'r': return one('\r');
            case 'f': return one('\f');
            case 'e': return one(27);
            case 'a': return one(7);
            case 'x': return one(code(2));
            case 'u': return one(code(4));
            case 'p', 'P': {
                int end = pattern.indexOf('}', next);
                if (!isNext('{') || end < 0) throw unsupported("\\" + c);
                String name = pattern.substring(next + 1, end);
                next = end + 1;
                IntPredicate set = switch (name) {
                    case "Lower" -> x -> x >= 'a' && x <= 'z';
                    case "Upper" -> x -> x >= 'A' && x <= 'Z';
                    case "Alpha" -> x -> (x | 32) >= 'a' && (x | 32) <= 'z';
                    case "Digit" -> x -> x >= '0' && x <= '9';
                    case "Alnum" -> x -> isWord(x) && x != '_';
                    case "Punct" -> x -> x > ' ' && x < 127 && (!isWord(x) || x == '_');
                    case "Space" -> x -> isSpace(x);
                    case "Blank" -> x -> x == ' ' || x == '\t';
                    default -> throw unsupported("\\p{" + name + "}");
                };
                return c == 'p' ? set : set.negate();
            }
            default:
                if ((c | 32) >= 'a' && (c | 32) <= 'z') {
                    if ("GRXkNvVHcE".indexOf(c) >= 0) throw unsupported("\\" + c);
                    throw error("Illegal/unsupported escape sequence", next - 1);
                }
                if (c == '0') throw unsupported("\\0");
                return one(c);
        }
    }
    static boolean isSpace(int c) { return c == ' ' || c >= 9 && c <= 13; }
    static boolean isWord(int c) { return c == '_' || c >= '0' && c <= '9' || (c | 32) >= 'a' && (c | 32) <= 'z' && c < 128; }
    private int code(int digits) {
        int value = 0;
        for (int i = 0; i < digits; i++) {
            int digit = next < pattern.length() ? "0123456789abcdef".indexOf(Character.toLowerCase(pattern.charAt(next++))) : -1;
            if (digit < 0) throw error(digits == 2 ? "Illegal hexadecimal escape sequence" : "Illegal Unicode escape sequence", next);
            value = value * 16 + digit;
        }
        return value;
    }

    // Reads the characters of a class after the opening bracket.
    private IntPredicate characters() {
        boolean isNegated = eat('^');
        IntPredicate set = x -> false;
        boolean isFirst = true;
        while (true) {
            if (next >= pattern.length()) throw error("Unclosed character class", pattern.length() - 1);
            if (!isFirst && eat(']')) break;
            isFirst = false;
            if (isNext('&') && next + 1 < pattern.length() && pattern.charAt(next + 1) == '&') {
                next += 2;
                IntPredicate left = set, right;
                // Everything up to the bracket belongs to the other side.
                IntPredicate rest = charactersUpTo();
                right = rest;
                set = left.and(right);
                break;
            }
            set = set.or(item());
        }
        return isNegated ? set.negate() : set;
    }
    private IntPredicate charactersUpTo() {
        IntPredicate set = x -> false;
        while (!eat(']')) {
            if (next >= pattern.length()) throw error("Unclosed character class", pattern.length() - 1);
            if (isNext('&') && next + 1 < pattern.length() && pattern.charAt(next + 1) == '&') {
                next += 2;
                return set.and(charactersUpTo());
            }
            set = set.or(item());
        }
        return set;
    }
    private IntPredicate item() {
        if (eat('[')) return characters();
        int first = single();
        if (first < 0) return escape();
        if (isNext('-') && next + 1 < pattern.length() && pattern.charAt(next + 1) != ']' && pattern.charAt(next + 1) != '[') {
            next++;
            int last = single();
            if (last < first) throw error("Illegal character range", next - 1);
            if ((flags & CASE_INSENSITIVE) != 0) {
                return x -> x >= first && x <= last || x < 128 && Character.isLetter((char) x) && ((x ^ 32) >= first && (x ^ 32) <= last);
            }
            return x -> x >= first && x <= last;
        }
        return one(first);
    }
    // Reads a character that can be part of a range, or returns -1 before one for `escape`.
    private int single() {
        char c = pattern.charAt(next++);
        if (c != '\\') return c;
        if (next >= pattern.length()) throw error("Illegal/unsupported escape sequence", next);
        char e = pattern.charAt(next);
        int control = "tnrf".indexOf(e);
        if (control >= 0) {
            next++;
            return "\t\n\r\f".charAt(control);
        }
        if (e == 'x' || e == 'u') {
            next++;
            return code(e == 'x' ? 2 : 4);
        }
        if ((e | 32) >= 'a' && (e | 32) <= 'z' || e >= '0' && e <= '9') return -1;
        next++;
        return e;
    }

    private $Part group(int start) {
        int number = 0, kind = 0;
        if (eat('?')) {
            if (eat(':')) kind = 1;
            else if (eat('=')) kind = 2;
            else if (eat('!')) kind = 3;
            else if (eat('<') && !isNext('=') && !isNext('!')) {
                int end = pattern.indexOf('>', next);
                if (end < 0) throw error("named capturing group is missing trailing '>'", next);
                $names.put(pattern.substring(next, end), $groups);
                next = end + 1;
            } else throw unsupported("this kind of group");
        }
        if (kind == 0) number = $groups++;
        int group = number, sort = kind;
        // The inside is read now, but linked once it is known what follows.
        $Node end = sort >= 2 ? new $Last() : new $GroupEnd(group);
        $Node inside = alternatives(end);
        if (!eat(')')) throw error("Unclosed group", pattern.length());
        if (sort >= 2) return node(after -> new $Look(inside, sort == 2, after));
        return node(after -> {
            (($GroupEnd) end).after = after;
            return sort == 1 ? inside : new $GroupStart(group, inside);
        });
    }
}

// A piece of a pattern before it is linked: either a set of characters with how often it
// repeats, or a function that creates the nodes.
class $Part {
    final IntPredicate set;
    private final UnaryOperator<$Node> create;
    private final int min, max, mode;
    $Part(IntPredicate set, UnaryOperator<$Node> create, int min, int max, int mode) {
        this.set = min == 1 && max == 1 ? set : null;
        this.create = set == null ? create : after -> new $Repeat(set, min, max, mode, after);
        this.min = min;
        this.max = max;
        this.mode = mode;
    }
    $Node link($Node after) { return create.apply(after); }
}

abstract class $Node {
    // Tries to match from a position on, including everything that follows.
    abstract boolean match(Matcher m, int i);
}
class $Last extends $Node {
    boolean match(Matcher m, int i) {
        if (m.$isWhole && i != m.$text.length()) return false;
        m.$end = i;
        return true;
    }
}
class $Repeat extends $Node {
    private final IntPredicate set;
    private final int min, max, mode;
    private final $Node after;
    $Repeat(IntPredicate set, int min, int max, int mode, $Node after) {
        this.set = set;
        this.min = min;
        this.max = max;
        this.mode = mode;
        this.after = after;
    }
    boolean match(Matcher m, int i) {
        String text = m.$text;
        int length = text.length(), count = 0;
        if (min == 1 && max == 1) return i < length && set.test(text.charAt(i)) && after.match(m, i + 1);
        while (count < min) {
            if (i >= length || !set.test(text.charAt(i))) return false;
            i++;
            count++;
        }
        if (mode == 1) {
            while (!after.match(m, i)) {
                if (count >= max || i >= length || !set.test(text.charAt(i))) return false;
                i++;
                count++;
            }
            return true;
        }
        int least = i;
        while (count < max && i < length && set.test(text.charAt(i))) {
            i++;
            count++;
        }
        if (mode == 2) return after.match(m, i);
        for (; i >= least; i--) if (after.match(m, i)) return true;
        return false;
    }
}
class $Branch extends $Node {
    private final List<$Node> branches;
    $Branch(List<$Node> branches) { this.branches = branches; }
    boolean match(Matcher m, int i) {
        for ($Node branch : branches) if (branch.match(m, i)) return true;
        return false;
    }
}
class $GroupStart extends $Node {
    private final int group;
    private final $Node inside;
    $GroupStart(int group, $Node inside) {
        this.group = group;
        this.inside = inside;
    }
    boolean match(Matcher m, int i) {
        int saved = m.$opened[group];
        m.$opened[group] = i;
        if (inside.match(m, i)) return true;
        m.$opened[group] = saved;
        return false;
    }
}
class $GroupEnd extends $Node {
    private final int group;
    $Node after;
    $GroupEnd(int group) { this.group = group; }
    boolean match(Matcher m, int i) {
        if (group == 0) return after.match(m, i);
        int start = m.$starts[group], end = m.$ends[group];
        m.$starts[group] = m.$opened[group];
        m.$ends[group] = i;
        if (after.match(m, i)) return true;
        m.$starts[group] = start;
        m.$ends[group] = end;
        return false;
    }
}
class $LoopStart extends $Node {
    private final int loop;
    private final $Loop node;
    $LoopStart(int loop, $Loop node) {
        this.loop = loop;
        this.node = node;
    }
    boolean match(Matcher m, int i) {
        int count = m.$counts[loop], last = m.$positions[loop];
        m.$counts[loop] = 0;
        m.$positions[loop] = -1;
        boolean isMatch = node.match(m, i);
        m.$counts[loop] = count;
        m.$positions[loop] = last;
        return isMatch;
    }
}
class $Loop extends $Node {
    private final int loop, min, max, mode;
    private final $Node after;
    $Node body;
    $Loop(int loop, int min, int max, int mode, $Node after) {
        if (mode == 2) throw new UnsupportedOperationException("not supported yet: possessive groups in regular expressions");
        this.loop = loop;
        this.min = min;
        this.max = max;
        this.mode = mode;
        this.after = after;
    }
    private boolean again(Matcher m, int i, int count, int last) {
        m.$counts[loop] = count + 1;
        m.$positions[loop] = i;
        boolean isMatch = body.match(m, i);
        m.$counts[loop] = count;
        m.$positions[loop] = last;
        return isMatch;
    }
    boolean match(Matcher m, int i) {
        int count = m.$counts[loop], last = m.$positions[loop];
        if (count < min) return again(m, i, count, last);
        // Repeating nothing would never end.
        boolean isPossible = count < max && i != last;
        if (mode == 1) return after.match(m, i) || isPossible && again(m, i, count, last);
        return isPossible && again(m, i, count, last) || after.match(m, i);
    }
}
class $Reference extends $Node {
    private final int group;
    private final $Node after;
    $Reference(int group, $Node after) {
        this.group = group;
        this.after = after;
    }
    boolean match(Matcher m, int i) {
        if (group >= m.$starts.length || m.$starts[group] < 0) return false;
        String text = m.$text.substring(m.$starts[group], m.$ends[group]);
        return m.$text.startsWith(text, i) && after.match(m, i + text.length());
    }
}
class $Look extends $Node {
    private final $Node inside, after;
    private final boolean isWanted;
    $Look($Node inside, boolean isWanted, $Node after) {
        this.inside = inside;
        this.isWanted = isWanted;
        this.after = after;
    }
    boolean match(Matcher m, int i) {
        boolean isWhole = m.$isWhole;
        m.$isWhole = false;
        boolean isMatch = inside.match(m, i);
        m.$isWhole = isWhole;
        return isMatch == isWanted && after.match(m, i);
    }
}
// Conditions on a position: 0 start, 1 end, 2 word boundary, 3 none, 4 start of a line, 5 end
// of a line, 6 the very end.
class $Check extends $Node {
    private final int kind;
    private final $Node after;
    $Check(int kind, $Node after) {
        this.kind = kind;
        this.after = after;
    }
    private static boolean isWord(String text, int i) {
        return i >= 0 && i < text.length() && (Pattern.isWord(text.charAt(i)) || text.charAt(i) >= 128 && Character.isLetterOrDigit(text.charAt(i)));
    }
    boolean match(Matcher m, int i) {
        String text = m.$text;
        int length = text.length();
        boolean isInLine = i > 0 && i < length && text.charAt(i - 1) == '\r' && text.charAt(i) == '\n';
        boolean isTrue = switch (kind) {
            case 0 -> i == 0;
            case 1 -> i == length || i == length - 1 && Pattern.isLineEnd(text.charAt(i)) && !isInLine
                    || i == length - 2 && text.charAt(i) == '\r' && text.charAt(i + 1) == '\n';
            case 2 -> isWord(text, i - 1) != isWord(text, i);
            case 3 -> isWord(text, i - 1) == isWord(text, i);
            case 4 -> i == 0 || i < length && Pattern.isLineEnd(text.charAt(i - 1)) && !isInLine;
            case 5 -> i == length || Pattern.isLineEnd(text.charAt(i)) && !isInLine;
            default -> i == length;
        };
        return isTrue && after.match(m, i);
    }
}

final class Matcher {
    private final Pattern pattern;
    final String $text;
    boolean $isWhole;
    int $end;
    // Where groups begin and end, or -1. The first is the whole match.
    final int[] $starts, $ends, $opened;
    // For loops, how often they ran and where the last time began.
    final int[] $counts, $positions;
    private boolean isFound;
    private int next, appended;

    Matcher(Pattern pattern, String text) {
        this.pattern = pattern;
        $text = text;
        $starts = new int[pattern.$groups];
        $ends = new int[pattern.$groups];
        $opened = new int[pattern.$groups];
        $counts = new int[pattern.$loops];
        $positions = new int[pattern.$loops];
        reset();
    }
    private boolean at(int i) {
        for (int k = 0; k < $starts.length; k++) $starts[k] = $ends[k] = $opened[k] = -1;
        isFound = pattern.$start.match(this, i);
        if (isFound) {
            $starts[0] = i;
            $ends[0] = $end;
        }
        return isFound;
    }
    public Matcher reset() {
        next = appended = 0;
        isFound = false;
        return this;
    }
    public Pattern pattern() { return pattern; }
    public boolean matches() {
        $isWhole = true;
        boolean result = at(0);
        $isWhole = false;
        next = $end;
        return result;
    }
    public boolean lookingAt() {
        boolean result = at(0);
        next = $end;
        return result;
    }
    public boolean find() {
        for (int i = next; i <= $text.length(); i++) {
            if (at(i)) {
                // After an empty match, the next one begins later.
                next = $end == i ? i + 1 : $end;
                return true;
            }
        }
        next = $text.length() + 1;
        return false;
    }
    public boolean find(int start) {
        if (start < 0 || start > $text.length()) throw new IndexOutOfBoundsException("Illegal start index");
        next = start;
        return find();
    }
    private int check(int group) {
        if (!isFound) throw new IllegalStateException("No match found");
        if (group < 0 || group >= $starts.length) throw new IndexOutOfBoundsException("No group " + group);
        return group;
    }
    private int named(String name) {
        Integer group = pattern.$names.get(name);
        if (group == null) throw new IllegalArgumentException("No group with name <" + name + ">");
        return group;
    }
    public int groupCount() { return $starts.length - 1; }
    public String group() { return group(0); }
    public String group(int group) {
        check(group);
        return $starts[group] < 0 ? null : $text.substring($starts[group], $ends[group]);
    }
    public String group(String name) { return group(named(name)); }
    public int start() { return start(0); }
    public int start(int group) {
        if (!isFound) throw new IllegalStateException("No match available");
        return $starts[check(group)];
    }
    public int end() { return end(0); }
    public int end(int group) {
        if (!isFound) throw new IllegalStateException("No match available");
        return $ends[check(group)];
    }
    static String quoteReplacement(String text) { return text.replace("\\", "\\\\").replace("$", "\\$"); }
    private void expand(String replacement, StringBuilder result) {
        for (int i = 0; i < replacement.length(); i++) {
            char c = replacement.charAt(i);
            if (c == '\\') {
                if (++i == replacement.length()) throw new IllegalArgumentException("character to be escaped is missing");
                result.append(replacement.charAt(i));
            } else if (c == '$') {
                if (++i == replacement.length()) throw new IllegalArgumentException("Illegal group reference: group index is missing");
                c = replacement.charAt(i);
                int group;
                if (c == '{') {
                    int end = replacement.indexOf('}', i);
                    if (end < 0) throw new IllegalArgumentException("named capturing group is missing trailing '}'");
                    group = named(replacement.substring(i + 1, end));
                    i = end;
                } else {
                    if (c < '0' || c > '9') throw new IllegalArgumentException("Illegal group reference");
                    group = c - '0';
                    if (group > groupCount()) throw new IndexOutOfBoundsException("No group " + group);
                    // More digits belong to the number as long as there is such a group.
                    while (i + 1 < replacement.length()) {
                        int digit = replacement.charAt(i + 1) - '0';
                        if (digit < 0 || digit > 9 || group * 10 + digit > groupCount()) break;
                        group = group * 10 + digit;
                        i++;
                    }
                }
                String text = group(group);
                if (text != null) result.append(text);
            } else {
                result.append(c);
            }
        }
    }
    public Matcher appendReplacement(StringBuilder result, String replacement) {
        int start = start();
        StringBuilder expanded = new StringBuilder();
        expand(replacement, expanded);
        result.append($text, appended, start).append(expanded);
        appended = end();
        return this;
    }
    public StringBuilder appendTail(StringBuilder result) { return result.append($text.substring(appended)); }
    public Matcher appendReplacement(StringBuffer result, String replacement) {
        StringBuilder added = new StringBuilder();
        appendReplacement(added, replacement);
        result.append(added);
        return this;
    }
    public StringBuffer appendTail(StringBuffer result) { return result.append($text.substring(appended)); }
    private String replace(String replacement, boolean isOnce) {
        reset();
        StringBuilder result = new StringBuilder();
        int copied = 0;
        while (find()) {
            result.append($text.substring(copied, start()));
            expand(replacement, result);
            copied = end();
            if (isOnce) break;
        }
        return result.append($text.substring(copied)).toString();
    }
    public String replaceAll(String replacement) { return replace(replacement, false); }
    public String replaceFirst(String replacement) { return replace(Objects.requireNonNull(replacement), true); }
}

// ---- Input and output

interface AutoCloseable { void close() throws Exception; }
interface Closeable extends AutoCloseable { void close() throws IOException; }
interface Flushable { void flush() throws IOException; }
interface Appendable {
    Appendable append(char character) throws IOException;
    Appendable append(CharSequence text) throws IOException;
    Appendable append(CharSequence text, int start, int end) throws IOException;
}
interface Serializable { }

// Only those whose rules are the ones that all text follows here.
final class Locale {
    static final Locale ROOT = new Locale("");
    static final Locale ENGLISH = new Locale("en");
    static final Locale US = new Locale("en_US");
    private final String name;
    private Locale(String name) { this.name = name; }
    public String toString() { return name; }
}

class PrintStream implements Appendable {
    private final boolean isError;
    PrintStream(boolean isError) { this.isError = isError; }
    private void write(String text) { if (isError) $Trace.print_error(text); else System.out.print(text); }
    public void print(String a) { write("" + a); }
    public void print(Object a) { write("" + a); }
    public void print(boolean a) { write("" + a); }
    public void print(char a) { write("" + a); }
    public void print(int a) { write("" + a); }
    public void print(long a) { write("" + a); }
    public void print(float a) { write("" + a); }
    public void print(double a) { write("" + a); }
    public void print(char[] a) { write(String.valueOf(a)); }
    public void println() { write($Trace.line_separator()); }
    public void println(String a) { write(a + $Trace.line_separator()); }
    public void println(Object a) { println("" + a); }
    public void println(boolean a) { println("" + a); }
    public void println(char a) { println("" + a); }
    public void println(int a) { println("" + a); }
    public void println(long a) { println("" + a); }
    public void println(float a) { println("" + a); }
    public void println(double a) { println("" + a); }
    public void println(char[] a) { println(String.valueOf(a)); }
    public PrintStream printf(String format, Object... arguments) {
        write($Format.format(format, arguments));
        return this;
    }
    public PrintStream format(String format, Object... arguments) { return printf(format, arguments); }
    public PrintStream append(char character) {
        print(character);
        return this;
    }
    public PrintStream append(CharSequence text) {
        print(String.valueOf(text));
        return this;
    }
    public PrintStream append(CharSequence text, int start, int end) {
        return append((text == null ? "null" : text).subSequence(start, end));
    }
    public void flush() { $Trace.print_error(""); }
}

class $Input {
    // The next line with the characters that end it, or null at the end of the input.
    private static native String read_line();
    static String next() {
        // Other threads can run while this one waits.
        long[] frames = $Trace.frames;
        int depth = $Trace.depth;
        String line = read_line();
        $Trace.frames = frames;
        $Trace.depth = depth;
        return line;
    }
}

// Only for `System.in`.
class InputStream implements Closeable {
    private String line = "";
    private int position;
    String $line() {
        String rest = line.substring(position);
        line = "";
        position = 0;
        return rest.isEmpty() ? $Input.next() : rest;
    }
    public void close() { }
}

abstract class Reader implements Closeable {
    protected Reader() { }
    public int read() throws IOException {
        char[] one = new char[1];
        return read(one, 0, 1) == -1 ? -1 : one[0];
    }
    public int read(char[] target) throws IOException { return read(target, 0, target.length); }
    public abstract int read(char[] target, int start, int count) throws IOException;
    public abstract void close() throws IOException;
    public boolean ready() throws IOException { return false; }
    public boolean markSupported() { return false; }
    public void mark(int limit) throws IOException { throw new IOException("mark() not supported"); }
    public void reset() throws IOException { throw new IOException("reset() not supported"); }
    public long skip(long count) throws IOException {
        if (count < 0) throw new IllegalArgumentException("skip value is negative");
        long skipped = 0;
        while (skipped < count && read() != -1) skipped++;
        return skipped;
    }
    // Some of the text that follows, with all of a line, or null at the end.
    String $line() throws IOException {
        StringBuilder line = new StringBuilder();
        while (true) {
            int next = read();
            if (next == -1) return line.length() == 0 ? null : line.toString();
            line.append((char) next);
            if (next == '\n') return line.toString();
        }
    }
    static void $check(int length, int start, int count) {
        if (start < 0 || count < 0 || start > length - count) {
            throw new IndexOutOfBoundsException("Range [" + start + ", " + start + " + " + count
                    + ") out of bounds for length " + length);
        }
    }
}
class InputStreamReader extends Reader {
    private final InputStream input;
    private String piece = "";
    private int position;
    public InputStreamReader(InputStream input) { this.input = Objects.requireNonNull(input); }
    private boolean fill() {
        while (position == piece.length()) {
            String next = input.$line();
            if (next == null) return false;
            piece = next;
            position = 0;
        }
        return true;
    }
    public int read() throws IOException { return fill() ? piece.charAt(position++) : -1; }
    public int read(char[] target, int start, int count) throws IOException {
        Reader.$check(target.length, start, count);
        if (count == 0) return 0;
        if (!fill()) return -1;
        count = Math.min(count, piece.length() - position);
        for (int i = 0; i < count; i++) target[start + i] = piece.charAt(position + i);
        position += count;
        return count;
    }
    String $line() {
        if (!fill()) return null;
        String rest = piece.substring(position);
        position = piece.length();
        return rest;
    }
    public boolean ready() { return position < piece.length(); }
    public void close() throws IOException { }
}
class StringReader extends Reader {
    // Null after closing.
    private String text;
    private int position;
    private int marked;
    public StringReader(String text) { this.text = Objects.requireNonNull(text); }
    private void open() throws IOException { if (text == null) throw new IOException("Stream closed"); }
    public int read() throws IOException {
        open();
        return position < text.length() ? text.charAt(position++) : -1;
    }
    public int read(char[] target, int start, int count) throws IOException {
        open();
        Reader.$check(target.length, start, count);
        if (count == 0) return 0;
        if (position == text.length()) return -1;
        count = Math.min(count, text.length() - position);
        text.getChars(position, position + count, target, start);
        position += count;
        return count;
    }
    public long skip(long count) throws IOException {
        open();
        if (position == text.length()) return 0;
        long moved = Math.max(-position, Math.min(text.length() - position, count));
        position += (int) moved;
        return moved;
    }
    String $line() throws IOException {
        open();
        if (position == text.length()) return null;
        String rest = text.substring(position);
        position = text.length();
        return rest;
    }
    public boolean ready() throws IOException {
        open();
        return true;
    }
    public boolean markSupported() { return true; }
    public void mark(int limit) throws IOException {
        if (limit < 0) throw new IllegalArgumentException("Read-ahead limit < 0");
        open();
        marked = position;
    }
    public void reset() throws IOException {
        open();
        position = marked;
    }
    public void close() { text = null; }
}

abstract class Writer implements Appendable, Closeable, Flushable {
    protected Writer() { }
    public void write(int character) throws IOException {
        char[] one = {(char) character};
        write(one, 0, 1);
    }
    public void write(char[] source) throws IOException { write(source, 0, source.length); }
    public abstract void write(char[] source, int start, int count) throws IOException;
    public void write(String text) throws IOException { write(text, 0, text.length()); }
    public void write(String text, int start, int count) throws IOException {
        write(text.substring(start, start + count).toCharArray(), 0, count);
    }
    public Writer append(char character) throws IOException {
        write(character);
        return this;
    }
    public Writer append(CharSequence text) throws IOException {
        write(String.valueOf(text));
        return this;
    }
    public Writer append(CharSequence text, int start, int end) throws IOException {
        return append((text == null ? "null" : text).subSequence(start, end));
    }
    public abstract void flush() throws IOException;
    public abstract void close() throws IOException;
}
class StringWriter extends Writer {
    private final StringBuffer text = new StringBuffer();
    public StringWriter() { }
    public StringWriter(int size) {
        if (size < 0) throw new IllegalArgumentException("Negative buffer size");
    }
    public void write(int character) { text.append((char) character); }
    public void write(char[] source, int start, int count) {
        Reader.$check(source.length, start, count);
        text.append(source, start, count);
    }
    public void write(String added) { text.append(added); }
    public void write(String added, int start, int count) { text.append(added.substring(start, start + count)); }
    public StringWriter append(char character) {
        write(character);
        return this;
    }
    public StringWriter append(CharSequence added) {
        write(String.valueOf(added));
        return this;
    }
    public StringWriter append(CharSequence added, int start, int end) {
        return append((added == null ? "null" : added).subSequence(start, end));
    }
    public StringBuffer getBuffer() { return text; }
    public String toString() { return text.toString(); }
    public void flush() { }
    public void close() throws IOException { }
}
class BufferedReader extends Reader {
    private final Reader source;
    private String buffer = "";
    private int position;
    // Where `reset` returns to in the buffer, which keeps what follows, or -1.
    private int marked = -1;
    private boolean isClosed;

    public BufferedReader(Reader source) { this.source = Objects.requireNonNull(source); }
    private boolean fill() throws IOException {
        if (isClosed) throw new IOException("Stream closed");
        if (position < buffer.length()) return true;
        String line = source.$line();
        String kept = marked < 0 ? "" : buffer.substring(marked);
        if (marked > 0) marked = 0;
        position = kept.length();
        buffer = line == null ? kept : kept + line;
        return line != null;
    }
    String $line() throws IOException {
        if (!fill()) return null;
        String rest = buffer.substring(position);
        position = buffer.length();
        return rest;
    }
    public boolean markSupported() { return true; }
    public void mark(int limit) throws IOException {
        if (limit < 0) throw new IllegalArgumentException("Read-ahead limit < 0");
        if (isClosed) throw new IOException("Stream closed");
        marked = position;
    }
    public void reset() throws IOException {
        if (isClosed) throw new IOException("Stream closed");
        if (marked < 0) throw new IOException("Stream not marked");
        position = marked;
    }
    public int read() throws IOException { return fill() ? buffer.charAt(position++) : -1; }
    public int read(char[] target, int start, int count) throws IOException {
        if (isClosed) throw new IOException("Stream closed");
        Reader.$check(target.length, start, count);
        int done = 0;
        // Does not wait for more input than there is.
        while (done < count && (done == 0 || position < buffer.length() || source.ready()) && fill()) {
            int part = Math.min(count - done, buffer.length() - position);
            for (int i = 0; i < part; i++) target[start + done + i] = buffer.charAt(position + i);
            position += part;
            done += part;
        }
        return done == 0 && count > 0 ? -1 : done;
    }
    public boolean ready() throws IOException {
        if (isClosed) throw new IOException("Stream closed");
        return position < buffer.length() || source.ready();
    }
    public Stream<String> lines() {
        return new Stream<String>(null, false) {
            boolean $advance() { return ($value = readLine()) != null; }
        };
    }
    public String readLine() throws IOException {
        if (!fill()) return null;
        int end = position;
        while (end < buffer.length() && buffer.charAt(end) != '\n' && buffer.charAt(end) != '\r') end++;
        String line = buffer.substring(position, end);
        if (end + 1 < buffer.length() && buffer.charAt(end) == '\r' && buffer.charAt(end + 1) == '\n') end++;
        position = Math.min(end + 1, buffer.length());
        return line;
    }
    public void close() throws IOException {
        isClosed = true;
        source.close();
    }
}

// The encoding of text in addresses.
class URLEncoder {
    static void $check(String encoding) throws UnsupportedEncodingException {
        if (encoding.equalsIgnoreCase("UTF-8") || encoding.equalsIgnoreCase("UTF8")) return;
        throw new UnsupportedOperationException("not supported yet: the encoding " + encoding);
    }
    static String encode(String text, String encoding) throws UnsupportedEncodingException {
        $check(encoding);
        return $encode(text);
    }
    static String encode(String text, Charset encoding) {
        if (encoding.$kind != 0) throw new UnsupportedOperationException("not supported yet: the encoding " + encoding);
        return $encode(text);
    }
    private static String $encode(String text) {
        StringBuilder result = new StringBuilder();
        for (int i = 0; i < text.length(); i++) {
            int c = text.codePointAt(i);
            if (c < 128 && Character.isLetterOrDigit((char) c) || c == '.' || c == '-' || c == '*' || c == '_') {
                result.append((char) c);
            } else if (c == ' ') {
                result.append('+');
            } else if (c < 0x80) {
                add(result, c);
            } else if (c < 0x800) {
                add(result, 0xc0 | c >> 6);
                add(result, 0x80 | c & 63);
            } else if (c >= 0xd800 && c <= 0xdfff) {
                // Half of a character.
                add(result, '?');
            } else if (c < 0x10000) {
                add(result, 0xe0 | c >> 12);
                add(result, 0x80 | c >> 6 & 63);
                add(result, 0x80 | c & 63);
            } else {
                add(result, 0xf0 | c >> 18);
                add(result, 0x80 | c >> 12 & 63);
                add(result, 0x80 | c >> 6 & 63);
                add(result, 0x80 | c & 63);
                i++;
            }
        }
        return result.toString();
    }
    private static void add(StringBuilder result, int unit) {
        result.append('%').append("0123456789ABCDEF".charAt(unit >> 4)).append("0123456789ABCDEF".charAt(unit & 15));
    }
}
class URLDecoder {
    static String decode(String text, String encoding) throws UnsupportedEncodingException {
        URLEncoder.$check(encoding);
        StringBuilder result = new StringBuilder();
        int length = text.length();
        int position = 0;
        while (position < length) {
            char c = text.charAt(position);
            if (c != '%') {
                result.append(c == '+' ? ' ' : c);
                position++;
                continue;
            }
            int[] bytes = new int[(length - position) / 3];
            int count = 0;
            while (position + 2 < length && text.charAt(position) == '%') {
                String digits = text.substring(position + 1, position + 3);
                for (int i = 0; i < 2; i++) {
                    char digit = digits.charAt(i);
                    if (Character.digit(digit, 16) < 0 && (i > 0 || digit != '-' && digit != '+')) {
                        throw new IllegalArgumentException("URLDecoder: Illegal hex characters in escape (%) pattern"
                                + " - Error at index " + i + " in: \"" + digits + "\"");
                    }
                }
                int value = Integer.parseInt(digits, 16);
                if (value < 0) {
                    throw new IllegalArgumentException(
                            "URLDecoder: Illegal hex characters in escape (%) pattern - negative value");
                }
                bytes[count++] = value;
                position += 3;
            }
            if (position < length && text.charAt(position) == '%') {
                throw new IllegalArgumentException("URLDecoder: Incomplete trailing escape (%) pattern");
            }
            decode(bytes, count, result);
        }
        return result.toString();
    }
    // Decodes UTF-8. Each part that cannot begin or continue a character becomes a question mark
    // in a diamond.
    private static void decode(int[] bytes, int count, StringBuilder result) {
        int i = 0;
        while (i < count) {
            int first = bytes[i++];
            if (first < 0x80) {
                result.append((char) first);
                continue;
            }
            int more = first >= 0xc2 && first < 0xe0 ? 1 : first >= 0xe0 && first < 0xf0 ? 2 : first >= 0xf0 && first < 0xf5 ? 3 : 0;
            int c = first & 0x3f >> more;
            // Not all bytes can follow the first one, or characters would be longer than needed
            // or too large.
            int low = first == 0xe0 ? 0xa0 : first == 0xf0 ? 0x90 : 0x80;
            int high = first == 0xf4 ? 0x8f : 0xbf;
            boolean isValid = more > 0;
            while (more > 0 && isValid) {
                isValid = i < count && bytes[i] >= low && bytes[i] <= high;
                if (!isValid) break;
                c = c << 6 | bytes[i++] & 0x3f;
                low = 0x80;
                high = 0xbf;
                more--;
            }
            boolean isHalf = c >= 0xd800 && c <= 0xdfff;
            result.appendCodePoint(isValid && !isHalf ? c : 0xfffd);
        }
    }
}

final class Scanner implements Iterator<String>, Closeable {
    private final InputStream input;
    private String buffer;
    private int position;
    private boolean isClosed;

    public Scanner(InputStream input) {
        this.input = Objects.requireNonNull(input);
        buffer = "";
    }
    public Scanner(String text) {
        input = null;
        buffer = Objects.requireNonNull(text);
    }
    private boolean more() {
        String line = input == null ? null : input.$line();
        if (line == null) return false;
        buffer = buffer.substring(position) + line;
        position = 0;
        return true;
    }
    private void open() { if (isClosed) throw new IllegalStateException("Scanner closed"); }
    // Finds the next word without using it up, or returns null. `wordStart` is where it begins.
    private int wordStart;
    private String peek() {
        open();
        int start = 0;
        while (true) {
            start = position;
            while (start < buffer.length() && Character.isWhitespace(buffer.charAt(start))) start++;
            if (start < buffer.length()) break;
            if (!more()) return null;
        }
        int end = start;
        while (true) {
            while (end < buffer.length() && !Character.isWhitespace(buffer.charAt(end))) end++;
            if (end < buffer.length()) break;
            int moved = position;
            if (!more()) break;
            start -= moved;
            end -= moved;
        }
        wordStart = start;
        return buffer.substring(start, end);
    }
    private String use(String word) {
        position = wordStart + word.length();
        return word;
    }
    private String required() {
        String word = peek();
        if (word == null) throw new NoSuchElementException();
        return word;
    }
    public boolean hasNext() { return peek() != null; }
    public String next() { return use(required()); }

    // Removes separators of thousands from a number, or returns null if it is none.
    private static String integer(String word) {
        if (word == null) return null;
        boolean isSigned = word.startsWith("-") || word.startsWith("+");
        String digits = isSigned ? word.substring(1) : word;
        if (digits.indexOf(',') >= 0) {
            String[] parts = digits.split(",", -1);
            for (int i = 0; i < parts.length; i++) {
                if (i == 0 ? parts[i].isEmpty() || parts[i].length() > 3 : parts[i].length() != 3) return null;
            }
            digits = digits.replace(",", "");
        }
        if (digits.isEmpty()) return null;
        for (char c : digits.toCharArray()) if (!Character.isDigit(c)) return null;
        return isSigned ? word.charAt(0) + digits : digits;
    }
    private static boolean fits(String number, long min, long max) {
        try {
            long value = Long.parseLong(number);
            return value >= min && value <= max;
        } catch (NumberFormatException e) {
            return false;
        }
    }
    private long whole(long min, long max) {
        String word = required(), number = integer(word);
        if (number == null) throw new InputMismatchException();
        if (!fits(number, min, max)) throw new InputMismatchException("For input string: \"" + number + "\"");
        use(word);
        return Long.parseLong(number);
    }
    private boolean hasWhole(long min, long max) {
        String number = integer(peek());
        return number != null && fits(number, min, max);
    }
    public boolean hasNextInt() { return hasWhole(Integer.MIN_VALUE, Integer.MAX_VALUE); }
    public int nextInt() { return (int) whole(Integer.MIN_VALUE, Integer.MAX_VALUE); }
    public boolean hasNextLong() { return hasWhole(Long.MIN_VALUE, Long.MAX_VALUE); }
    public long nextLong() { return whole(Long.MIN_VALUE, Long.MAX_VALUE); }
    public boolean hasNextShort() { return hasWhole(Short.MIN_VALUE, Short.MAX_VALUE); }
    public short nextShort() { return (short) whole(Short.MIN_VALUE, Short.MAX_VALUE); }
    public boolean hasNextByte() { return hasWhole(Byte.MIN_VALUE, Byte.MAX_VALUE); }
    public byte nextByte() { return (byte) whole(Byte.MIN_VALUE, Byte.MAX_VALUE); }
    private static String decimal(String word) {
        if (word == null) return null;
        int point = word.indexOf('.');
        String whole = point < 0 ? word : word.substring(0, point);
        if (whole.indexOf(',') >= 0) {
            whole = integer(whole);
            if (whole == null) return null;
        }
        String number = point < 0 ? whole : whole + word.substring(point);
        char last = number.charAt(number.length() - 1);
        boolean isName = number.endsWith("NaN") || number.endsWith("Infinity");
        return $Text.is_number(number) != 0 && (isName || last >= '0' && last <= '9' || last == '.') ? number : null;
    }
    public boolean hasNextDouble() { return decimal(peek()) != null; }
    public double nextDouble() {
        String word = required(), number = decimal(word);
        if (number == null) throw new InputMismatchException();
        use(word);
        return Double.parseDouble(number);
    }
    public boolean hasNextFloat() { return hasNextDouble(); }
    public boolean hasNextBoolean() {
        String word = peek();
        return "true".equalsIgnoreCase(word) || "false".equalsIgnoreCase(word);
    }
    public boolean nextBoolean() {
        String word = required();
        if (!hasNextBoolean()) throw new InputMismatchException();
        return Boolean.parseBoolean(use(word));
    }

    // Finds the end of the current line, reading more if necessary.
    private int lineEnd() {
        int end = position;
        while (true) {
            while (end < buffer.length() && !Pattern.isLineEnd(buffer.charAt(end))) end++;
            if (end < buffer.length()) return end;
            int moved = position;
            if (!more()) return end;
            end -= moved;
        }
    }
    public boolean hasNextLine() {
        open();
        lineEnd();
        return position < buffer.length();
    }
    public String nextLine() {
        if (!hasNextLine()) throw new NoSuchElementException("No line found");
        int end = lineEnd();
        String line = buffer.substring(position, end);
        boolean isLong = end + 1 < buffer.length() && buffer.charAt(end) == '\r' && buffer.charAt(end + 1) == '\n';
        position = Math.min(end + (isLong ? 2 : 1), buffer.length());
        return line;
    }
    public void close() { isClosed = true; }
}

// ---- Random numbers, with the sequence that the documentation of java.util.Random specifies

class Random {
    private static long created = 8682522807148012L;
    private long seed;

    public Random() { this((created *= 1181783497276652981L) ^ $Clock.nanos()); }
    public Random(long seed) { setSeed(seed); }
    public void setSeed(long seed) { this.seed = (seed ^ 0x5DEECE66DL) & (1L << 48) - 1; }
    protected int next(int bits) {
        seed = seed * 0x5DEECE66DL + 0xBL & (1L << 48) - 1;
        return (int) (seed >>> 48 - bits);
    }
    public int nextInt() { return next(32); }
    public int nextInt(int bound) {
        if (bound <= 0) throw new IllegalArgumentException("bound must be positive");
        int bits = next(31);
        if ((bound & -bound) == bound) return (int) (bound * (long) bits >> 31);
        int value = bits % bound;
        while (bits - value + (bound - 1) < 0) {
            bits = next(31);
            value = bits % bound;
        }
        return value;
    }
    public int nextInt(int origin, int bound) {
        if (origin >= bound) throw new IllegalArgumentException("bound must be greater than origin");
        int value = nextInt(), range = bound - origin, mask = range - 1;
        if ((range & mask) == 0) return (value & mask) + origin;
        if (range > 0) {
            for (int bits = value >>> 1; bits + mask - (value = bits % range) < 0; ) bits = nextInt() >>> 1;
            return value + origin;
        }
        while (value < origin || value >= bound) value = nextInt();
        return value;
    }
    public long nextLong() { return ((long) next(32) << 32) + next(32); }
    public boolean nextBoolean() { return next(1) != 0; }
    public float nextFloat() { return next(24) / (float) (1 << 24); }
    public double nextDouble() { return (((long) next(26) << 27) + next(27)) / (double) (1L << 53); }
    public IntStream ints() { return IntStream.generate(() -> nextInt()); }
    public IntStream ints(long size) {
        if (size < 0) throw new IllegalArgumentException("size must be non-negative");
        return $sizedInt(size, () -> nextInt());
    }
    private static IntStream $sizedInt(long size, IntSupplier create) {
        return new IntStream(null, false) {
            private long left = size;
            boolean $advance() {
                if (left == 0) return false;
                left--;
                $value = create.getAsInt();
                return true;
            }
            long $count() { return size; }
        };
    }
    public DoubleStream doubles() { return DoubleStream.generate(() -> nextDouble()); }
    public DoubleStream doubles(long size) {
        if (size < 0) throw new IllegalArgumentException("size must be non-negative");
        return $sizedDouble(size, () -> nextDouble());
    }
    private static DoubleStream $sizedDouble(long size, DoubleSupplier create) {
        return new DoubleStream(null, false) {
            private long left = size;
            boolean $advance() {
                if (left == 0) return false;
                left--;
                $value = create.getAsDouble();
                return true;
            }
            long $count() { return size; }
        };
    }
    public IntStream ints(int origin, int bound) {
        if (origin >= bound) throw new IllegalArgumentException("bound must be greater than origin");
        return IntStream.generate(() -> nextInt(origin, bound));
    }
    public IntStream ints(long size, int origin, int bound) {
        if (size < 0) throw new IllegalArgumentException("size must be non-negative");
        if (origin >= bound) throw new IllegalArgumentException("bound must be greater than origin");
        return $sizedInt(size, () -> nextInt(origin, bound));
    }
    public void nextBytes(byte[] bytes) {
        for (int i = 0; i < bytes.length; ) {
            for (int value = nextInt(), n = Math.min(bytes.length - i, 4); n-- > 0; value >>= 8) bytes[i++] = (byte) value;
        }
    }
}

class $Clock {
    static native long millis();
    static native long nanos();
    // Bits that nobody can predict.
    static native long random();
    static native void exit(int code);
    // What kind of letter a character is: 1 for any, plus 2 for upper or 4 for lower case.
    static native int letter(int character);
}
// For `Math.random`, created when it is first needed.
class $Random { static Random $shared; }
