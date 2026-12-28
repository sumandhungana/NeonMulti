// Constants are exact and only get a type where they are used.
package main

import "fmt"

const big = 1 << 200
const (
	third        = 1.0 / 3
	shifted      = big >> 198
	later        = earlier + 1
	earlier      = 41
	small   int8 = -1 << 7
)

const (
	a, b = iota, iota * 10
	c, d
	_, _
	e, f
)

const (
	_  = iota
	KB = 1 << (10 * iota)
	MB
	GB
)

const (
	first uint8 = iota + 250
	second
	third2
)

const name, enabled = "neon" + `\` + "go", !false && 1 < 2

func main() {
	fmt.Println(shifted, big/(big-1), later, small, third, third*3 == 1)
	fmt.Println(a, b, c, d, e, f, KB, MB, GB, first, second, third2)
	fmt.Println(name, enabled, len(name), len("h\u00e9"), name < "neoo", name+"!" == "neon")
	fmt.Println(0.1+0.2, 0.1+0.2 == 0.3, 1e400/1e399, 7/2, 7/2.0, -7/2, -7%3, 7.0/2)
	fmt.Println('a'+1, 'a'*1.0, 'z'-'a', 2.0*3, 1<<3.0, 5.0<<1)
	fmt.Println(^0, ^uint8(5), -5>>1, 6&^3, 6^3, -6|1, -6&0xff)
	fmt.Println(0x_ff, 0b1010, 0o17, 017, 1_000_000, 0x1p-2, 0x1.8p1, .5e1)
	fmt.Println(uint64(1<<64-1), int64(-1<<63), float32(0.1), float64(float32(0.1)))
	fmt.Println(9007199254740993.0, 1e23, 2.2250738585072011e-308, float32(16777217.0))
	const local = iota + 5
	const big = "hides the other"
	fmt.Println(local, big)
	{
		const (
			x = 1 + iota*2
			y
		)
		true := x
		fmt.Println(true, y)
	}
}
