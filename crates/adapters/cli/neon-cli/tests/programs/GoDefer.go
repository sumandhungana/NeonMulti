// `defer`, `panic` and `recover`.
package main

import (
	"errors"
	"fmt"
)

type Res struct{ name string }

func open(n string) *Res    { fmt.Println("open", n); return &Res{n} }
func (r *Res) Close()       { fmt.Println("close", r.name) }
func (r Res) Show(p string) { fmt.Println(p, r.name) }

func order() {
	for i := 0; i < 3; i++ {
		defer fmt.Println("deferred", i)
	}
	defer func() { fmt.Println("closure") }()
	r := open("x")
	defer r.Close()
	defer r.Show("shown")
	r.name = "y"
	fmt.Println("end of order")
}
func named(n int) (result int, err error) {
	defer func() {
		if r := recover(); r != nil {
			err = fmt.Errorf("recovered: %v", r)
			result *= 2
		}
	}()
	result = n
	if n > 2 {
		panic(fmt.Sprintf("too large: %d", n))
	}
	if n == 2 {
		var s []int
		_ = s[n]
	}
	return n + 100, nil
}
func unnamed(n int) (int, string) {
	defer func() { recover() }()
	if n == 0 {
		panic("zero")
	}
	return n, "ok"
}
func double(x int) (y int) {
	defer func() { y *= 2 }()
	y = 1
	return x
}
func nested() (s string) {
	defer func() {
		r := recover()
		s += fmt.Sprint("|outer ", r)
	}()
	defer func() {
		defer func() { s += fmt.Sprint("inner ", recover()) }()
		panic("second")
	}()
	panic("first")
}
func helper() any { return recover() }
func indirect() (s string) {
	defer func() { s += fmt.Sprint(" real ", recover()) }()
	defer func() { s += fmt.Sprint("helper ", helper()) }()
	defer func() { func() { s += fmt.Sprint("literal ", recover(), " ") }() }()
	panic("p")
}
func direct() (s string) {
	defer func() { s = fmt.Sprint("after ", recover()) }()
	defer helper()
	panic("gone")
}
func method() {
	defer (&R{}).Handle("m")
	panic(errors.New("oops"))
}

type R struct{}

func (*R) Handle(n string) { fmt.Println(n, recover()) }
func loop() (n int) {
	for i := range 5 {
		func() {
			defer func() {
				if recover() == nil {
					n++
				}
			}()
			if i%2 == 0 {
				panic(i)
			}
			n += 10
		}()
	}
	return
}
func deep(n int) {
	defer func() { depth++ }()
	if n == 0 {
		var p *Res
		p.name = "nil"
	}
	deep(n - 1)
}

var depth int

func rethrow() {
	defer func() {
		r := recover()
		fmt.Println("got", r)
		panic(fmt.Sprint("again ", r))
	}()
	panic("one")
}
func try(f func()) (err any) {
	defer func() { err = recover() }()
	f()
	return "no panic"
}
func early(b bool) (s string) {
	defer func() { s += "!" }()
	for {
		switch {
		case b:
			return "early"
		default:
			s = "late"
			return
		}
	}
}
func args(a int, b string) int { fmt.Println("args", a, b); return a }
func big() (r struct {
	a [2]int
	b []string
}, e error) {
	defer func() { r.a[1] = 5; r.b = append(r.b, "d") }()
	r.a[0] = 1
	return r, nil
}
func replaced() (s string) {
	defer func() { s = fmt.Sprint(recover()) }()
	defer func() { panic("new") }()
	panic("old")
}
func continues() (s string) {
	defer func() { s += fmt.Sprint(" ", recover()) }()
	defer func() { s = fmt.Sprint(recover()) }()
	panic("only")
}

func main() {
	order()
	for i := range 4 {
		fmt.Println(named(i))
		fmt.Println(unnamed(i))
	}
	fmt.Println(double(4), nested())
	fmt.Println(indirect())
	fmt.Println(direct())
	method()
	fmt.Println(loop())
	fmt.Println(try(func() { deep(3) }), depth)
	fmt.Println(try(rethrow))
	fmt.Println(try(func() {}), early(true), early(false))
	zero := 0
	fmt.Println(try(func() { fmt.Println(1 / zero) }), try(func() { panic(R{}) }), try(func() { var f func(); f() }))
	fmt.Println(try(func() { var f func(); defer f(); fmt.Println("before nil") }))
	func() {
		x := 1
		defer args(args(x, "now"), "later")
		x = 2
		defer func(n int) { fmt.Println("literal", n, x) }(x)
		x = 3
	}()
	fmt.Println(big())
	fmt.Println(replaced(), continues(), recover())
	list := []int{1, 2, 3}
	fmt.Println(try(func() { list[1], list[len(list)] = 9, 9 }), list, try(func() { _ = make([]int, zero-1) }), try(func() { _ = list[zero+2 : 1] }))
	fmt.Println(try(func() { shift := -1; fmt.Println(1 << shift) }), try(func() { var e error; fmt.Println(e.Error()) }))
	defer fmt.Println("main ends")
	defer func() { fmt.Println("recovered", recover()) }()
	panic("last")
}
