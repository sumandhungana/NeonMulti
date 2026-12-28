// Several results, variables of the package, and the order in which they are initialized.
package main

import "fmt"

var total = add(first, second)

var first, second = pair()

var (
	names                = []string{"zero", "one", "two"}
	table      [3][2]int = [3][2]int{1: {3, 4}}
	counter    int
	text, flag = "text" + names[1], true
	_          = trace("blank")
	unset      [2]string
	limit      = len(table) * 2
)

var late = usesEarly()

var early = trace("early")

func usesEarly() string { return "late " + early }

func trace(s string) string {
	counter++
	fmt.Println("trace", counter, s)
	return s
}

func pair() (int, int) { return 3, 4 }

func add(a, b int) int {
	fmt.Println("add", a, b)
	return a + b
}

func divide(a, b int) (quotient, rest int, ok bool) {
	if b == 0 {
		return
	}
	quotient, rest = a/b, a%b
	ok = true
	return
}

func split(s string, at byte) (string, string, bool) {
	for i := 0; i < len(s); i++ {
		if s[i] == at {
			return s[:i], s[i+1:], true
		}
	}
	return s, "", false
}

func again(s string) (string, string, bool) { return split(s, '=') }

func both(q, r int, ok bool) string {
	if ok {
		return "ok"
	}
	return "failed"
}

func grow(list []int, more ...int) (result []int, count int) {
	result = append(list, more...)
	return result, len(result)
}

func swap(a, b [2]int) ([2]int, [2]int) { return b, a }

func fibonacci(n int) (int, int) {
	if n == 0 {
		return 0, 1
	}
	a, b := fibonacci(n - 1)
	return b, a + b
}

func minMax(numbers []float64) (low, high float64) {
	low, high = numbers[0], numbers[0]
	for _, n := range numbers[1:] {
		if n < low {
			low = n
		} else if n > high {
			high = n
		}
	}
	return
}

func main() {
	fmt.Println(total, first, second, names, table, text, flag, unset, limit, late, early)
	q, r, ok := divide(17, 5)
	fmt.Println(q, r, ok)
	q, _, ok = divide(1, 0)
	fmt.Println(q, ok, both(divide(4, 2)), both(divide(4, 0)))
	fmt.Println(divide(-7, 2))
	key, value, found := split("key=value", '=')
	fmt.Println(key, value, found)
	key, value, found = again("nothing")
	fmt.Println(key, value == "", found)
	if before, after, ok := again("a=b=c"); ok {
		fmt.Println(before, after)
	}
	list, count := grow(nil, 1, 2, 3)
	list, more := grow(list, 4)
	fmt.Println(list, count, more)
	x, y := swap([2]int{1, 2}, [2]int{3, 4})
	x[0], y[0] = 9, 8
	fmt.Println(x, y)
	fmt.Println(fibonacci(50))
	fmt.Println(minMax([]float64{2.5, -1, 7, 3}))
	table[0], table[2] = table[1], [2]int{7}
	copied := table
	table[0][0] = 100
	view := table[1:]
	view[0][1]++
	unset[1] = names[2][:2]
	names = append(names, "three")
	counter += 10
	counter++
	fmt.Println(table, copied, view, unset, names, counter)
	var e, g = pair()
	e, g = g, e
	fmt.Println(e, g)
}
