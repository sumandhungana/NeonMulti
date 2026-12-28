// Conversions of strings, which the compiler adds to programs that need them.
package main

func runesOf(s string) []rune {
	count := 0
	for range s {
		count++
	}
	// This gives the slice the same capacity as in Go.
	runes := append([]rune{}, make([]rune, count)...)
	next := 0
	for _, r := range s {
		runes[next] = r
		next++
	}
	return runes
}

func appendRune(bytes []byte, r int64) []byte {
	if r < 0 || r > 0x10ffff || r >= 0xd800 && r < 0xe000 {
		r = 0xfffd
	}
	if r < 0x80 {
		return append(bytes, byte(r))
	}
	if r < 0x800 {
		return append(bytes, byte(0xc0|r>>6), byte(0x80|r&0x3f))
	}
	if r < 0x10000 {
		return append(bytes, byte(0xe0|r>>12), byte(0x80|r>>6&0x3f), byte(0x80|r&0x3f))
	}
	return append(bytes, byte(0xf0|r>>18), byte(0x80|r>>12&0x3f), byte(0x80|r>>6&0x3f), byte(0x80|r&0x3f))
}

func textOfRune(r int64) string {
	return string(appendRune(nil, r))
}

func textOfRunes(runes []rune) string {
	var bytes []byte
	for _, r := range runes {
		bytes = appendRune(bytes, int64(r))
	}
	return string(bytes)
}
