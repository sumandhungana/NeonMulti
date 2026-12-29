// Maps with all kinds of keys.
package main

import "fmt"

type Point struct{ X, Y int }
type Key struct {
	name string
	at   [2]Point
	any  any
}
type Ages map[string]int
type Graph map[string][]string

func (a Ages) Oldest() (name string, age int) {
	for n, v := range a {
		if v > age || v == age && n < name {
			name, age = n, v
		}
	}
	return
}
func try(f func()) {
	defer func() { fmt.Println("recovered:", recover()) }()
	f()
}
func words(s string) map[string]int {
	m := map[string]int{}
	w := ""
	for _, r := range s + " " {
		if r == ' ' {
			if w != "" {
				m[w]++
			}
			w = ""
			continue
		}
		w += string(r)
	}
	return m
}

var global = map[string]func(int) int{"double": func(i int) int { return i * 2 }, "inc": func(i int) int { return i + 1 }}

func main() {
	m := map[string]int{"one": 1, "two": 2, "three": 3}
	m["four"] = 4
	m["one"] += 10
	m["new"]++
	delete(m, "two")
	delete(m, "absent")
	v, ok := m["two"]
	w, ok2 := m["one"]
	fmt.Println(m, len(m), v, ok, w, ok2, m["absent"])
	if _, found := m["three"]; found {
		fmt.Println("found")
	}
	fmt.Println(words("a b a c b a"))
	ages := Ages{"ann": 30, "bob": 41, "cid": 41}
	fmt.Println(ages.Oldest())
	sum, count := 0, 0
	big := make(map[int]int, 10)
	for i := range 5000 {
		big[i*7] = i
	}
	for i := 0; i < 5000; i += 2 {
		delete(big, i*7)
	}
	for k, v := range big {
		sum += k - v*7 + v
		count++
	}
	fmt.Println(len(big), sum, count, big[7], big[14])
	for i := range 5000 {
		big[i]--
	}
	fmt.Println(len(big), big[7], big[8])

	points := map[Point]string{{1, 2}: "a", {3, 4}: "b"}
	points[Point{1, 2}] += "!"
	fmt.Println(points, points[Point{3, 4}], points[Point{9, 9}] == "")
	keys := map[Key]int{{"k", [2]Point{{1, 1}}, 1}: 1, {"k", [2]Point{{1, 1}}, "1"}: 2}
	keys[Key{"k", [2]Point{{1, 1}, {0, 0}}, 1}]++
	fmt.Println(len(keys), keys[Key{"k", [2]Point{{1, 1}}, 1}], keys[Key{"k", [2]Point{{1, 1}}, "1"}])
	x, y := 1, 1
	ptrs := map[*int]string{&x: "x", &y: "y"}
	s := []int{1, 2, 3}
	ptrs[&s[1]] = "element"
	fmt.Println(ptrs[&x], ptrs[&y], ptrs[&s[1]], ptrs[&s[0]] == "", len(ptrs))
	pp := map[*Point]int{}
	p := &Point{}
	pp[p]++
	pp[&Point{}]++
	pp[p]++
	fmt.Println(len(pp), pp[p])
	anys := map[any]any{1: "int", "1": "string", 1.0: "float", int8(1): "int8", nil: "nil", true: 1, Point{1, 2}: Point{2, 1}, [1]string{"q"}: nil}
	fmt.Println(anys[1], anys["1"], anys[1.0], anys[int8(1)], anys[nil], anys[true], anys[Point{1, 2}], anys[int16(1)], len(anys))
	floats := map[float64]string{0.5: "half", -1: "minus", 1e100: "big", 0: "zero"}
	negative := 0.0
	negative *= -1
	fmt.Println(floats, floats[negative])
	bools := map[bool][]int{true: {1}, false: {0}}
	bools[true] = append(bools[true], 2)
	bools[false][0] = 9
	fmt.Println(bools, map[rune]bool{'b': true, 'a': false}, map[uint8]int{200: 1, 3: 2})

	g := Graph{}
	g["a"] = append(g["a"], "b", "c")
	g["b"] = append(g["b"], "c")
	nested := map[string]map[string]int{"x": {"y": 1}}
	nested["x"]["z"] = 2
	if nested["w"] == nil {
		nested["w"] = make(map[string]int)
	}
	nested["w"]["v"]++
	fmt.Println(g, nested, len(nested["none"]), nested["none"]["none"])
	structs := map[string]Point{"p": {1, 2}}
	q := structs["p"]
	q.X = 100
	fmt.Println(structs["p"].X, q.X, structs["none"])
	pointers := map[string]*Point{"p": {1, 2}}
	pointers["p"].X++
	fmt.Println(*pointers["p"], pointers["none"] == nil)
	arrays := map[string][3]int{"a": {1, 2, 3}}
	a := arrays["a"]
	a[0] = 9
	fmt.Println(arrays, a, arrays["a"][1])
	fmt.Println(global["double"](4), global["inc"](4), global["none"] == nil)

	var none map[string]int
	fmt.Println(none == nil, len(none), none["a"], none)
	for range none {
		fmt.Println("never")
	}
	delete(none, "a")
	try(func() { none["a"] = 1 })
	try(func() { anys[[]int{1}] = 1 })
	try(func() { _ = anys[map[string]int{}] })
	try(func() { var k map[any]int; _ = k[[]int{}] })
	alias := m
	alias["alias"] = 1
	fmt.Println(m["alias"], len(m))
	clear(m)
	m["after"] = 1
	fmt.Println(m, alias, len(alias))
	clear(s)
	fmt.Println(s)

	// Changes while the map is read.
	seen := 0
	change := map[int]bool{}
	for i := range 100 {
		change[i] = true
	}
	for k := range change {
		delete(change, k)
		delete(change, k+1)
		change[k+1000] = true
		seen++
		if seen > 1000 {
			break
		}
	}
	low := 0
	for k := range change {
		if k < 100 {
			low++
		}
	}
	fmt.Println(low)
	total := 0
	for k := range map[string]int{"only": 1} {
		func() { total += len(k) }()
	}
	var last int
	for _, last = range map[int]int{1: 5} {
	}
	fmt.Println(total, last)
	fmt.Printf("%v %+v %#v %d %T\n", ages, structs, ages, map[string]int{"n": 7}, nested)
	fmt.Printf("%#v %v %v\n", none, map[string]any{"b": nil, "a": []int{1}}, &map[int]int{1: 2})
	order := map[int]int{}
	for i := range 50 {
		order[i] = i
	}
	differs := false
	first := -1
	for range 50 {
		for k := range order {
			if first >= 0 && k != first {
				differs = true
			}
			first = k
			break
		}
	}
	fmt.Println(differs)
}
