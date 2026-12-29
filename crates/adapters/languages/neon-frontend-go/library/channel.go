
// Channels. The compiler creates a type and functions for each kind. Loops of the library never let
// other goroutines continue, so nothing changes here until a goroutine waits.

type chanOf[T any] struct {
	// The values that were sent and not received, in a circle.
	buffer    []T
	start     int
	count     int
	isClosed  bool
	receivers chanQueue[T]
	senders   chanQueue[T]
}

type chanQueue[T any] struct{ first, last *chanWaiter[T] }

// A goroutine that waits to send or receive.
type chanWaiter[T any] struct {
	goroutine int
	// What it sends or has received.
	value T
	// Whether that worked. Otherwise, the channel was closed.
	isDone bool
	// The `select` that it waits in, and the position of the case there.
	choice         *chanChoice
	position       int
	isWaiting      bool
	previous, next *chanWaiter[T]
}

// A `select` that waits. The first case that something happens to is chosen.
type chanChoice struct{ chosen int }

// Waits until another goroutine wakes this one.
func waitGoroutine()
func wakeGoroutine(goroutine int)
func currentGoroutine() int

func waitForever() {
	for {
		waitGoroutine()
	}
}

func chanAdd[T any](q *chanQueue[T], w *chanWaiter[T]) {
	w.isWaiting = true
	w.previous = q.last
	if q.last == nil {
		q.first = w
	} else {
		q.last.next = w
	}
	q.last = w
}
func chanRemove[T any](q *chanQueue[T], w *chanWaiter[T]) {
	if !w.isWaiting {
		return
	}
	w.isWaiting = false
	if w.previous == nil {
		q.first = w.next
	} else {
		w.previous.next = w.next
	}
	if w.next == nil {
		q.last = w.previous
	} else {
		w.next.previous = w.previous
	}
	w.previous, w.next = nil, nil
}

// Returns whoever waits for the longest time, except in a `select` that something happened to.
func chanFirst[T any](q *chanQueue[T]) *chanWaiter[T] {
	for q.first != nil && q.first.choice != nil && q.first.choice.chosen >= 0 {
		chanRemove(q, q.first)
	}
	return q.first
}

// Ends the waiting of the first one.
func chanWake[T any](q *chanQueue[T], isDone bool) *chanWaiter[T] {
	w := chanFirst(q)
	if w == nil {
		return nil
	}
	chanRemove(q, w)
	if w.choice != nil {
		w.choice.chosen = w.position
	}
	w.isDone = isDone
	wakeGoroutine(w.goroutine)
	return w
}

func chanNew[T any](size, elementSize int) *chanOf[T] {
	if size < 0 || elementSize > 0 && size > (1<<48-96)/elementSize {
		panicValue(runtime_plainError{"makechan: size out of range"})
	}
	c := &chanOf[T]{}
	if size > 0 {
		c.buffer = make([]T, size)
	}
	return c
}
func chanLength[T any](c *chanOf[T]) int {
	if c == nil {
		return 0
	}
	return c.count
}
func chanCapacity[T any](c *chanOf[T]) int {
	if c == nil {
		return 0
	}
	return len(c.buffer)
}

func chanPut[T any](c *chanOf[T], value T) {
	end := c.start + c.count
	if end >= len(c.buffer) {
		end -= len(c.buffer)
	}
	c.buffer[end] = value
	c.count++
}
func chanSend[T any](c *chanOf[T], value T) {
	if c == nil {
		waitForever()
	}
	if c.isClosed {
		chanSendClosed()
	}
	if w := chanWake(&c.receivers, true); w != nil {
		w.value = value
		return
	}
	if c.count < len(c.buffer) {
		chanPut(c, value)
		return
	}
	w := &chanWaiter[T]{goroutine: currentGoroutine(), value: value}
	chanAdd(&c.senders, w)
	waitGoroutine()
	if !w.isDone {
		chanSendClosed()
	}
}
func chanSendClosed() { panicValue(runtime_plainError{"send on closed channel"}) }

func chanReceive[T any](c *chanOf[T]) (T, bool) {
	var none T
	if c == nil {
		waitForever()
	}
	if c.count > 0 {
		value := c.buffer[c.start]
		c.buffer[c.start] = none
		c.start++
		if c.start == len(c.buffer) {
			c.start = 0
		}
		c.count--
		if w := chanWake(&c.senders, true); w != nil {
			chanPut(c, w.value)
		}
		return value, true
	}
	if w := chanWake(&c.senders, true); w != nil {
		return w.value, true
	}
	if c.isClosed {
		return none, false
	}
	w := &chanWaiter[T]{goroutine: currentGoroutine()}
	chanAdd(&c.receivers, w)
	waitGoroutine()
	return w.value, w.isDone
}

func chanClose[T any](c *chanOf[T]) {
	if c == nil {
		panicValue(runtime_plainError{"close of nil channel"})
	}
	if c.isClosed {
		panicValue(runtime_plainError{"close of closed channel"})
	}
	c.isClosed = true
	for chanWake(&c.receivers, false) != nil {
	}
	for chanWake(&c.senders, false) != nil {
	}
}

// For `select`

func chanCanSend[T any](c *chanOf[T]) bool {
	return c != nil && (c.isClosed || c.count < len(c.buffer) || chanFirst(&c.receivers) != nil)
}
func chanCanReceive[T any](c *chanOf[T]) bool {
	return c != nil && (c.isClosed || c.count > 0 || chanFirst(&c.senders) != nil)
}

func chanRandom(limit int) int { return int(randomNumber() % uint64(limit)) }
func chanNewChoice() *chanChoice { return &chanChoice{-1} }

// Waits in one of the cases, along with others.
func chanAwaitSend[T any](c *chanOf[T], choice *chanChoice, position int, value T) *chanWaiter[T] {
	w := &chanWaiter[T]{goroutine: currentGoroutine(), value: value, choice: choice, position: position}
	if c != nil {
		chanAdd(&c.senders, w)
	}
	return w
}
func chanAwaitReceive[T any](c *chanOf[T], choice *chanChoice, position int) *chanWaiter[T] {
	w := &chanWaiter[T]{goroutine: currentGoroutine(), choice: choice, position: position}
	if c != nil {
		chanAdd(&c.receivers, w)
	}
	return w
}
func chanChoose(choice *chanChoice) int {
	for choice.chosen < 0 {
		waitGoroutine()
	}
	return choice.chosen
}
func chanCancelSend[T any](c *chanOf[T], w *chanWaiter[T]) {
	if c != nil {
		chanRemove(&c.senders, w)
	}
}
func chanCancelReceive[T any](c *chanOf[T], w *chanWaiter[T]) {
	if c != nil {
		chanRemove(&c.receivers, w)
	}
}

// What a chosen case does. There is only a waiter if the `select` has waited.
func chanSelectSend[T any](c *chanOf[T], w *chanWaiter[T], value T) {
	if w == nil {
		chanSend(c, value)
	} else if !w.isDone {
		chanSendClosed()
	}
}
func chanSelectReceive[T any](c *chanOf[T], w *chanWaiter[T]) (T, bool) {
	if w == nil {
		return chanReceive(c)
	}
	return w.value, w.isDone
}
