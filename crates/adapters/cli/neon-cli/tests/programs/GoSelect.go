// Many goroutines send and receive in `select` on the same channels. No value may get lost.
package main

import "fmt"

var seed uint64 = 5

func next(n int) int {
	seed = seed*6364136223846793005 + 1442695040888963407
	return int((seed >> 33) % uint64(n))
}
func main() {
	const channels, actors, steps = 5, 24, 150
	var cs [channels]chan int
	for i := range cs {
		cs[i] = make(chan int, i/2)
	}
	stop := make(chan bool)
	done := make(chan [4]int)
	for id := range actors {
		go func() {
			var sums [4]int
			for step := 1; ; step++ {
				a, b, c := cs[next(channels)], cs[next(channels)], cs[next(channels)]
				if next(9) == 0 && step < steps {
					b = nil
				}
				v := id*100000 + step
				if step >= steps {
					a, c = nil, nil // only receives from now on
				}
				switch next(3) {
				case 0:
					select {
					case a <- v:
						sums[0]++
						sums[1] += v
					case x := <-b:
						sums[2]++
						sums[3] += x
					case c <- -v:
						sums[0]++
						sums[1] -= v
					case <-stop:
						done <- sums
						return
					}
				case 1:
					select {
					case a <- v:
						sums[0]++
						sums[1] += v
					case x, ok := <-b:
						if !ok {
							panic("closed")
						}
						sums[2]++
						sums[3] += x
					default:
					}
				default:
					select {
					case x := <-b:
						sums[2]++
						sums[3] += x
					case x := <-cs[next(channels)]:
						sums[2]++
						sums[3] += x
					case <-stop:
						done <- sums
						return
					}
				}
			}
		}()
	}
	go func() {
		seen := 0
		for seen < 2000 {
			select {
			case cs[0] <- 0:
				seen++
			case cs[1] <- 0:
				seen++
			case cs[2] <- 0:
				seen++
			case cs[3] <- 0:
				seen++
			case cs[4] <- 0:
				seen++
			}
		}
		close(stop)
	}()
	var total [4]int
	for range actors {
		for i, v := range <-done {
			total[i] += v
		}
	}
	left, rest := 0, 0
	for _, c := range cs {
		for len(c) > 0 {
			rest += <-c
			left++
		}
	}
	fmt.Println("lost:", total[0]+2000-total[2]-left, total[1]-total[3]-rest, total[0] > 1000)
}
