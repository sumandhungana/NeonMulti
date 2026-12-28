package main

import "fmt"

func isPrime(n int) bool {
	for d := 2; d*d <= n; d++ {
		if n%d == 0 {
			return false
		}
	}
	return n > 1
}

func main() {
	const limit = 30
	count := 0
	for n := 0; n < limit; n++ {
		if isPrime(n) {
			fmt.Println(n, "is prime")
			count++
		}
	}
	fmt.Println(count, "primes below", limit)
}
