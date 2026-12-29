// Function literals, functions and methods as values, and the variables that they share.
package main

import "fmt"

type Counter struct{ n int }

func (c *Counter) Next() int      { c.n++; return c.n }
func (c Counter) Get(add int) int { return c.n + add }

type Operation func(int, int) int

func (o Operation) Twice(a, b int) int { return o(o(a, b), b) }

type Handler struct {
	name string
	run  func(...string) (int, error2)
}
type error2 = string

func add(a, b int) int { return a + b }
func apply(f func(int, int) int, a, b int) int {
	if f == nil {
		return -1
	}
	return f(a, b)
}
func adder(n int) func(int) int { return func(m int) int { n += m; return n } }
func compose(fs ...func(int) int) func(int) int {
	return func(x int) int {
		for _, f := range fs {
			x = f(x)
		}
		return x
	}
}
func pair() (func() string, func(string)) {
	text := "start"
	return func() string { return text }, func(s string) { text += s }
}
func sortBy(list []int, less func(a, b int) bool) {
	for i := range list {
		for j := i; j > 0 && less(list[j], list[j-1]); j-- {
			list[j], list[j-1] = list[j-1], list[j]
		}
	}
}
func named() (result int) {
	set := func() { result = 7 }
	set()
	return
}

var square = func(x int) int { return x * x }
var table = []func(int) int{square, func(x int) int { return x + offset }}
var offset = initial()

func initial() int { return 1000 }

type S struct{ v string }

func (s S) String() string { fmt.Println("in", s.v); return "<" + s.v + ">" }

func main() {
	fmt.Println(apply(add, 1, 2), apply(nil, 1, 2), apply(func(a, b int) int { return a * b }, 3, 4))
	a, b := adder(1), adder(10)
	a(1)
	b(1)
	fmt.Println(a(5), b(5))
	fmt.Println(compose(square, adder(1), table[1])(3), compose()(4))
	get, set := pair()
	set("!")
	set("?")
	fmt.Println(get())
	list := []int{3, 1, 2}
	sortBy(list, func(a, b int) bool { return a > b })
	fmt.Println(list, named())

	var fib func(int) int
	fib = func(n int) int {
		if n < 2 {
			return n
		}
		return fib(n-1) + fib(n-2)
	}
	fmt.Println(fib(20))

	// Each iteration has its own variable.
	var fs []func() int
	for i := 0; i < 3; i++ {
		fs = append(fs, func() int { i += 10; return i })
	}
	for i, s := range []string{"a", "bb"} {
		fs = append(fs, func() int { return i*100 + len(s) })
	}
	for a := [2]int{}; a[0] < 2; a[0]++ {
		p := &a
		fs = append(fs, func() int { return p[0] })
	}
	for i := 0; i < 6; i++ {
		inc := func() { i++ }
		inc()
	}
	for _, f := range fs {
		fmt.Println(f(), f())
	}

	c := Counter{5}
	next, value := c.Next, c.Get
	next()
	next()
	fmt.Println(c, value(1), c.Get(1), Counter.Get(c, 2), c.n)
	fmt.Println((*Counter).Next(&c))
	f := Counter.Get
	fmt.Println(f(Counter{1}, 1), Operation(add).Twice(1, 2))
	var o Operation = func(a, b int) int { return a - b }
	fmt.Println(o.Twice(10, 3), o(1, 1))
	h := Handler{"h", func(s ...string) (int, error2) { return len(s), s[0] }}
	n, e := h.run("x", "y")
	fmt.Println(n, e, h.name, h.run != nil)
	func() {
		c := 1
		func() { c++; offset += c }()
		fmt.Println(c, offset)
	}()
	fmt.Println(func(x ...int) int { return len(x) }(1, 2, 3))
	x := struct {
		p Counter
		q [2]Counter
	}{}
	touch := func(i int) *Counter { return &x.q[i] }
	touch(1).Next()
	x.p.Next()
	bump := x.p.Next
	bump()
	fmt.Println(x)
	fmt.Println("a", S{"x"}, []S{{"y"}, {"z"}}, &S{"p"}, 1)
	fmt.Println(struct{ s S }{S{"hidden"}}, struct{ T S }{S{"shown"}})
	var np *S
	fmt.Println(np, []*S{{"q"}})
}
