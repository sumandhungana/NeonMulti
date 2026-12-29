// Structures, pointers, methods and embedding.
package main

import "fmt"

type Point struct{ X, Y int }

func (p Point) Add(q Point) Point { return Point{p.X + q.X, p.Y + q.Y} }
func (p *Point) Move(dx, dy int)  { p.X += dx; p.Y += dy }
func (p Point) Length2() int      { return p.X*p.X + p.Y*p.Y }

type Rectangle struct {
	Min, Max Point
	name     string
	tags     []string
	grid     [2][2]int
}

func (r Rectangle) Area() int { return (r.Max.X - r.Min.X) * (r.Max.Y - r.Min.Y) }

type Node struct {
	value       int
	left, right *Node
}

func (n *Node) Insert(value int) *Node {
	if n == nil {
		return &Node{value: value}
	}
	if value < n.value {
		n.left = n.left.Insert(value)
	} else {
		n.right = n.right.Insert(value)
	}
	return n
}

func (n *Node) Sum() int {
	if n == nil {
		return 0
	}
	return n.left.Sum() + n.value + n.right.Sum()
}

type Color uint8

const (
	Red Color = iota + 1
	Green
)

func (c Color) String() string {
	switch c {
	case Red:
		return "red"
	case Green:
		return "green"
	}
	return "color " + string(rune('0'+c))
}

type Celsius float64
type Names []string

func (n Names) Len() int       { return len(n) }
func (n *Names) Push(s string) { *n = append(*n, s) }

type Animal struct{ Name string }

func (a Animal) Speak() string    { return a.Name + " speaks" }
func (a *Animal) Rename(n string) { a.Name = n }

type Dog struct {
	Animal
	*Point
	Age int
}

type Puppy struct {
	Dog
	Age int
}

type Empty struct{}
type Pair struct {
	a, b any2
	_    int
}
type any2 = struct{ x int }

var origin Point
var corner = Rectangle{Max: Point{3, 4}, name: "corner"}
var counter int
var shared = &counter

func swap(a, b *int)      { *a, *b = *b, *a }
func change(p Point) Point { p.X = 100; return p }
func split(p Point) (Point, *Point, string) {
	return Point{p.Y, p.X}, &p, "split"
}
func grow(r Rectangle) Rectangle {
	r.grid[1][1]++
	r.tags = append(r.tags, "grown")
	r.Min.X--
	return r
}

type Stack struct{ items []int }

func (s *Stack) Push(i int) { s.items = append(s.items, i) }
func (s *Stack) Pop() (last int, ok bool) {
	if len(s.items) == 0 {
		return
	}
	last = s.items[len(s.items)-1]
	s.items = s.items[:len(s.items)-1]
	return last, true
}

func values() {
	p := Point{1, 2}
	q := p
	q.X = 5
	fmt.Println(p, q, p.Add(q), p == q, p != Point{1, 2}, q.Length2())
	p.Move(10, 20)
	(&p).Move(1, 1)
	fmt.Println(p, change(p), p)
	a, b, c := split(p)
	b.X++
	fmt.Println(a, *b, b, c)
	var zero Rectangle
	fmt.Println(zero, corner, corner.Area())
	corner.grid[0][1] = 7
	copied := corner
	copied.grid[0][1]++
	copied.Max.Move(1, 1)
	grown := grow(copied)
	fmt.Println(corner.grid, copied.grid, copied.Max, corner.Max, grown, copied)
	corner = grown
	copied.name = "copied"
	fmt.Println(corner.name, corner.grid, copied.name)
	origin.Move(1, 1)
	fmt.Println(origin, origin == Point{1, 1})
	anonymous := struct {
		a int
		b string
	}{1, "b"}
	anonymous.a++
	fmt.Println(anonymous, Empty{}, &Empty{}, []Empty{{}, {}}, Pair{a: any2{1}}, Pair{a: any2{1}} == Pair{b: any2{0}, a: any2{1}})
}

func pointers() {
	x, y := 1, 2
	swap(&x, &y)
	px := &x
	*px += 10
	*px++
	ppx := &px
	**ppx *= 2
	fmt.Println(x, y, *px, px == &x, px != &y, px == nil)
	*shared = 5
	counter++
	fmt.Println(counter, *shared, shared == &counter)
	s := []int{1, 2, 3}
	e := &s[1]
	*e = 20
	s = append(s, 4)
	*e = 30
	fmt.Println(s, *e, &s[0] == &s[0], &s[0] == &s[1])
	r := Rectangle{name: "r"}
	n, g, m := &r.name, &r.grid[1], &r.Max
	*n += "!"
	g[0] = 9
	(*g)[1] = 8
	m.X = 4
	fmt.Println(r, *n, *g, len(g), *m, m, g, n == &r.name)
	for i, v := range g {
		g[i] = v * 2
	}
	fmt.Println(g[:], r.grid)
	t := new(string)
	*t += "text"
	u := new(Point)
	u.Y = 3
	w := new(42)
	*w++
	fmt.Println(*t, *u, u, *w, new([2]int), &[]int{1}, &[]Point{{1, 2}})
	var none *Point
	var nothing *int
	fmt.Println(none, nothing, none == nil, []*int{nil})
}

func lists() {
	points := []Point{{1, 2}, {3, 4}}
	points[0].X = 9
	points[1].Move(1, 1)
	first := &points[0]
	points = append(points, Point{5, 6}, Point{})
	first.Y = 99
	for i, p := range points {
		p.X = -1
		points[i].Y += p.X
	}
	fmt.Println(points, *first, len(points))
	copy(points[1:], points)
	fmt.Println(points)
	pointers := []*Point{{1, 1}, &points[0]}
	pointers[1].X = 1000
	for _, p := range pointers {
		p.Move(1, 0)
	}
	fmt.Println(points[0], *pointers[0], len(pointers))
	arrays := [3]Point{1: {1, 1}}
	other := arrays
	other[1].X, arrays[0].Y = 5, arrays[1].X
	fmt.Println(arrays, other, arrays == other, arrays == [3]Point{{0, 1}, {1, 1}})
	made := make([]Rectangle, 2)
	made[1].grid[0][0] = 1
	made[0] = made[1]
	made[0].grid[0][0]++
	made[1].tags = append(made[1].tags, "a")
	fmt.Println(made)
	var stack Stack
	for i := range 4 {
		stack.Push(i * i)
	}
	last, ok := stack.Pop()
	fmt.Println(last, ok, stack, cap(stack.items))
	points[0], points[1] = points[1], points[0]
	fmt.Println(points[:2])
}

func methods() {
	var root *Node
	for _, v := range []int{5, 2, 8, 1, 9, 3} {
		root = root.Insert(v)
	}
	fmt.Println(root.Sum(), root.left.right.value, root.right.left == nil)
	fmt.Println(Red, Green, Color(7), []Color{Red, 3}, struct{ C Color }{Green}, struct{ c Color }{Green}, Red+1 == Green)
	c := Celsius(36.6)
	c += 0.4
	fmt.Println(c, float64(c)*2, c > 36, -c)
	var names Names
	names.Push("a")
	names.Push("b")
	names = append(names, "c")
	fmt.Println(names, names.Len(), names[1:], Names{"x"}.Len(), len(names))
	dog := Dog{Animal{"Rex"}, &Point{1, 2}, 3}
	dog.Rename("Max")
	dog.Move(1, 1)
	dog.X *= 10
	fmt.Println(dog.Speak(), dog.Name, dog.Animal, dog.X, dog.Point.Y, *dog.Point, dog.Length2())
	puppy := Puppy{dog, 1}
	puppy.Rename("Bo")
	puppy.Dog.Age++
	fmt.Println(puppy.Speak(), puppy.Age, puppy.Dog.Age, dog.Age, dog.Name, puppy.Y)
	type local struct {
		next *local
		n    int
	}
	l := &local{n: 1}
	l.next = &local{l, 2}
	fmt.Println(l.next.next.n, l.next.n, l == l.next.next)
	type Meters int
	fmt.Println(Meters(3)*2, Point(struct{ X, Y int }{1, 2}), (*Point)(&struct{ X, Y int }{3, 4}))
	switch p := (Point{1, 2}); p {
	case Point{2, 1}:
		fmt.Println("no")
	case Point{1, 2}:
		fmt.Println("yes")
	}
	if p := (Point{1, 1}); p == (Point{1, 1}) {
		fmt.Println(p.Add(Point{Y: 1}).Add(p).X)
	}
}

func main() {
	values()
	pointers()
	lists()
	methods()
}
