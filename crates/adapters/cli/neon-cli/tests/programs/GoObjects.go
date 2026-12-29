// Structures that contain arrays, slices, functions and pointers to themselves.
package main

import "fmt"

func trace(s string, v int) int { fmt.Println(s, v); return v }

type In struct {
	A  [2]int
	S  []string
	F  func() int
	P  *In
	T  struct{ U, V float64 }
	_  int
	b  bool
	r  rune
	by [3]byte
}
type Out struct {
	In
	Arr [2]In
	N   int8
}

func (i *In) Set(n int)     { i.A[1] = n }
func (i In) Value() int     { i.A[0] = 99; return i.A[1] }
func (o *Out) Self() *Out   { return o }
func make2() (Out, error2)  { var o Out; o.N = 3; o.Arr[1].T.V = 2.5; return o, "e" }

type error2 string

func (e error2) Error() string { return "error: " + string(e) }

type Matrix [2][2]float64

func (m Matrix) Mul(o Matrix) (r Matrix) {
	for i := range 2 {
		for j := range 2 {
			for k := range 2 {
				r[i][j] += m[i][k] * o[k][j]
			}
		}
	}
	return
}
func (m *Matrix) Scale(f float64) {
	for i := range m {
		for j := range m[i] {
			m[i][j] *= f
		}
	}
}

type List struct {
	head *item
	size int
}
type item struct {
	v    string
	next *item
}

func (l *List) Add(v string) *List { l.head = &item{v, l.head}; l.size++; return l }
func (l List) Each(f func(string)) {
	for i := l.head; i != nil; i = i.next {
		f(i.v)
	}
}

type Tree [0]int
type Bits uint8

func (b *Bits) Flip(n uint) { *b ^= 1 << n }
func (b Bits) Has(n uint) bool { return b>>n&1 == 1 }

type Grid struct{ cells [][]Cell }
type Cell struct {
	on    bool
	count int
}

func (g *Grid) At(x, y int) *Cell { return &g.cells[y][x] }

var global struct {
	a, b int
	c    [2]struct{ d string }
}
var garr [3]int
var gfunc = global2
var gs = "text"

func global2() (int, string) { return 1, gs }

func variadic(ps ...*int) (sum int) {
	for _, p := range ps {
		sum += *p
		*p = 0
	}
	return
}
func deep(n int) (r struct{ a, b [3]int }) {
	r.a[n%3] = n
	if n > 0 {
		q := deep(n - 1)
		for i, v := range q.a {
			r.b[i] += v
		}
	}
	return
}

func main() {
	o, e := make2()
	fmt.Println(o.N, o.Arr[1].T, e, o.b, o.by, o.r, string(e))
	o.Set(5)
	o.Arr[0].Set(6)
	o.Self().Self().In.S = append(o.S, "s")
	copy1 := o
	copy1.Set(7)
	copy1.Arr[0].Set(8)
	copy1.Arr[1] = copy1.Arr[0]
	copy1.Arr[1].A[0] = 1
	fmt.Println(o.Value(), o.A, o.Arr[0].A, copy1.Value(), copy1.A, copy1.Arr[0].A, copy1.Arr[1].A, copy1.S)
	o.P = &o.Arr[1]
	o.P.A[0] = 42
	o.P.P = o.P
	fmt.Println(o.Arr[1].A, o.P.P.P.A[0], o.P == &o.Arr[1], o.P == &o.Arr[0], o.F == nil)
	o.F = func() int { return o.A[1] }
	o.A[1] = 77
	fmt.Println(o.F(), copy1.F == nil)

	m := Matrix{{1, 2}, {3, 4}}
	m2 := m.Mul(m)
	m2.Scale(.5)
	scale := m2.Scale
	scale(2)
	fmt.Println(m, m2, m == Matrix{{1, 2}, {3, 4}})

	var l List
	l.Add("a").Add("b").Add("c")
	all := ""
	l.Each(func(s string) { all += s })
	fmt.Println(all, l.size)

	var b Bits
	b.Flip(3)
	bs := []Bits{b, 0}
	bs[1].Flip(0)
	pb := &bs[1]
	pb.Flip(1)
	fmt.Println(b, bs, b.Has(3), pb.Has(1), Tree{})

	g := Grid{make([][]Cell, 2)}
	for y := range g.cells {
		g.cells[y] = make([]Cell, 3)
	}
	g.At(1, 1).on = true
	g.At(1, 1).count += 2
	c := *g.At(1, 1)
	c.count++
	fmt.Println(g, c)

	global.a, global.b = 1, 2
	global.a, global.b = global.b, global.a
	global.c[1].d = "x"
	pg := &global
	pg.c[0] = pg.c[1]
	pc := &global.c[1].d
	*pc += "y"
	pa := &garr
	pa[2] = 5
	pe := &garr[2]
	*pe++
	sl := garr[1:]
	sl[0]--
	n, s := gfunc()
	ps := &gs
	*ps = "new"
	_, t := gfunc()
	fmt.Println(global, garr, n, s, t, *ps)

	x, y := 1, 2
	px := &x
	fmt.Println(variadic(px, &y, px), x, y)
	fmt.Println(deep(4))
	x, y = y+5, x+6
	x, *px = 10, 20
	fmt.Println(x, y)
	ar := []int{0, 1, 2}
	i := 0
	i, ar[i] = 2, 9
	fmt.Println(i, ar)
	st := struct{ v []int }{ar}
	st.v[1], st.v = 8, nil
	fmt.Println(ar, st)

	fs := map2()
	for _, f := range fs {
		f()
	}
	fmt.Println(fs[0] != nil)
	var iface func(Out) Out = func(o Out) Out { o.A[0]++; return o }
	fmt.Println(iface(iface(o)).A, o.A)
	arr := [2]Cell{{true, 1}, {}}
	for i, c := range arr {
		arr[1].count = 5
		c.count += i
		fmt.Println(i, c)
	}
	parr := &arr
	for i, c := range parr {
		parr[1].count = 50
		fmt.Println(i, c, len(parr), cap(parr))
	}
	for i := range (*[4]int)(nil) {
		fmt.Println(i)
	}
	type E struct{}
	es := make([]E, 3, 10)
	es = append(es, E{})
	fmt.Println(es, len(es), E{} == E{}, [2]E{} == [2]E{})
	big := []In{}
	for i := range 20 {
		big = append(big, In{A: [2]int{i, i * 2}})
		if i%5 == 0 {
			fmt.Println(len(big), cap(big))
		}
	}
	big[3].Set(1000)
	big2 := append(big[:3], big[10:12]...)
	fmt.Println(big[3].A, big2[4].A, big[4].A, len(big2))
	cells := []Cell{{true, 1}, {false, 2}, {true, 3}}
	first := &cells[0]
	copy(cells, cells[1:])
	fmt.Println(cells, *first)
	copy(cells[1:], cells)
	fmt.Println(cells, *first)
	for i := 0; i < 5; i++ {
		var ptrs []*Cell
		ptrs = append(ptrs, &Cell{count: i})
		if i == 4 {
			fmt.Println(*ptrs[0], *new(Cell), cap(append([]Out(nil), o)))
		}
	}
	var np *Out
	defer2(func() { fmt.Println("last") })
	fmt.Println(np == nil)
}

func map2() (fs []func()) {
	for i := 0; i < 3; i++ {
		if i == 1 {
			continue
		}
		fs = append(fs, func() { fmt.Println("f", i) })
	}
	return
}
func defer2(f func()) { f() }
