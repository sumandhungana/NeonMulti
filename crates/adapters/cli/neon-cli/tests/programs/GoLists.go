// Arrays, which are values, and slices, which refer to them.
package main

import "fmt"

func change(a [3]int, s []int) [3]int {
	a[0] = 100
	s[0] = 200
	return a
}

func show(name string, s []int) {
	fmt.Println(name, s, len(s), cap(s), s == nil)
}

func sum(numbers ...int) (total int) {
	for _, n := range numbers {
		total += n
	}
	return
}

func matrix() [2][3]int {
	var m [2][3]int
	for i := range m {
		for j := range m[i] {
			m[i][j] = i*10 + j
		}
	}
	return m
}

func primes(limit int) []int {
	isComposite := make([]bool, limit)
	var result []int
	for i := 2; i < limit; i++ {
		if isComposite[i] {
			continue
		}
		result = append(result, i)
		for j := i * i; j < limit; j += i {
			isComposite[j] = true
		}
	}
	return result
}

func sort(s []int) {
	for i := 1; i < len(s); i++ {
		for j := i; j > 0 && s[j] < s[j-1]; j-- {
			s[j], s[j-1] = s[j-1], s[j]
		}
	}
}

func main() {
	a := [3]int{1, 2, 3}
	b := a
	b[1] = 20
	s := a[:]
	s[2] = 30
	c := change(a, s)
	fmt.Println(a, b, c, a == b, a != [3]int{200, 2, 30})
	a = b
	fmt.Println(a, s, b[0], len(a), cap(a[1:]))
	a, b = c, a
	fmt.Println(a, b, s)

	var none []int
	show("none", none)
	show("empty", []int{})
	show("literal", []int{5: 1, 2, 1: 7})
	show("made", make([]int, 2, 10))
	show("part", s[1:2])
	show("limited", s[1:2:2])
	show("rest", s[3:])
	show("nil part", none[0:0])
	t := append(s[:1], 9)
	show("s", s)
	t = append(t, 10, 11, 12)
	t[0] = -1
	show("t", t)
	show("s", s)
	show("copy", append([]int(nil), s...))
	fmt.Println(copy(t[1:], t), t, copy(t, none))
	fmt.Println(sum(), sum(1), sum(1, 2, 3), sum(t...))

	m := matrix()
	n := m
	n[1][2] = 99
	row := n[0][:]
	row[0] = 77
	fmt.Println(m, n, m == n, m == matrix(), len(m), len(m[0]))
	m[0], m[1] = m[1], m[0]
	n[1] = m[0]
	n[1][0]++
	fmt.Println(m, n, row)
	var grid [][]string
	for i := 0; i < 3; i++ {
		var line []string
		for j := 0; j <= i; j++ {
			line = append(line, "*")
		}
		grid = append(grid, line)
	}
	fmt.Println(grid, len(grid[2]), grid[1][1])
	pairs := [][2]int{{1, 2}, {3, 4}, {}}
	first := pairs[0]
	pairs[0][1] = 5
	pairs = append(pairs, first)
	copy(pairs[1:], pairs)
	pairs[1][0] = 8
	fmt.Println(pairs, first)
	for i, p := range pairs {
		p[0] = 0
		pairs[(i+1)%4][1]++
		fmt.Println(p)
	}
	array := [4]int{1, 2, 3, 4}
	for i, v := range array {
		array[3] = 10
		fmt.Println(i, v)
	}
	list := array[:]
	for i, v := range list {
		list[3] = 20
		list = nil
		fmt.Println(i, v, len(list))
		list = array[:]
	}
	fmt.Println(primes(50), [...]float32{1.5, 2}, [2]bool{true}, []uint8{1, 2}, [0]int{}, [2][]int{nil, {1}})
	numbers := []int{5, 2, 9, 1, 5, 6, -3, 8, 0, 7}
	sort(numbers)
	fmt.Println(numbers, numbers[len(numbers)-1])
	i := 1
	i, numbers[i] = 3, 50
	numbers[i] <<= 2
	numbers[i] -= numbers[1]
	var index uint8 = 2
	fmt.Println(i, numbers[:4], numbers[index], numbers[index-1:index+1])
	var last int
	for last, numbers[0] = range numbers {
	}
	fmt.Println(last, numbers[0], len([3]int{}), len([10]string{}))
	big := make([]string, 0)
	before := -1
	for range 3000 {
		big = append(big, "x")
		if cap(big) != before {
			before = cap(big)
			fmt.Println(before)
		}
	}
	fmt.Println(big[0:2], len(big))
	show("nothing", append(none, none...))
}
