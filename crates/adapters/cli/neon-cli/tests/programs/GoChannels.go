// Channels and `select`. The output does not depend on the order in which goroutines run.
package main

import (
	"errors"
	"fmt"
	"runtime"
	"time"
)

type job struct {
	id    int
	words []string
	reply chan<- result
}

type result struct {
	id   int
	text string
	err  error
}

type stage func(<-chan int) <-chan int

type link chan link

func count(n int) <-chan int {
	c := make(chan int)
	go func() {
		defer close(c)
		for i := range n {
			c <- i
		}
	}()
	return c
}

func each(f func(int) int, size int) stage {
	return func(in <-chan int) <-chan int {
		out := make(chan int, size)
		go func() {
			for v := range in {
				out <- f(v)
			}
			close(out)
		}()
		return out
	}
}

func pipelines() {
	numbers := count(1000)
	for i, s := range []stage{
		each(func(i int) int { return i * i }, 0),
		each(func(i int) int { return i + 1 }, 1),
		each(func(i int) int { return i % 7 }, 100),
	} {
		numbers = s(numbers)
		_ = i
	}
	sums := [7]int{}
	for v := range numbers {
		sums[v]++
	}
	fmt.Println(sums)
}

// Each prime number gets a goroutine, which removes its multiples.
func primes(n int) []int {
	var found []int
	numbers := make(chan int)
	go func() {
		for i := 2; ; i++ {
			numbers <- i
		}
	}()
	for range n {
		prime := <-numbers
		found = append(found, prime)
		rest := make(chan int)
		go func(in <-chan int, out chan<- int) {
			for {
				if i := <-in; i%prime != 0 {
					out <- i
				}
			}
		}(numbers, rest)
		numbers = rest
	}
	return found
}

func workers() {
	jobs := make(chan job, 3)
	replies := make(chan result)
	done := make(chan struct{})
	for range 4 {
		go func() {
			for j := range jobs {
				text := ""
				for _, word := range j.words {
					text += word
					runtime.Gosched()
				}
				r := result{id: j.id, text: text}
				if text == "" {
					r.err = errors.New("nothing to do")
				}
				j.reply <- r
			}
			done <- struct{}{}
		}()
	}
	go func() {
		for i := range 20 {
			var words []string
			for w := range i % 4 {
				words = append(words, fmt.Sprint(i, "-", w, ";"))
			}
			jobs <- job{i, words, replies}
		}
		close(jobs)
	}()
	results := map[int]result{}
	for running := 4; running > 0; {
		select {
		case r := <-replies:
			results[r.id] = r
		case <-done:
			running--
		}
	}
	for i := range 20 {
		fmt.Print(results[i].text, " ", results[i].err, " ")
	}
	fmt.Println()
}

func buffers() {
	c := make(chan string, 3)
	fmt.Println(len(c), cap(c))
	c <- "a"
	c <- "b"
	fmt.Println(len(c), cap(c), <-c)
	c <- "c"
	c <- "d"
	select {
	case c <- "never":
		fmt.Println("wrong")
	default:
		fmt.Println("full")
	}
	close(c)
	for range 2 {
		v, ok := <-c
		fmt.Printf("%q %v\n", v, ok)
	}
	for v := range c {
		fmt.Println("last", v)
	}
	v, ok := <-c
	fmt.Printf("%q %v\n", v, ok)
	var isOpen bool
	var values [2]string
	values[1], isOpen = <-c
	fmt.Printf("%q %v %d\n", values, isOpen, len(c))
	numbers := make(chan float64, 2)
	numbers <- 1
	numbers <- 'a'
	fmt.Println(<-numbers+<-numbers, -<-func() chan int { c := make(chan int, 1); c <- 5; return c }())
}

func selects() {
	a, b := make(chan int, 1), make(chan string, 1)
	var none chan int
	list := []int{0, 0}
	index := func(i int) int { fmt.Println("index", i); return i }
	for i := range 6 {
		switch i {
		case 0:
			a <- 7
		case 1:
			b <- "text"
		case 3:
			a <- 8
		case 4:
			close(a)
		case 5:
			a = nil
		}
		select {
		case list[index(1)] = <-a:
			fmt.Println("a", list)
		case s, ok := <-b:
			fmt.Println("b", s, ok)
		case none <- 1:
			fmt.Println("wrong")
		case v := <-none:
			fmt.Println("wrong", v)
		default:
			fmt.Println("nothing")
		}
	}
	// All that are ready have a chance.
	c, d := make(chan int, 1), make(chan int, 1)
	chosen := map[string]bool{}
	for len(chosen) < 4 {
		select {
		case c <- 1:
			chosen["send c"] = true
		case <-c:
			chosen["receive c"] = true
		case d <- 1:
			chosen["send d"] = true
		case <-d:
			chosen["receive d"] = true
		}
	}
	fmt.Println(chosen)
loop:
	for i := 0; ; i++ {
		select {
		case c <- i:
			if i > 5 {
				break
			}
			continue
		case <-c:
			if i > 10 {
				break loop
			}
		}
	}
	fmt.Println("left")
}

func timeouts() {
	after := func(d time.Duration) <-chan bool {
		c := make(chan bool, 1)
		go func() { time.Sleep(d); c <- true }()
		return c
	}
	slow := make(chan int)
	go func() { time.Sleep(200 * time.Millisecond); slow <- 1 }()
	select {
	case <-slow:
		fmt.Println("wrong")
	case <-after(20 * time.Millisecond):
		fmt.Println("too slow")
	}
	fmt.Println(<-slow)
}

func swap(a chan int, own int, c chan<- string) {
	// Both goroutines do the same: one of them sends, the other one receives.
	select {
	case v := <-a:
		c <- fmt.Sprint("got ", v != own)
	case a <- own:
		c <- "sent"
	}
}

func symmetric() {
	texts := map[string]int{}
	c := make(chan string)
	for range 50 {
		a := make(chan int)
		go swap(a, 1, c)
		go swap(a, 2, c)
		texts[<-c]++
		texts[<-c]++
	}
	fmt.Println(texts)
}

func attempt(name string, f func()) {
	defer func() {
		r := recover()
		_, isError := r.(error)
		fmt.Println(name, r, isError)
	}()
	f()
}

func misuse() {
	var none chan int
	closed := make(chan int)
	close(closed)
	attempt("nil", func() { close(none) })
	attempt("twice", func() { close(closed) })
	attempt("send", func() { closed <- 1 })
	attempt("select", func() {
		select {
		case closed <- 1:
		case <-none:
		}
	})
	size := -1
	attempt("size", func() { none = make(chan int, size) })
	attempt("waiting", func() {
		c := make(chan int)
		go close(c)
		c <- 1
	})
	attempt("waiting in select", func() {
		c := make(chan int)
		go func() { defer close(c) }()
		select {
		case c <- 1:
		case <-none:
		}
	})
}

func values() {
	c := make(chan int)
	var r <-chan int = c
	var s chan<- int = c
	fmt.Println(c == r, r == c, s == c, c == nil, c != make(chan int))
	var a, b any = c, r
	fmt.Println(a == b, a == any(c), b == any(r))
	names := map[chan int]string{c: "c", nil: "nil"}
	fmt.Println(names[c], names[nil], len(names))
	fmt.Printf("%T %T %T %T %T\n", c, r, s, make(chan (<-chan int)), make(chan chan<- int))
	fmt.Println(chan int(nil), fmt.Sprint(c) == fmt.Sprint(r), len(chan int(nil)), cap(s))
	l := make(link, 1)
	l <- l
	fmt.Println(<-l == l)
	switch a.(type) {
	case <-chan int:
		fmt.Println("wrong")
	case chan int:
		fmt.Println("chan int")
	}
}

func merge[T any](inputs ...<-chan T) <-chan T {
	out := make(chan T)
	done := make(chan bool)
	for _, in := range inputs {
		go func() {
			for v := range in {
				out <- v
			}
			done <- true
		}()
	}
	go func() {
		for range inputs {
			<-done
		}
		close(out)
	}()
	return out
}

func first[C ~chan T, T any](c C) (v T) {
	select {
	case v = <-c:
	default:
	}
	return
}

func generic() {
	sum := 0
	for v := range merge(count(10), count(100), count(0)) {
		sum += v
	}
	c := make(chan [2]string, 1)
	fmt.Printf("%d %q ", sum, first(c))
	c <- [2]string{"x", "y"}
	fmt.Printf("%q\n", first(c))
}

func deep(n int) chan int {
	c := make(chan int)
	if n > 0 {
		go func(next chan int) { c <- 1 + <-next }(deep(n - 1))
	} else {
		go func() { c <- 0 }()
	}
	return c
}

func main() {
	pipelines()
	fmt.Println(primes(40))
	workers()
	buffers()
	selects()
	timeouts()
	symmetric()
	misuse()
	values()
	generic()
	fmt.Println(<-deep(2000))
}
