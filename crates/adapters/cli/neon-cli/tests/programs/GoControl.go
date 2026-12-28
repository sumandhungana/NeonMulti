// Statements, scopes, and the order in which things happen.
package main

import f "fmt"

func init() { f.Println("first init") }

func init() { f.Println("second init") }

func show(x int) int {
	f.Println("show", x)
	return x
}

func is(x bool) bool {
	f.Println("is", x)
	return x
}

func factorial(n uint64) uint64 {
	if n < 2 {
		return 1
	}
	return n * factorial(n-1)
}

func even(n int) bool {
	if n == 0 {
		return true
	}
	return odd(n - 1)
}

func odd(n int) bool { return n != 0 && even(n-1) }

func named(x int) (result int) {
	if x > 3 {
		result = x * 2
		return
	}
	return x
}

func grade(points int) int {
	switch {
	case points >= 90:
		return 1
	case points >= 50:
		return 2
	default:
		return 3
	}
}

func forever() int {
	i := 0
	for {
		i++
		if i == 10 {
			return i
		}
	}
}

func classify(x int) {
	switch x {
	case 1:
		f.Println("one")
		fallthrough
	case 2, 3:
		f.Println("up to three")
	default:
		f.Println("other")
	case -1:
	case 100:
		if x > 0 {
			break
		}
		f.Println("never")
	}
}

func dynamic(x, y int) {
	switch x := x + 1; show(x) {
	case show(y), show(y + 1):
		f.Println("matched")
	case show(7):
		f.Println("seven")
	}
}

func ignore(_ int, _ bool, int32 float64) float64 { return int32 }

func main() {
	x, y := 1, 2
	x, y = y, x
	x, z := y+10, x
	f.Println(x, y, z)
	if x := show(5); x > 10 {
		f.Println("large")
	} else if y := x * 2; y == 10 {
		f.Println("ten", x, y)
	} else {
		f.Println("none")
	}

outer:
	for i := 0; i < 5; i++ {
		for j := 0; ; j++ {
			switch {
			case j == 3:
				continue outer
			case i == 3:
				break outer
			case (i+j)%2 == 0:
				continue
			}
			f.Println(i, j)
		}
	}
	n := 27
	steps := 0
	for n != 1 {
		if n%2 == 0 {
			n /= 2
		} else {
			n = 3*n + 1
		}
		steps++
	}
	f.Println("steps", steps)

	for _, _ = is(true) && is(false) || is(true), show(1); y < 5; y += 2 {
		y := y * 2
		f.Println(y)
	}
	f.Println("a", show(1)+show(2)*show(3), "b", is(false) && is(true))
	f.Println(factorial(20), even(1001), named(2), named(4), grade(95), grade(50), grade(0))
	f.Println(forever(), ignore(1, true, 2.5))
	classify(1)
	classify(3)
	classify(-1)
	classify(100)
	classify(5)
	dynamic(1, 1)
	dynamic(6, 1)
	switch g := 2.5; g {
	case 1, 2.5:
		f.Println("float")
	}
	switch "a" + "b" {
	case "ab":
		f.Println("text")
	}
	switch b := x > 0; b {
	case false:
	case true:
		f.Println("bool")
	}
	switch show(9) {
	}
	var u, v uint8 = 250, 3
	for u > 0 {
		u += v
		v <<= 1
		v |= 1
		v &^= 4
		if u < 100 {
			break
		}
	}
	f.Println(u, v)
label:
	switch {
	default:
		for {
			break label
		}
	}
	return
	f.Println("never")
}
