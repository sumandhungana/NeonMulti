// Generic functions and types.
package main

import (
	"errors"
	"fmt"
)

type Number interface {
	~int | ~int8 | ~int64 | ~float64
}
type Ordered interface {
	Number | ~string | ~uint8
}
type Stringer interface{ String() string }

func Map[T, U any](s []T, f func(T) U) []U {
	r := make([]U, 0, len(s))
	for _, v := range s {
		r = append(r, f(v))
	}
	return r
}
func Filter[S ~[]E, E any](s S, keep func(E) bool) S {
	var r S
	for _, v := range s {
		if keep(v) {
			r = append(r, v)
		}
	}
	return r
}
func Reduce[T, A any](s []T, start A, f func(A, T) A) A {
	for _, v := range s {
		start = f(start, v)
	}
	return start
}
func Sum[T Number](xs ...T) (total T) {
	for _, x := range xs {
		total += x
	}
	return
}
func Max[T Ordered](a T, rest ...T) T {
	for _, b := range rest {
		if b > a {
			a = b
		}
	}
	return a
}
func Keys[M ~map[K]V, K comparable, V any](m M) int {
	n := 0
	for range m {
		n++
	}
	return n
}
func Index[T comparable](s []T, x T) int {
	for i, v := range s {
		if v == x {
			return i
		}
	}
	return -1
}
func Sort[T Ordered](s []T) {
	for i := range s {
		for j := i; j > 0 && s[j] < s[j-1]; j-- {
			s[j], s[j-1] = s[j-1], s[j]
		}
	}
}
func Ptr[T any](v T) *T { return &v }
func Zero[T any]() T    { var z T; return z }
func Join[T Stringer](xs []T) (s string) {
	for _, x := range xs {
		s += x.String() + ";"
	}
	return
}
func Convert[To, From Number](f From) To { return To(f) }
func Kind[T any](x T) string {
	switch any(x).(type) {
	case int:
		return "int"
	case string:
		return "string"
	case []T:
		return "list"
	}
	return fmt.Sprintf("%T", x)
}

type Pair[K comparable, V any] struct {
	Key K
	Val V
}

func (p Pair[K, V]) String() string                     { return fmt.Sprintf("%v=>%v", p.Key, p.Val) }
func (p *Pair[K, V]) Set(v V)                           { p.Val = v }
func MakePair[K comparable, V any](k K, v V) Pair[K, V] { return Pair[K, V]{k, v} }

type List[T any] struct {
	head *node[T]
	size int
}
type node[T any] struct {
	value T
	next  *node[T]
}

func (l *List[T]) Push(v T) *List[T] {
	l.head = &node[T]{v, l.head}
	l.size++
	return l
}
func (l *List[T]) Each(f func(int, T)) {
	i := 0
	for n := l.head; n != nil; n = n.next {
		f(i, n.value)
		i++
	}
}
func (l List[X]) All() (all []X) {
	l.Each(func(_ int, v X) { all = append(all, v) })
	return
}

type Set[T comparable] map[T]struct{}

func NewSet[T comparable](xs ...T) Set[T] {
	s := Set[T]{}
	for _, x := range xs {
		s[x] = struct{}{}
	}
	return s
}
func (s Set[T]) Has(x T) bool { _, ok := s[x]; return ok }

type Tree[K Ordered, V any] struct {
	root *branch[K, V]
}
type branch[K Ordered, V any] struct {
	Pair[K, V]
	left, right *branch[K, V]
}

// Pair here needs a comparable key, which all ordered types are.
func (t *Tree[K, V]) Put(k K, v V) {
	at := &t.root
	for *at != nil {
		switch {
		case k < (*at).Key:
			at = &(*at).left
		case k > (*at).Key:
			at = &(*at).right
		default:
			(*at).Val = v
			return
		}
	}
	*at = &branch[K, V]{Pair: Pair[K, V]{k, v}}
}
func (t *Tree[K, V]) Walk(f func(K, V)) { walk(t.root, f) }
func walk[K Ordered, V any](b *branch[K, V], f func(K, V)) {
	if b != nil {
		walk(b.left, f)
		f(b.Key, b.Val)
		walk(b.right, f)
	}
}

type Cache[K comparable, V any] struct {
	data map[K]V
	load func(K) (V, error)
	hits int
}

func NewCache[K comparable, V any](load func(K) (V, error)) *Cache[K, V] {
	return &Cache[K, V]{data: make(map[K]V), load: load}
}
func (c *Cache[K, V]) Get(k K) (V, error) {
	if v, ok := c.data[k]; ok {
		c.hits++
		return v, nil
	}
	v, err := c.load(k)
	if err != nil {
		var zero V
		return zero, fmt.Errorf("load %v: %w", k, err)
	}
	c.data[k] = v
	return v, nil
}

type ID int
type IDs []ID

func (i ID) String() string { return fmt.Sprintf("#%d", int(i)) }

type Container[T any] interface {
	Push(T) *List[T]
	All() []T
}
type Func[A, B any] func(A) B

func (f Func[A, B]) Twice(a A, back func(B) A) B { return f(back(f(a))) }

type Matrix[T Number] [2][2]T

func (m Matrix[T]) Trace() T { return m[0][0] + m[1][1] }
func apply[T any, P interface {
	*T
	Set(int)
}](n int) T {
	var t T
	P(&t).Set(n)
	return t
}

type counter struct{ n int }

func (c *counter) Set(n int) { c.n = n }

var numbers = Map([]int{1, 2}, func(i int) string { return fmt.Sprint(i * 10) })
var box = List[string]{}

func main() {
	xs := []int{3, 1, 2}
	fmt.Println(Map(xs, func(i int) float64 { return float64(i) / 2 }), numbers)
	fmt.Println(Filter(IDs{1, 2, 3, 4}, func(i ID) bool { return i%2 == 0 }), Reduce(xs, "", func(s string, i int) string { return s + fmt.Sprint(i) }))
	fmt.Println(Sum(1, 2, 3), Sum(1.5, 2), Sum[ID](1, 2), Sum[int8](), Max("b", "c", "a"), Max(2, 7.5), Max[uint8](200, 100))
	fmt.Println(Keys(map[string]int{"a": 1}), Index([]string{"x", "y"}, "y"), Index(xs, 9))
	Sort(xs)
	names := []string{"q", "b"}
	Sort(names)
	fmt.Println(xs, names, *Ptr(5), *Ptr("s"), Zero[int](), Zero[*int]() == nil, Zero[Pair[int, string]]())
	fmt.Println(Join([]ID{1, 2}), Join([]Pair[string, int]{{"a", 1}}), Convert[int](3.9), Convert[float64](ID(2)))
	fmt.Println(Kind(1), Kind("s"), Kind([]int{}), Kind(MakePair(1, "x")), Kind(ID(1)))
	p := MakePair("k", []int{1})
	p.Set(append(p.Val, 2))
	fmt.Println(p, p.Key, p.Val, Pair[ID, *int]{Key: 3})
	var l List[string]
	l.Push("a").Push("b")
	box.Push("z")
	var c Container[string] = &l
	c.Push("c")
	fmt.Println(c.All(), l.size, box.All())
	l.Each(func(i int, s string) { fmt.Print(i, s, " ") })
	fmt.Println()
	s := NewSet(1, 2, 2)
	fmt.Println(s.Has(2), s.Has(3), len(s), s)
	var t Tree[string, int]
	for i, w := range []string{"m", "c", "x", "c", "a"} {
		t.Put(w, i)
	}
	t.Walk(func(k string, v int) { fmt.Print(k, "=", v, " ") })
	fmt.Println()
	cache := NewCache(func(k string) (int, error) {
		if k == "" {
			return 0, errors.New("empty")
		}
		return len(k), nil
	})
	cache.Get("abc")
	fmt.Println(cache.Get("abc"))
	fmt.Println(cache.Get(""))
	fmt.Println(cache.hits, len(cache.data))
	f := Func[int, string](func(i int) string { return fmt.Sprint(i, "!") })
	fmt.Println(f.Twice(4, func(s string) int { return len(s) }))
	fmt.Println(Matrix[float64]{{1, 2}, {3, 4.5}}.Trace(), apply[counter](7))
	sum := Sum[float64]
	fmt.Println(sum(1, 2), Pair[string, List[int]].String(Pair[string, List[int]]{Key: "q"}))
	fmt.Printf("%T %T %T %T %v %+v\n", p, l, s, t, p, Pair[int, bool]{1, true})
}
