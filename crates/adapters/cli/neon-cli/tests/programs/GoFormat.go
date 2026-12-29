// How `fmt` writes values, and what `recover` returns for errors of the language.
package main

import (
	"errors"
	"fmt"
)

type S string
type I int
type T struct {
	A int
	b string
}
type E struct{ T }

func (e E) Error() string { return "E!" }

type G interface{ M() }

func try(n string, f func()) {
	defer func() { r := recover(); fmt.Printf("%s: %v | %T\n", n, r, r) }()
	f()
}
func main() {
	var a any = 1
	var e error
	var g G
	var l any = []int{1}
	try("assert", func() { _ = a.(string) })
	try("assertnil", func() { a = nil; _ = a.(string) })
	try("assertiface", func() { a = 1; _ = a.(G) })
	try("assertnilif", func() { a = nil; _ = a.(G) })
	try("assertnamed", func() { e = E{}; _ = e.(*E2) })
	try("nilmethod", func() { g.M() })
	try("cmp", func() { fmt.Println(l == l) })
	try("nilpanic", func() { panic(nil) })
	try("bounds", func() { x := []int{}; _ = x[len(x)+3] })
	try("new", func() { panic(errors.New("n")) })
	try("errorf", func() { panic(fmt.Errorf("e %d", 1)) })
	try("wrap", func() { panic(fmt.Errorf("e %w", errors.New("x"))) })
	try("make", func() { n := -1; _ = make([]int, n) })
	fmt.Printf("%T %T %T %T %T %T\n", []any{1}, func(int, ...string) (int, error) { return 0, nil }, struct {
		X int
		y []T
	}{}, &a, g, [2]*E{})
	fmt.Printf("%#v %#v %#v %#v %#v %#v %#v\n", T{1, "x"}, &T{}, []any{1, "a", nil}, []byte("ab"), S("s"), I(3), []T(nil))
	fmt.Printf("%d %s %q %x %!|%z|%d|%s\n", "x", 5, 'x', "hi", 3, T{1, "b"})
	fmt.Printf("%+v|%6.2f|%-5d|%05d|%x|%X|%o|%b|%c|%U|%e|%g|%8s|%-8s|%.2s|%t|%+d|%q\n", T{1, "x"}, 3.14159, 42, -42, 255, 255, 8, 5, 'A', 0x1F600, 1234.5678, 1e21, "ab", "cd", "xyz", true, 7, "a\"b\n\u00e9\x00")
	fmt.Printf("%[2]d %[1]d %*d %.*f %v %s\n", 1, 2, 5, 3, 2, 2.0, []string{"a", "b"})
	fmt.Printf("%d %d\n", 1)
	fmt.Printf("%d\n", 1, 2, "x")
	fmt.Print("a", 1, 2, "b", "c", 3.5, "\n")
	fmt.Print(1, 2, S("x"), nil, nil, "\n")
	fmt.Println(fmt.Sprint(1, 2), fmt.Sprintln("x"), fmt.Sprintf("%v %v", nil, e))
	fmt.Printf("%#x %#o %08.3f %+.1e % d %x %X % x %#q %6d|%-6v|%06d %t\n", 255, 8, 3.14159, 12345.678, 5, "hi", []byte("hi"), "abc", "q", 42, true, -5, 1)
	fmt.Printf("%v %v %.3g %g %g %G\n", 1e6, 1e-5, 1234.5, 100000.0, 1e6, 1e-7)
	fmt.Printf("%5t|%5v|%5v|%05v|%x|%v\n", true, []int{1, 2}, "é", 7, -255, [3]bool{true})
}

type E2 struct{}

func (*E2) Error() string { return "" }
