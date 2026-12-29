
// What `fmt`, `errors`, `panic` and `defer` need. The compiler adds what programs use.
// It creates the code of functions without a body.

type errors_errorString struct{ text string }

func (e *errors_errorString) Error() string { return e.text }

func errorsNew(text string) error { return &errors_errorString{text} }

type fmt_wrapError struct {
	text string
	err  error
}

func (e *fmt_wrapError) Error() string { return e.text }
func (e *fmt_wrapError) Unwrap() error { return e.err }

// Errors of the language itself.
type runtime_errorString struct{ text string }

func (e runtime_errorString) Error() string { return e.text }

type runtime_boundsError struct{ text string }

func (e runtime_boundsError) Error() string { return e.text }

type runtime_TypeAssertionError struct{ text string }

func (e *runtime_TypeAssertionError) Error() string { return e.text }

type runtime_PanicNilError struct{ _ int }

func (e *runtime_PanicNilError) Error() string { return "runtime error: panic called with nil argument" }

// Panics. In a program without `defer`, they end it right away.

type panicRecord struct {
	value       any
	previous    *panicRecord
	isRecovered bool
}

type deferredCall struct {
	call func()
	next *deferredCall
}

// Throws the record as an exception, or reports it.
func throwRecord(r *panicRecord)

// Runs a function that can recover from a panic. Returns the panic it ended with.
func callDeferred(call func(), r *panicRecord) *panicRecord

// Whether two interfaces hold the same object.
func isSameValue(a, b any) bool

// Writes to the error output and ends the program.
func failWith(text string)

// The name of the type of a value, and whether that is a string.
func typeName(a any) string
func isText(a any) bool

func panicValue(v any) {
	if v == nil {
		v = &runtime_PanicNilError{}
	}
	throwRecord(&panicRecord{value: v})
}
func panicText(text string)  { panicValue(runtime_errorString{text}) }
func panicBounds(problem int32, index, limit int64, isUnsigned int32) {
	x := formatInt(index)
	isNegative := index < 0 && isUnsigned == 0
	if index < 0 && !isNegative {
		x = formatUint(uint64(index))
	}
	y := formatInt(limit)
	if isNegative {
		y = ""
	}
	text := ""
	with := ""
	switch problem {
	case 0:
		text, with = "["+x+"]", "length"
	case 1:
		text, with = "[:"+x+"]", "length"
	case 2:
		text, with = "[:"+x+"]", "capacity"
	case 3:
		text = "[" + x + ":" + y + "]"
	case 4:
		text, with = "[::"+x+"]", "length"
	case 5:
		text, with = "[::"+x+"]", "capacity"
	case 6:
		text = "[:" + x + ":" + y + "]"
	default:
		text = "[" + x + ":" + y + ":]"
	}
	what := "slice bounds"
	if problem == 0 {
		what = "index"
	}
	text = "runtime error: " + what + " out of range " + text
	if with != "" && !isNegative {
		text += " with " + with + " " + y
	}
	panicValue(runtime_boundsError{text})
}
func checkMake(length, capacity, size int64) {
	limit := int64(1) << 48
	if size > 0 {
		limit /= size
	}
	if length < 0 || length > limit {
		panicText("runtime error: makeslice: len out of range")
	}
	if capacity < length || capacity > limit {
		panicText("runtime error: makeslice: cap out of range")
	}
}
func panicAssertion(value any, static, target, missing string, isInterface bool) {
	text := "interface conversion: "
	if value == nil {
		if isInterface {
			text += "interface"
		} else {
			text += static
		}
		text += " is nil, not " + target
	} else if isInterface {
		text += typeName(value) + " is not " + target + ": missing method " + missing
	} else {
		text += static + " is " + typeName(value) + ", not " + target
	}
	panicValue(&runtime_TypeAssertionError{text})
}
func panicUncomparable(name string) {
	panicText("runtime error: comparing uncomparable type " + name)
}

func pushDeferred(list *deferredCall, call func()) *deferredCall { return &deferredCall{call, list} }
func runDeferred(list *deferredCall, r *panicRecord) *panicRecord {
	for ; list != nil; list = list.next {
		if next := callDeferred(list.call, r); next != nil {
			last := next
			for last.previous != nil {
				last = last.previous
			}
			last.previous = r
			r = next
		} else if r != nil && r.isRecovered {
			r = nil
		}
	}
	return r
}
func recovered(r *panicRecord) any {
	if r == nil || r.isRecovered {
		return nil
	}
	r.isRecovered = true
	return r.value
}

func reportPanic(r *panicRecord) { failWith(describePanic(r) + "\n") }
func describePanic(r *panicRecord) string {
	text := "panic: "
	isRepeated := false
	if p := r.previous; p != nil {
		if isSameValue(p.value, r.value) {
			isRepeated = true
		} else {
			text = describePanic(p) + "\n\tpanic: "
		}
	}
	start := len(text)
	switch v := r.value.(type) {
	case error:
		text += v.Error()
	case interface{ String() string }:
		text += v.String()
	default:
		p := newPrinter('v')
		formatPanic(p, v)
		text += string(p.buffer)
	}
	// Other lines are indented.
	bytes := []byte(text[:start])
	for i := start; i < len(text); i++ {
		bytes = append(bytes, text[i])
		if text[i] == '\n' {
			bytes = append(bytes, '\t')
		}
	}
	text = string(bytes)
	if isRepeated {
		return text + " [recovered, repanicked]"
	}
	if r.isRecovered {
		return text + " [recovered]"
	}
	return text
}

// Formatting.

type printer struct {
	buffer                                 []byte
	verb                                   rune
	width, precision                       int
	hasWidth, hasPrecision                 bool
	isMinus, isPlus, isSharp, isSpace, isZero bool
	isPlusV, isSharpV                      bool
	isFailing                              bool
	// Whether `%w` can be used.
	canWrap bool
}

// Formats what an interface holds. The first value has the depth 0.
func formatAny(p *printer, depth int, a any)

// The same, but like the message for a panic.
func formatPanic(p *printer, a any)

// Formats a number with a verb of `strconv.FormatFloat` and a precision, or -1.
func formatNumber(f float64, verb int32, precision, bits int64) string
func isPrintable(r int32) bool

func newPrinter(verb rune) *printer { return &printer{verb: verb} }

func formatInt(i int64) string {
	if i < 0 {
		return "-" + formatUint(-uint64(i))
	}
	return formatUint(uint64(i))
}
func formatUint(u uint64) string { return string(appendDigits(nil, u, 10, false)) }
func appendDigits(b []byte, u uint64, base uint64, isUpper bool) []byte {
	digits := "0123456789abcdef"
	if isUpper {
		digits = "0123456789ABCDEF"
	}
	var reversed [64]byte
	count := 0
	for {
		reversed[count] = digits[u%base]
		count++
		u /= base
		if u == 0 {
			break
		}
	}
	for count > 0 {
		count--
		b = append(b, reversed[count])
	}
	return b
}

func countRunes(b []byte) (count int) {
	for range string(b) {
		count++
	}
	return
}

func pad(p *printer, b []byte) {
	count := 0
	if p.hasWidth {
		count = p.width - countRunes(b)
	}
	if p.isMinus {
		p.buffer = append(p.buffer, b...)
	}
	fill := byte(' ')
	if p.isZero && !p.isMinus {
		fill = '0'
	}
	for ; count > 0; count-- {
		p.buffer = append(p.buffer, fill)
	}
	if !p.isMinus {
		p.buffer = append(p.buffer, b...)
	}
}

// These return false if the verb does not suit the value.
func formatBool(p *printer, b bool) bool {
	if p.verb != 't' && p.verb != 'v' {
		return false
	}
	if b {
		pad(p, []byte("true"))
	} else {
		pad(p, []byte("false"))
	}
	return true
}
func formatInteger(p *printer, u uint64, isSigned bool) bool {
	base := uint64(10)
	switch p.verb {
	case 'v':
		if p.isSharpV && !isSigned {
			isSharp := p.isSharp
			p.isSharp = true
			formatBased(p, u, 16, isSigned, 'v')
			p.isSharp = isSharp
			return true
		}
	case 'd':
	case 'b':
		base = 2
	case 'o', 'O':
		base = 8
	case 'x', 'X':
		base = 16
	case 'c':
		r := rune(0xfffd)
		if u <= 0x10ffff {
			r = rune(u)
		}
		pad(p, []byte(string(r)))
		return true
	case 'q':
		r := rune(0xfffd)
		if u <= 0x10ffff {
			r = rune(u)
		}
		pad(p, quoteRune(nil, r, '\'', p.isPlus))
		return true
	case 'U':
		b := []byte("U+")
		digits := appendDigits(nil, u, 16, true)
		least := 4
		if p.hasPrecision && p.precision > 4 {
			least = p.precision
		}
		for i := len(digits); i < least; i++ {
			b = append(b, '0')
		}
		b = append(b, digits...)
		if p.isSharp && u <= 0x10ffff && isPrintable(int32(u)) {
			b = append(b, " '"+string(rune(u))+"'"...)
		}
		isZero := p.isZero
		p.isZero = false
		pad(p, b)
		p.isZero = isZero
		return true
	default:
		return false
	}
	formatBased(p, u, base, isSigned, p.verb)
	return true
}
func formatBased(p *printer, u, base uint64, isSigned bool, verb rune) {
	isNegative := isSigned && int64(u) < 0
	if isNegative {
		u = -u
	}
	least := 0
	isZero := p.isZero
	if p.hasPrecision {
		least = p.precision
		if least == 0 && u == 0 {
			p.isZero = false
			pad(p, nil)
			p.isZero = isZero
			return
		}
	} else if isZero && !p.isMinus && p.hasWidth {
		least = p.width
		if isNegative || p.isPlus || p.isSpace {
			least--
		}
	}
	digits := appendDigits(nil, u, base, verb == 'X')
	var b []byte
	if isNegative {
		b = append(b, '-')
	} else if p.isPlus {
		b = append(b, '+')
	} else if p.isSpace {
		b = append(b, ' ')
	}
	if verb == 'O' {
		b = append(b, "0o"...)
	}
	if p.isSharp {
		switch base {
		case 2:
			b = append(b, "0b"...)
		case 8:
			if digits[0] != '0' && len(digits) >= least {
				b = append(b, '0')
			}
		case 16:
			if verb == 'X' {
				b = append(b, "0X"...)
			} else {
				b = append(b, "0x"...)
			}
		}
	}
	for i := len(digits); i < least; i++ {
		b = append(b, '0')
	}
	b = append(b, digits...)
	p.isZero = false
	pad(p, b)
	p.isZero = isZero
}
func formatFloat(p *printer, f float64, bits int64) bool {
	verb := p.verb
	precision := 6
	switch verb {
	case 'v':
		verb, precision = 'g', -1
	case 'g', 'G':
		precision = -1
	case 'e', 'E', 'f':
	case 'F':
		verb = 'f'
	case 'x', 'X', 'b':
		unsupportedFormat("the verb %" + string(verb) + " for floating-point numbers")
	default:
		return false
	}
	if p.hasPrecision {
		precision = p.precision
	}
	text := formatNumber(f, verb, int64(precision), bits)
	if text[0] != '-' && text[0] != '+' {
		text = "+" + text
	}
	if p.isSharp && text[1] != 'I' && text[1] != 'N' {
		text = withAllDigits(text, verb, precision)
	}
	if p.isSpace && text[0] == '+' && !p.isPlus {
		text = " " + text[1:]
	}
	isZero := p.isZero
	if text[1] == 'I' || text[1] == 'N' {
		p.isZero = false
		if text[1] == 'N' && !p.isSpace && !p.isPlus {
			text = text[1:]
		}
	}
	if p.isPlus || text[0] != '+' {
		if p.isZero && !p.isMinus && p.hasWidth && p.width > len(text) {
			p.buffer = append(p.buffer, text[0])
			p.width--
			pad(p, []byte(text[1:]))
			p.width++
		} else {
			pad(p, []byte(text))
		}
	} else {
		pad(p, []byte(text[1:]))
	}
	p.isZero = isZero
	return true
}
// Adds a point and the zeros at the end that are left out otherwise.
func withAllDigits(text string, verb rune, precision int) string {
	digits := 0
	if verb == 'g' || verb == 'G' {
		digits = precision
		if digits < 0 {
			digits = 6
		}
	}
	end := len(text)
	hasPoint := false
	isCounting := false
	for i := 1; i < end; i++ {
		switch c := text[i]; c {
		case '.':
			hasPoint = true
		case 'e', 'E':
			end = i
		default:
			if c != '0' {
				isCounting = true
			}
			if isCounting {
				digits--
			}
		}
	}
	number := []byte(text[:end])
	if !hasPoint {
		if len(number) == 2 && number[1] == '0' {
			digits--
		}
		number = append(number, '.')
	}
	for ; digits > 0; digits-- {
		number = append(number, '0')
	}
	return string(number) + text[end:]
}
func unsupportedFormat(what string) { panicText("not supported yet: " + what) }

func formatText(p *printer, s string) bool {
	switch p.verb {
	case 'v', 's':
		if p.isSharpV {
			formatQuoted(p, s)
			return true
		}
		pad(p, []byte(truncate(p, s)))
	case 'x', 'X':
		formatHex(p, s)
	case 'q':
		formatQuoted(p, s)
	default:
		return false
	}
	return true
}
func truncate(p *printer, s string) string {
	if p.hasPrecision {
		count := p.precision
		for i := range s {
			count--
			if count < 0 {
				return s[:i]
			}
		}
	}
	return s
}
func formatHex(p *printer, s string) {
	if p.hasPrecision && p.precision < len(s) {
		s = s[:p.precision]
	}
	digits := "0123456789abcdef"
	prefix := "0x"
	if p.verb == 'X' {
		digits = "0123456789ABCDEF"
		prefix = "0X"
	}
	var b []byte
	for i := 0; i < len(s); i++ {
		if p.isSpace && i > 0 {
			b = append(b, ' ')
		}
		if p.isSharp && (p.isSpace || i == 0) {
			b = append(b, prefix...)
		}
		b = append(b, digits[s[i]>>4], digits[s[i]&15])
	}
	pad(p, b)
}
func formatQuoted(p *printer, s string) {
	s = truncate(p, s)
	if p.isSharp && !p.isSharpV {
		canBeRaw := true
		for _, r := range s {
			if r == '`' || r == 0xfffd || r == 0xfeff || r == 0x7f || r < ' ' && r != '\t' {
				canBeRaw = false
			}
		}
		if canBeRaw {
			pad(p, []byte("`"+s+"`"))
			return
		}
	}
	b := []byte{'"'}
	for i, r := range s {
		if r == 0xfffd && s[i] != 0xef {
			b = append(b, '\\', 'x')
			b = append(b, "0123456789abcdef"[s[i]>>4], "0123456789abcdef"[s[i]&15])
			continue
		}
		b = appendEscaped(b, r, '"', p.isPlus)
	}
	pad(p, append(b, '"'))
}
func quoteRune(b []byte, r rune, quote byte, isASCII bool) []byte {
	if r >= 0xd800 && r < 0xe000 {
		r = 0xfffd
	}
	return append(appendEscaped(append(b, quote), r, rune(quote), isASCII), quote)
}
func appendEscaped(b []byte, r, quote rune, isASCII bool) []byte {
	if r == quote || r == '\\' {
		return append(b, '\\', byte(r))
	}
	if r < 0x80 && isPrintable(int32(r)) || r >= 0x80 && !isASCII && isPrintable(int32(r)) {
		return append(b, string(r)...)
	}
	switch r {
	case 7:
		return append(b, "\\a"...)
	case 8:
		return append(b, "\\b"...)
	case 9:
		return append(b, "\\t"...)
	case 10:
		return append(b, "\\n"...)
	case 11:
		return append(b, "\\v"...)
	case 12:
		return append(b, "\\f"...)
	case 13:
		return append(b, "\\r"...)
	}
	count := 8
	if r < ' ' || r == 0x7f {
		b = append(b, "\\x"...)
		count = 2
	} else if r < 0x10000 {
		b = append(b, "\\u"...)
		count = 4
	} else {
		b = append(b, "\\U"...)
	}
	for count > 0 {
		count--
		b = append(b, "0123456789abcdef"[r>>(4*uint(count))&15])
	}
	return b
}
func formatPointer(p *printer, address uint64, name string) bool {
	switch p.verb {
	case 'v':
		if p.isSharpV {
			p.buffer = append(p.buffer, "("+name+")("...)
			if address == 0 {
				p.buffer = append(p.buffer, "nil"...)
			} else {
				p.buffer = append(p.buffer, "0x"...)
				p.buffer = appendDigits(p.buffer, address, 16, false)
			}
			p.buffer = append(p.buffer, ')')
			return true
		}
		if address == 0 {
			pad(p, []byte("<nil>"))
			return true
		}
		formatAddress(p, address)
	case 'p':
		formatAddress(p, address)
	case 'b', 'o', 'd', 'x', 'X':
		return formatInteger(p, address, false)
	default:
		return false
	}
	return true
}
func formatAddress(p *printer, address uint64) {
	isSharp := p.isSharp
	p.isSharp = !isSharp
	formatBased(p, address, 16, false, 'x')
	p.isSharp = isSharp
}

// Whether the methods for text apply.
func usesMethods(p *printer) bool {
	if p.isFailing || p.isSharpV {
		return false
	}
	switch p.verb {
	case 'v', 's', 'x', 'X', 'q':
		return true
	}
	return false
}
func isBytesVerb(p *printer) bool {
	return p.verb == 's' || p.verb == 'q' || p.verb == 'x' || p.verb == 'X'
}
func isPointerVerb(p *printer) bool { return p.verb == 'p' }
func formatNil(p *printer)          { pad(p, []byte("<nil>")) }
func formatNilInterface(p *printer, name string) {
	if p.isSharpV {
		p.buffer = append(p.buffer, name+"(nil)"...)
	} else {
		p.buffer = append(p.buffer, "<nil>"...)
	}
}

// Begins what is written for a verb that does not suit a value. Returns the verb.
func beginFailure(p *printer, name string) rune {
	verb := p.verb
	p.buffer = append(p.buffer, "%!"+string(verb)+"("+name+"="...)
	p.verb = 'v'
	p.isFailing = true
	return verb
}
func endFailure(p *printer, verb rune) {
	p.buffer = append(p.buffer, ')')
	p.verb = verb
	p.isFailing = false
}

// Returns whether nothing follows.
func beginList(p *printer, name string, isNil bool, depth int) bool {
	if !p.isSharpV {
		p.buffer = append(p.buffer, '[')
		return false
	}
	if name == "[]uint8" && depth == 0 {
		name = "[]byte"
	}
	if isNil {
		p.buffer = append(p.buffer, name+"(nil)"...)
		return true
	}
	p.buffer = append(p.buffer, name+"{"...)
	return false
}
func separate(p *printer, index int) {
	if index > 0 {
		if p.isSharpV {
			p.buffer = append(p.buffer, ", "...)
		} else {
			p.buffer = append(p.buffer, ' ')
		}
	}
}
func endList(p *printer) {
	if p.isSharpV {
		p.buffer = append(p.buffer, '}')
	} else {
		p.buffer = append(p.buffer, ']')
	}
}
func beginStructure(p *printer, name string) {
	if p.isSharpV {
		p.buffer = append(p.buffer, name...)
	}
	p.buffer = append(p.buffer, '{')
}
func beginField(p *printer, index int, name string) {
	separate(p, index)
	if p.isPlusV || p.isSharpV {
		p.buffer = append(p.buffer, name+":"...)
	}
}
func write(p *printer, text string) { p.buffer = append(p.buffer, text...) }

func formatArgument(p *printer, a any) {
	if p.verb == 'T' {
		if a == nil {
			formatNil(p)
		} else {
			pad(p, []byte(truncate(p, typeName(a))))
		}
		return
	}
	if a == nil {
		if p.verb == 'v' {
			formatNil(p)
		} else {
			write(p, "%!"+string(p.verb)+"(<nil>)")
		}
		return
	}
	if p.verb == 'w' {
		verb := beginFailure(p, typeName(a))
		formatAny(p, 0, a)
		endFailure(p, verb)
		return
	}
	formatAny(p, 0, a)
}

func clearFlags(p *printer) {
	*p = printer{buffer: p.buffer, canWrap: p.canWrap}
}

func parseNumber(s string, i int) (number int, isNumber bool, next int) {
	for ; i < len(s) && s[i] >= '0' && s[i] <= '9'; i++ {
		if number > 1000000 {
			return 0, false, len(s)
		}
		number = number*10 + int(s[i]-'0')
		isNumber = true
	}
	return number, isNumber, i
}

func intOf(args []any, index int) (int, bool, int) {
	if index >= len(args) {
		return 0, false, index
	}
	number := 0
	isInt := true
	switch v := args[index].(type) {
	case int:
		number = v
	case int8:
		number = int(v)
	case int16:
		number = int(v)
	case int32:
		number = int(v)
	case int64:
		number = int(v)
	case uint8:
		number = int(v)
	case uint16:
		number = int(v)
	case uint32:
		number = int(v)
	default:
		isInt = false
	}
	if number > 1000000 || number < -1000000 {
		return 0, false, index + 1
	}
	return number, isInt, index + 1
}

// Parses `[n]`, the number of an argument. Returns its index and what follows.
func argumentNumber(p *printer, s string, i, index, count int, isReordered *bool, isGood *bool) (int, int, bool) {
	if i >= len(s) || s[i] != '[' {
		return index, i, false
	}
	*isReordered = true
	for end := i + 1; end < len(s); end++ {
		if s[end] == ']' {
			number, isNumber, next := parseNumber(s, i+1)
			if !isNumber || next != end {
				*isGood = false
				return index, end + 1, false
			}
			if number < 1 || number > count {
				*isGood = false
				return index, end + 1, true
			}
			return number - 1, end + 1, true
		}
	}
	*isGood = false
	return index, i + 1, false
}

func formatAll(p *printer, format string, args []any) {
	index := 0
	isReordered := false
	end := len(format)
	for i := 0; i < end; {
		isGood := true
		start := i
		for i < end && format[i] != '%' {
			i++
		}
		write(p, format[start:i])
		if i >= end {
			break
		}
		i++
		clearFlags(p)
		for ; i < end; i++ {
			switch format[i] {
			case '#':
				p.isSharp = true
				continue
			case '0':
				p.isZero = true
				continue
			case '+':
				p.isPlus = true
				continue
			case '-':
				p.isMinus = true
				continue
			case ' ':
				p.isSpace = true
				continue
			}
			break
		}
		isAfterIndex := false
		index, i, isAfterIndex = argumentNumber(p, format, i, index, len(args), &isReordered, &isGood)
		if i < end && format[i] == '*' {
			i++
			p.width, p.hasWidth, index = intOf(args, index)
			if !p.hasWidth {
				write(p, "%!(BADWIDTH)")
			}
			if p.width < 0 {
				p.width = -p.width
				p.isMinus = true
				p.isZero = false
			}
			isAfterIndex = false
		} else {
			p.width, p.hasWidth, i = parseNumber(format, i)
			if isAfterIndex && p.hasWidth {
				isGood = false
			}
		}
		if i+1 < end && format[i] == '.' {
			i++
			if isAfterIndex {
				isGood = false
			}
			index, i, isAfterIndex = argumentNumber(p, format, i, index, len(args), &isReordered, &isGood)
			if i < end && format[i] == '*' {
				i++
				p.precision, p.hasPrecision, index = intOf(args, index)
				if p.precision < 0 {
					p.precision = 0
					p.hasPrecision = false
				}
				if !p.hasPrecision {
					write(p, "%!(BADPREC)")
				}
				isAfterIndex = false
			} else {
				p.precision, p.hasPrecision, i = parseNumber(format, i)
				if !p.hasPrecision {
					p.precision = 0
					p.hasPrecision = true
				}
			}
		}
		if !isAfterIndex {
			index, i, isAfterIndex = argumentNumber(p, format, i, index, len(args), &isReordered, &isGood)
		}
		if i >= end {
			write(p, "%!(NOVERB)")
			break
		}
		verb := rune(0)
		size := 0
		for n, r := range format[i:] {
			if n > 0 {
				size = n
				break
			}
			verb = r
			size = end - i
		}
		i += size
		p.verb = verb
		if verb == '%' {
			write(p, "%")
		} else if !isGood {
			write(p, "%!"+string(verb)+"(BADINDEX)")
		} else if index >= len(args) {
			write(p, "%!"+string(verb)+"(MISSING)")
		} else {
			if _, isError := args[index].(error); isError && verb == 'w' && p.canWrap {
				p.verb = 'v'
			}
			if p.verb == 'v' {
				p.isSharpV = p.isSharp
				p.isSharp = false
				p.isPlusV = p.isPlus
				p.isPlus = false
			}
			formatArgument(p, args[index])
			index++
		}
	}
	if !isReordered && index < len(args) {
		clearFlags(p)
		p.verb = 'v'
		write(p, "%!(EXTRA ")
		for i, a := range args[index:] {
			if i > 0 {
				write(p, ", ")
			}
			if a == nil {
				write(p, "<nil>")
			} else {
				write(p, typeName(a)+"=")
				formatArgument(p, a)
			}
		}
		write(p, ")")
	}
}

func joined(args []any) *printer {
	p := newPrinter('v')
	wasText := false
	for i, a := range args {
		isText := a != nil && isText(a)
		if i > 0 && !isText && !wasText {
			write(p, " ")
		}
		formatArgument(p, a)
		wasText = isText
	}
	return p
}
func lineOf(args []any) *printer {
	p := newPrinter('v')
	for i, a := range args {
		if i > 0 {
			write(p, " ")
		}
		formatArgument(p, a)
	}
	write(p, "\n")
	return p
}

func printText(text string)

func printed(p *printer) (int, error) {
	printText(string(p.buffer))
	return len(p.buffer), nil
}
func fmtPrint(args ...any) (int, error)   { return printed(joined(args)) }
func fmtPrintln(args ...any) (int, error) { return printed(lineOf(args)) }
func fmtPrintf(format string, args ...any) (int, error) {
	p := newPrinter('v')
	formatAll(p, format, args)
	return printed(p)
}
func fmtSprint(args ...any) string   { return string(joined(args).buffer) }
func fmtSprintln(args ...any) string { return string(lineOf(args).buffer) }
func fmtSprintf(format string, args ...any) string {
	p := newPrinter('v')
	formatAll(p, format, args)
	return string(p.buffer)
}
func fmtErrorf(format string, args ...any) error {
	p := newPrinter('v')
	p.canWrap = true
	formatAll(p, format, args)
	text := string(p.buffer)
	for i := 0; i+1 < len(format); i++ {
		if format[i] == '%' && format[i+1] == '%' {
			i++
		} else if format[i] == '%' && format[i+1] == 'w' {
			for _, a := range args {
				if err, isError := a.(error); isError {
					return &fmt_wrapError{text, err}
				}
			}
		}
	}
	return &errors_errorString{text}
}
