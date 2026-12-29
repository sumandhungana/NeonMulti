// Goroutines, without channels. The output does not depend on the order in which they run.
package main

import (
	"errors"
	"fmt"
	"runtime"
	"time"
)

type counter struct {
	name  string
	steps int
}

func (c *counter) add(n int)       { c.steps += n }
func (c counter) report(done *int) { fmt.Println(c.name, c.steps); *done++ }
func (c *counter) String() string  { return "<" + c.name + ">" }

type tree struct {
	left, right *tree
	value       int
}

func grow(depth, value int) *tree {
	if depth == 0 {
		return &tree{value: value}
	}
	return &tree{grow(depth-1, value*2), grow(depth-1, value*2+1), value}
}

func (t *tree) sum() int {
	if t == nil {
		return 0
	}
	return t.left.sum() + t.right.sum() + t.value
}

// Waits until a variable has a value, and lets others continue.
func waitFor(what *int, value int) {
	for *what < value {
		runtime.Gosched()
	}
}

func fill[T any](list []T, i int, make func(int) T, done *int) {
	list[i] = make(i)
	*done++
}

func recursion(n int) int {
	if n%100 == 0 {
		runtime.Gosched()
	}
	if n == 0 {
		return 0
	}
	return recursion(n-1) + 1
}

type task interface{ add(n int) }

func many() {
	const count = 10000
	results := make([]int, count)
	done := 0
	for i := range count {
		go func() {
			runtime.Gosched()
			results[i] = i * i
			done++
		}()
	}
	fmt.Println("started", len(results))
	waitFor(&done, count)
	sum := 0
	for _, result := range results {
		sum += result
	}
	fmt.Println(done, sum)
}

func arguments() {
	done := 0
	c := &counter{"first", 1}
	// The receiver and the arguments are evaluated right away.
	go c.report(&done)
	c.name = "second"
	c.add(5)
	waitFor(&done, 1)
	go c.report(&done)
	waitFor(&done, 2)
	var t task = c
	go t.add(100)
	f := c.add
	go f(1000)
	for c.steps != 1106 {
		runtime.Gosched()
	}
	fmt.Println(c, c.steps)
	words := make([]string, 3)
	for i := range words {
		go fill(words, i, func(i int) string { return fmt.Sprint("word ", i) }, &done)
	}
	waitFor(&done, 5)
	fmt.Printf("%q\n", words)
}

func memory() {
	done := 0
	sums := map[int]int{}
	for i := range 20 {
		go func() {
			t := grow(8, i)
			for range 5 {
				grow(5, i)
				runtime.Gosched()
			}
			sums[i] = t.sum()
			done++
		}()
	}
	waitFor(&done, 20)
	fmt.Println(sums)
}

func panics() {
	done := 0
	try := func(i int) {
		defer func() {
			runtime.Gosched()
			r := recover()
			done++
			waitFor(&done, 3)
			fmt.Print("")
			if i == 1 {
				fmt.Println("recovered:", r)
			}
			done++
		}()
		for range i {
			runtime.Gosched()
		}
		if i == 1 {
			var none []int
			_ = none[i]
		}
		panic(errors.New("problem"))
	}
	for i := range 3 {
		go try(i)
	}
	waitFor(&done, 6)
	go recover()
	fmt.Println("still here")
}

func sleeping() {
	text := ""
	for i := range 4 {
		go func() {
			time.Sleep(time.Duration(4-i) * 30 * time.Millisecond)
			text += fmt.Sprint(i, " ")
		}()
	}
	time.Sleep(200 * time.Millisecond)
	fmt.Println(text)
	time.Sleep(-1)
}

// Loops let others continue, even if they do nothing else.
func busy() {
	isDone := false
	go func() { isDone = true }()
	rounds := 0
	for !isDone {
		rounds++
	}
	fmt.Println(isDone, rounds > 0)
}

type limits struct {
	time.Duration
	most *time.Duration
}

func durations() {
	const step = 1500 * time.Millisecond
	list := []time.Duration{
		0, 1, -1, 999, 1000, 1001, 1500 * time.Microsecond, time.Second, step, time.Minute,
		61 * time.Second, time.Hour, 25*time.Hour + 61*time.Second + 5, 1<<63 - 1, -1 << 63,
	}
	for _, d := range list {
		fmt.Println(d, int64(d), d.Seconds(), d.Minutes(), d.Hours(), d.Milliseconds(), d.Microseconds())
		fmt.Println(d.Round(time.Second), d.Truncate(time.Minute), d.Round(7), d.Round(0), d.Abs())
	}
	l := limits{Duration: step, most: &list[7]}
	fmt.Printf("%v %d %T %s %v\n", step, step, step, l.String(), *l.most)
	fmt.Println(step.Nanoseconds(), map[time.Duration]string{time.Hour: "long", 1: "short"})
}

func main() {
	many()
	arguments()
	memory()
	panics()
	sleeping()
	busy()
	durations()
	done := 0
	go func() { fmt.Println(recursion(3000)); done++ }()
	waitFor(&done, 1)
	go func() {
		for {
		}
	}()
	go func() { select {} }()
	defer fmt.Println("the others are cut off")
}
