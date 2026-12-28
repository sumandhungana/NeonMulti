// Arithmetic, conversions and how numbers are printed.
package main

import "fmt"

func small(a, b int8) {
	fmt.Println(a+b, a-b, a*b, a&b, a|b, a^b, a&^b, -a, ^a, +b)
	if b != 0 {
		fmt.Println(a/b, a%b)
	}
}

func unsigned(a, b uint16) {
	fmt.Println(a+b, a-b, a*b, a/b, a%b, a&b, a|b, a^b, a&^b, -a, ^a)
	fmt.Println(a < b, a <= b, a > b, a >= b, a == b, a != b)
}

func shifts(x int32, u uint32, n uint8, m int) {
	fmt.Println(x<<n, x>>n, u<<n, u>>n, x<<m, x>>m, u<<m, u>>m)
}

func floats(a, b float64) {
	fmt.Println(a+b, a-b, a*b, a/b, -a)
	fmt.Println(a < b, a <= b, a > b, a >= b, a == b, a != b)
}

func untyped(n uint) {
	var wide int64 = 1 << n
	var narrow uint8 = 1<<n + 3
	fmt.Println(wide, narrow, 1<<n, 1<<n == 8, uint16(5<<n), -1>>n, ^(1 << n))
	fmt.Println(byte(1)<<n, 'a'<<n, int64(1)<<n<<n)
	var f float32 = 0.1
	fmt.Println(f, float64(f), f*3, f/3)
}

func convert(i int64, u uint64, f float64) {
	fmt.Println(int8(i), int16(i), int32(i), int(i), uint8(i), uint16(i), uint32(i), uint64(i))
	fmt.Println(int8(u), uint32(u), int64(u), uintptr(u))
	fmt.Println(float32(i), float64(i), float32(u), float64(u))
	fmt.Println(int64(f), int32(f), int8(f), float32(f))
}

func main() {
	small(100, 27)
	small(-128, -1)
	small(-7, 2)
	small(5, 0)
	unsigned(40000, 30000)
	unsigned(3, 5)
	shifts(-5, 0xf0000001, 0, 1)
	shifts(-5, 0xf0000001, 31, 32)
	shifts(-5, 0xf0000001, 200, 1<<40)
	shifts(7, 7, 33, 3)
	floats(1.5, -2.25)
	floats(1e308, 10)
	zero := 0.0
	floats(zero, zero)
	floats(1/zero, -1/zero)
	untyped(3)
	untyped(40)
	untyped(70)
	convert(-1, 1<<64-1, 100.99)
	convert(1<<53+1, 1<<63+1025, -3.7)
	convert(-1<<63, 1<<60+1<<36+1, 0.5)

	fmt.Println(1.0, 100000.0, 1000000.0, 123456789.0, 1e20, 1e21, 0.0001, 0.00001, -zero)
	fmt.Println(5e-324, 1.7976931348623157e308, float32(3.4028235e38), float32(16777216))
	fmt.Println('a', "text", true, "\xff" == "\u00ff", `raw\n`)
	fmt.Println()
	fmt.Println("")
}
