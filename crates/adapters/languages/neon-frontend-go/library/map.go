
// Maps. The compiler creates a type and functions for each kind of map.

type mapOf[K comparable, V any] struct {
	// The keys and values in the order in which they were added, some of which are deleted.
	keys   []K
	values []V
	hashes []uint64
	isUsed []bool
	// Positions in these plus 1, by the hashes of the keys, or 0. The length is a power of two.
	index []int32
	count int
	// Changes when entries move.
	version int
}

type mapIterator[K comparable, V any] struct {
	of      *mapOf[K, V]
	keys    []K
	isUsed  []bool
	start   int
	done    int
	version int
}

// The hash of a value. Panics if it has none.
func hashOf[K comparable](key K) uint64

// Negative if the first value comes first, as `fmt` orders keys.
func orderOf[K comparable](a, b K) int

// Panics if a value has no hash, for maps without entries.
func checkKey[K comparable](key K) uint64
func randomNumber() uint64

type runtime_plainError struct{ text string }

func (e runtime_plainError) Error() string { return e.text }

type maps_unhashableTypeError struct{ text string }

func (e maps_unhashableTypeError) Error() string { return e.text }

func panicUnhashable(name string, isEmpty bool) {
	if isEmpty {
		panicValue(maps_unhashableTypeError{"hash of unhashable type: " + name})
	}
	panicText("runtime error: hash of unhashable type " + name)
}

func mixHash(h, x uint64) uint64 {
	h = (h ^ x) * 0x9e3779b97f4a7c15
	return h ^ h>>32
}

func mapNew[K comparable, V any](size int) *mapOf[K, V] {
	m := &mapOf[K, V]{}
	if size > 0 {
		if size > 1<<28 {
			size = 1 << 28
		}
		mapRebuild(m, size)
	}
	return m
}

func mapFind[K comparable, V any](m *mapOf[K, V], key K) int {
	if m == nil || m.count == 0 {
		_ = checkKey(key)
		return -1
	}
	h := hashOf(key)
	mask := uint64(len(m.index) - 1)
	for i := h & mask; ; i = (i + 1) & mask {
		p := int(m.index[i]) - 1
		if p < 0 {
			return -1
		}
		if m.hashes[p] == h && m.isUsed[p] && m.keys[p] == key {
			return p
		}
	}
}

func mapGet[K comparable, V any](m *mapOf[K, V], key K) (V, bool) {
	if p := mapFind(m, key); p >= 0 {
		return m.values[p], true
	}
	var zero V
	return zero, false
}

// Moves all entries to new arrays with room for more.
func mapRebuild[K comparable, V any](m *mapOf[K, V], room int) {
	if room < 8 {
		room = 8
	}
	size := 16
	for size < room*2 {
		size *= 2
	}
	keys := make([]K, 0, room)
	values := make([]V, 0, room)
	hashes := make([]uint64, 0, room)
	isUsed := make([]bool, 0, room)
	index := make([]int32, size)
	mask := uint64(size - 1)
	for p := range m.keys {
		if !m.isUsed[p] {
			continue
		}
		keys = append(keys, m.keys[p])
		values = append(values, m.values[p])
		hashes = append(hashes, m.hashes[p])
		isUsed = append(isUsed, true)
		i := m.hashes[p] & mask
		for index[i] != 0 {
			i = (i + 1) & mask
		}
		index[i] = int32(len(keys))
	}
	m.keys, m.values, m.hashes, m.isUsed, m.index = keys, values, hashes, isUsed, index
	m.version++
}

func mapSet[K comparable, V any](m *mapOf[K, V], key K, value V) {
	if m == nil {
		panicValue(runtime_plainError{"assignment to entry in nil map"})
	}
	h := hashOf(key)
	if m.count > 0 {
		if p := mapFind(m, key); p >= 0 {
			m.values[p] = value
			return
		}
	}
	if len(m.keys) == cap(m.keys) {
		mapRebuild(m, m.count*2)
	}
	m.keys = append(m.keys, key)
	m.values = append(m.values, value)
	m.hashes = append(m.hashes, h)
	m.isUsed = append(m.isUsed, true)
	m.count++
	mask := uint64(len(m.index) - 1)
	i := h & mask
	for m.index[i] != 0 {
		i = (i + 1) & mask
	}
	m.index[i] = int32(len(m.keys))
}

func mapDelete[K comparable, V any](m *mapOf[K, V], key K) {
	if p := mapFind(m, key); p >= 0 {
		var zero V
		m.values[p] = zero
		m.isUsed[p] = false
		m.count--
	}
}

func mapLength[K comparable, V any](m *mapOf[K, V]) int {
	if m == nil {
		return 0
	}
	return m.count
}

func mapClear[K comparable, V any](m *mapOf[K, V]) {
	if m != nil {
		for p := range m.isUsed {
			m.isUsed[p] = false
		}
		m.count = 0
		m.keys, m.values, m.hashes, m.isUsed, m.index = nil, nil, nil, nil, nil
		m.version++
	}
}

// Starts anywhere, so that programs do not rely on an order.
func mapIterate[K comparable, V any](m *mapOf[K, V]) *mapIterator[K, V] {
	it := &mapIterator[K, V]{of: m}
	if m != nil && len(m.keys) > 0 {
		it.keys = m.keys
		it.isUsed = m.isUsed
		it.version = m.version
		it.start = int(randomNumber() % uint64(len(m.keys)))
	}
	return it
}

func mapNext[K comparable, V any](it *mapIterator[K, V]) (isFound bool, key K, value V) {
	for it.done < len(it.keys) {
		p := it.start + it.done
		if p >= len(it.keys) {
			p -= len(it.keys)
		}
		it.done++
		if !it.isUsed[p] {
			continue
		}
		key = it.keys[p]
		if it.of.version == it.version {
			return true, key, it.of.values[p]
		}
		// The entries have moved, and this one can be deleted by now.
		if p = mapFind(it.of, key); p >= 0 {
			return true, it.of.keys[p], it.of.values[p]
		}
	}
	return
}

// Returns the keys and values in the order of the former.
func mapSorted[K comparable, V any](m *mapOf[K, V]) ([]K, []V) {
	var keys []K
	var values []V
	if m == nil {
		return keys, values
	}
	for p := range m.keys {
		if m.isUsed[p] {
			keys = append(keys, m.keys[p])
			values = append(values, m.values[p])
		}
	}
	otherKeys := make([]K, len(keys))
	otherValues := make([]V, len(keys))
	for size := 1; size < len(keys); size *= 2 {
		for start := 0; start < len(keys); start += 2 * size {
			i, middle := start, start+size
			if middle > len(keys) {
				middle = len(keys)
			}
			j, end := middle, middle+size
			if end > len(keys) {
				end = len(keys)
			}
			for at := start; at < end; at++ {
				if j >= end || i < middle && orderOf(keys[j], keys[i]) >= 0 {
					otherKeys[at], otherValues[at] = keys[i], values[i]
					i++
				} else {
					otherKeys[at], otherValues[at] = keys[j], values[j]
					j++
				}
			}
		}
		keys, otherKeys = otherKeys, keys
		values, otherValues = otherValues, values
	}
	return keys, values
}

func orderFloats(a, b float64) int {
	if a < b || a != a && b == b {
		return -1
	}
	if a > b || a == a && b != b {
		return 1
	}
	return 0
}

func clearSlice[E any](s []E) {
	var zero E
	for i := range s {
		s[i] = zero
	}
}

func beginMap(p *printer, name string, isNil bool) bool {
	if p.isSharpV {
		if isNil {
			write(p, name+"(nil)")
			return true
		}
		write(p, name+"{")
		return false
	}
	write(p, "map[")
	return false
}
