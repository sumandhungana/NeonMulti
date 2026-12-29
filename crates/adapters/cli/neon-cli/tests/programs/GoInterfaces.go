// Interfaces, type assertions and switches, errors.
package main

import (
	"errors"
	"fmt"
)

type Shape interface {
	Area() float64
	Name() string
}
type Namer interface{ Name() string }
type Scaler interface {
	Shape
	Scale(f float64)
}
type Square struct{ side float64 }
type Circle struct{ r float64 }
type Base struct{ name string }

func (b Base) Name() string       { return b.name }
func (s Square) Area() float64    { return s.side * s.side }
func (s Square) Name() string     { return "square" }
func (c *Circle) Area() float64   { return 3 * c.r * c.r }
func (c *Circle) Name() string    { return "circle" }
func (c *Circle) Scale(f float64) { c.r *= f }

type Named struct {
	Base
	Shape
}
type Num int

func (n Num) Area() float64 { return float64(n) }
func (n Num) Name() string  { return fmt.Sprintf("num%d", int(n)) }

type NotFound struct {
	Key  string
	Code int
}

func (e *NotFound) Error() string { return fmt.Sprintf("%q not found (%d)", e.Key, e.Code) }

var ErrBase = errors.New("base")

func find(key string) (int, error) {
	switch key {
	case "a":
		return 1, nil
	case "b":
		return 0, ErrBase
	}
	return 0, &NotFound{key, 404}
}
func typed() error {
	var e *NotFound
	return e
}

type Visitor func(any) string

func (v Visitor) Visit(x any) string { return v(x) }

type Stack struct{ items []any }

func (s *Stack) Push(xs ...any) *Stack { s.items = append(s.items, xs...); return s }
func describe(x any) string {
	switch v := x.(type) {
	case nil:
		return "nil"
	case int, int8:
		return fmt.Sprint("int ", v)
	case string:
		return "string " + v
	case []int:
		return fmt.Sprint("ints ", len(v), v)
	case error:
		return "error " + v.Error()
	case Shape:
		return "shape " + v.Name()
	case func() int:
		return fmt.Sprint("func ", v())
	case *int:
		*v++
		return fmt.Sprint("pointer ", *v)
	case [2]int:
		v[0] = 100
		return fmt.Sprint("array ", v)
	case struct{ X, Y int }:
		return fmt.Sprint("point ", v.X+v.Y)
	case bool, float64:
		if b, ok := v.(bool); ok {
			return fmt.Sprint("bool ", !b)
		}
		return fmt.Sprint("float ", v)
	default:
		return fmt.Sprintf("other %T", v)
	}
}

type T struct {
	v any
	e error
	n Namer
}

func main() {
	shapes := []Shape{Square{2}, &Circle{1}, Num(7), Named{Base{"named"}, Square{3}}.Shape}
	total := 0.0
	for i, s := range shapes {
		total += s.Area()
		if c, ok := s.(Scaler); ok {
			c.Scale(2)
		}
		fmt.Println(i, s.Name(), s.Area(), s)
	}
	fmt.Println(total)
	var n Namer = shapes[1]
	fmt.Println(n.Name(), n.(Shape).Area(), n == Namer(shapes[1]), n != nil)
	named := Named{Base{"outer"}, &Circle{2}}
	n = named.Base
	fmt.Println(n.Name(), named.Area(), named.Base.Name())
	area := shapes[0].Area
	shapes[0] = Square{10}
	fmt.Println(area(), shapes[0].Area())

	for _, k := range []string{"a", "b", "c"} {
		v, err := find(k)
		var nf *NotFound
		if e, ok := err.(*NotFound); ok {
			nf = e
		}
		fmt.Println(v, err, err == nil, err == ErrBase, nf != nil)
	}
	err := typed()
	fmt.Println(err == nil, err != nil)
	wrapped := fmt.Errorf("outer: %w", ErrBase)
	if u, ok := wrapped.(interface{ Unwrap() error }); ok {
		fmt.Println(wrapped, u.Unwrap() == ErrBase)
	}

	x := 1
	arr := [2]int{1, 2}
	things := []any{nil, 5, int8(6), "s", []int{1, 2}, ErrBase, Num(3), func() int { return x }, &x, arr,
		struct{ X, Y int }{3, 4}, true, 2.5, uint(3), 'a', map2{}, []any{1, "x"}}
	for _, t := range things {
		fmt.Println(describe(t))
	}
	fmt.Println(x, arr, things[9])
	var a, b any = 1, 1
	fmt.Println(a == b, a == 1, a == any(int8(1)), a != nil, a == "1", any(arr) == any([2]int{1, 2}), any(Square{1}) == any(Square{1}))
	switch a {
	case "x", 2:
		fmt.Println("wrong")
	case 1:
		fmt.Println("one")
	}
	v := Visitor(func(x any) string { return describe(x) + "!" })
	fmt.Println(v.Visit(3), v.Visit(v))
	s := (&Stack{}).Push(1, "a").Push().Push([]any{2, nil}...)
	fmt.Println(s, len(s.items), s.items[1].(string)+"b")
	fmt.Printf("%v %+v %#v\n", T{1, nil, Num(1)}, T{v: true}, T{v: "q"})
	if i, ok := a.(int); ok && i == 1 {
		fmt.Println("int", i)
	}
	str, ok := a.(string)
	fmt.Printf("%q %t\n", str, ok)
	_, isNamer := a.(Namer)
	fmt.Println(isNamer)
	p := struct {
		error
		Namer
	}{ErrBase, Num(9)}
	fmt.Println(p.Error(), p.Name())
	var e2 interface {
		error
		Name() string
	} = p
	fmt.Println(e2, e2.Name())
	pp := &shapes
	(*pp)[2] = nil
	fmt.Println(shapes[2], len(*pp))
	fmt.Print(fmt.Sprintf("%s|%v|%d", Num(2), Num(2), Num(2)), "\n")
	pr := fmt.Sprint
	fmt.Println(pr("a", 1, 2), map2{1, 2})
}

type map2 struct{ a, b int }

func (m map2) String() string { return fmt.Sprintf("<%d-%d>", m.a, m.b) }
