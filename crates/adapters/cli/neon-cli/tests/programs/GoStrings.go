// Strings, their bytes and characters, and conversions.
package main

import "fmt"

func reverse(s string) string {
	runes := []rune(s)
	for i, j := 0, len(runes)-1; i < j; i, j = i+1, j-1 {
		runes[i], runes[j] = runes[j], runes[i]
	}
	return string(runes)
}

func repeat(s string, n int) string {
	result := ""
	for range n {
		result += s
	}
	return result
}

func compare(a, b string) {
	fmt.Println(a == b, a != b, a < b, a <= b, a > b, a >= b)
}

func words(s string) []string {
	var result []string
	start := -1
	for i, c := range s + " " {
		if c != ' ' && start < 0 {
			start = i
		} else if c == ' ' && start >= 0 {
			result = append(result, s[start:i])
			start = -1
		}
	}
	return result
}

func main() {
	var empty string
	s := "héllo, 世界"
	fmt.Println(s, len(s), empty, len(empty), empty == "", s[1], s[2:5], s[:1], s[10:])
	fmt.Println(reverse(s), repeat("ab", 3)+"!", repeat("x", 0) == empty)
	compare("abc", "abd")
	compare("abc", "ab")
	compare("", "")
	compare("\xff", "z")
	for i, c := range "a\xffé\xe4\xb8" {
		fmt.Println(i, c, string(c))
	}
	for i := range "né" {
		fmt.Println(i)
	}
	fmt.Println(words("  the quick  brown fox "), len(words("")))

	bytes := []byte("neon")
	bytes[0] = 'N'
	copied := string(bytes)
	bytes[1] = '!'
	fmt.Println(copied, string(bytes), bytes, []rune("né"), string([]rune{0x4e16, -1, 0xd800, 'x'}))
	n := 0x20ac
	fmt.Println(string(rune(n)), string(rune(65)), string(rune(n-n-1)), string(byte(n)))
	bytes = append(bytes, " and more"...)
	fmt.Println(string(bytes))
	fmt.Println(copy(bytes, "copy"))
	fmt.Println(string(bytes[:6]))
	part := s[len(s)-6:]
	part += part[3:] + "."
	fmt.Println(part, part[len(part)-1] == '.', "abc"[n%3], "const"[1:3])
	switch part[:3] {
	case "x", "世":
		fmt.Println("found")
	default:
		fmt.Println("lost")
	}
	names := [3]string{"b", 2: "a"}
	names[1] = names[0] + names[2]
	names[0], names[2] = names[2], names[0]
	names[1] += "c"
	fmt.Println(names, names == [3]string{"a", "bac", "b"}, names[1][1:])
}
