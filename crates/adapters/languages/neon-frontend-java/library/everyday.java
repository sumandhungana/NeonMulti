// Classes that programs of all ages use: views of collections from their other end, those from
// before Java 1.2, collections for enums, identifiers and encodings.

// ---- Collections from their other end

class $ReversedList<E> extends AbstractList<E> {
    private final List<E> base;
    $ReversedList(List<E> base) { this.base = base; }
    public int size() { return base.size(); }
    public E get(int index) {
        $check(index, size());
        return base.get(size() - 1 - index);
    }
    public E set(int index, E element) {
        $check(index, size());
        return base.set(size() - 1 - index, element);
    }
    public boolean add(E element) {
        base.add(0, element);
        modCount++;
        return true;
    }
    public void add(int index, E element) {
        $checkPosition(index, size());
        base.add(size() - index, element);
        modCount++;
    }
    public E remove(int index) {
        $check(index, size());
        E removed = base.remove(size() - 1 - index);
        modCount++;
        return removed;
    }
    public void clear() {
        base.clear();
        modCount++;
    }
    public Iterator<E> iterator() { return new $Descending<E>(base.listIterator(size())); }
    public List<E> reversed() { return base; }
}

class $ReversedLinkedList<E> extends LinkedList<E> {
    private final LinkedList<E> base;
    $ReversedLinkedList(LinkedList<E> base) { this.base = base; }
    public int size() { return base.size(); }
    private void check(int index) {
        if (index < 0 || index >= size()) throw new IndexOutOfBoundsException("Index: " + index + ", Size: " + size());
    }
    public E get(int index) {
        check(index);
        return base.get(size() - 1 - index);
    }
    public E set(int index, E element) {
        check(index);
        return base.set(size() - 1 - index, element);
    }
    public boolean add(E element) {
        addLast(element);
        return true;
    }
    public void add(int index, E element) {
        $checkPosition(index, size());
        base.add(size() - index, element);
        modCount++;
    }
    public boolean addAll(int index, Collection<? extends E> other) {
        $checkPosition(index, size());
        for (Object e : other.toArray()) add(index++, (E) e);
        return !other.isEmpty();
    }
    public E remove(int index) {
        check(index);
        modCount++;
        return base.remove(size() - 1 - index);
    }
    public void clear() {
        base.clear();
        modCount++;
    }
    public ListIterator<E> listIterator(int index) {
        $checkPosition(index, size());
        return new $ListIterator<E>(this, index);
    }
    public Iterator<E> iterator() { return base.descendingIterator(); }
    public Iterator<E> descendingIterator() { return base.iterator(); }
    public LinkedList<E> reversed() { return base; }
    public void addFirst(E element) {
        base.addLast(element);
        modCount++;
    }
    public void addLast(E element) {
        base.addFirst(element);
        modCount++;
    }
    public E getFirst() { return base.getLast(); }
    public E getLast() { return base.getFirst(); }
    public E peek() { return base.peekLast(); }
    public E peekLast() { return base.peekFirst(); }
    public E removeFirst() {
        modCount++;
        return base.removeLast();
    }
    public E removeLast() {
        modCount++;
        return base.removeFirst();
    }
    public E poll() {
        modCount++;
        return base.pollLast();
    }
    public E pollLast() {
        modCount++;
        return base.pollFirst();
    }
    public boolean removeFirstOccurrence(Object element) {
        modCount++;
        return base.removeLastOccurrence(element);
    }
    public boolean removeLastOccurrence(Object element) {
        modCount++;
        return base.removeFirstOccurrence(element);
    }
}

class $ReversedDeque<E> extends AbstractCollection<E> implements Deque<E> {
    private final Deque<E> base;
    $ReversedDeque(Deque<E> base) { this.base = base; }
    public int size() { return base.size(); }
    public boolean contains(Object element) { return base.contains(element); }
    public void clear() { base.clear(); }
    public Iterator<E> iterator() { return base.descendingIterator(); }
    public Iterator<E> descendingIterator() { return base.iterator(); }
    public Deque<E> reversed() { return base; }
    public boolean add(E element) {
        base.addFirst(element);
        return true;
    }
    public boolean remove(Object element) { return base.removeLastOccurrence(element); }
    public boolean offer(E element) { return base.offerFirst(element); }
    public E remove() { return base.removeLast(); }
    public E poll() { return base.pollLast(); }
    public E element() { return base.getLast(); }
    public E peek() { return base.peekLast(); }
    public void addFirst(E element) { base.addLast(element); }
    public void addLast(E element) { base.addFirst(element); }
    public boolean offerFirst(E element) { return base.offerLast(element); }
    public boolean offerLast(E element) { return base.offerFirst(element); }
    public E removeFirst() { return base.removeLast(); }
    public E removeLast() { return base.removeFirst(); }
    public E pollFirst() { return base.pollLast(); }
    public E pollLast() { return base.pollFirst(); }
    public E getFirst() { return base.getLast(); }
    public E getLast() { return base.getFirst(); }
    public E peekFirst() { return base.peekLast(); }
    public E peekLast() { return base.peekFirst(); }
    public boolean removeFirstOccurrence(Object element) { return base.removeLastOccurrence(element); }
    public boolean removeLastOccurrence(Object element) { return base.removeFirstOccurrence(element); }
    public void push(E element) { base.addLast(element); }
    public E pop() { return base.removeLast(); }
}

class $LinkedDescending<K, V> implements Iterator<Map.Entry<K, V>> {
    private final LinkedHashMap<K, V> map;
    private HashMap.$Node<K, V> next, returned;
    private int expected;
    $LinkedDescending(LinkedHashMap<K, V> map) {
        this.map = map;
        next = map.$last();
        expected = map.$changes;
    }
    public boolean hasNext() { return next != null; }
    public Map.Entry<K, V> next() {
        if (map.$changes != expected) throw new ConcurrentModificationException();
        if (next == null) throw new NoSuchElementException();
        returned = next;
        next = next.before;
        return returned;
    }
    public void remove() {
        if (returned == null) throw new IllegalStateException();
        if (map.$changes != expected) throw new ConcurrentModificationException();
        map.remove(returned.getKey());
        returned = null;
        expected = map.$changes;
    }
}
class $ReversedMap<K, V> extends AbstractMap<K, V> implements SequencedMap<K, V> {
    final LinkedHashMap<K, V> $base;
    $ReversedMap(LinkedHashMap<K, V> base) { $base = base; }
    public int size() { return $base.size(); }
    public boolean containsKey(Object key) { return $base.containsKey(key); }
    public V get(Object key) { return $base.get(key); }
    public V put(K key, V value) { return $base.put(key, value); }
    public V remove(Object key) { return $base.remove(key); }
    public void clear() { $base.clear(); }
    public V putFirst(K key, V value) { return $base.putLast(key, value); }
    public V putLast(K key, V value) { return $base.putFirst(key, value); }
    public SequencedMap<K, V> reversed() { return $base; }
    public Set<Map.Entry<K, V>> entrySet() { return new $ReversedEntries<K, V>($base); }
}
class $ReversedEntries<K, V> extends AbstractSet<Map.Entry<K, V>> {
    private final LinkedHashMap<K, V> map;
    $ReversedEntries(LinkedHashMap<K, V> map) { this.map = map; }
    public int size() { return map.size(); }
    public void clear() { map.clear(); }
    public boolean contains(Object other) { return map.entrySet().contains(other); }
    public boolean remove(Object other) { return map.entrySet().remove(other); }
    public Iterator<Map.Entry<K, V>> iterator() { return new $LinkedDescending<K, V>(map); }
}
class $ReversedSet<E> extends AbstractSet<E> implements SequencedSet<E> {
    private final LinkedHashSet<E> base;
    $ReversedSet(LinkedHashSet<E> base) { this.base = base; }
    public int size() { return base.size(); }
    public boolean contains(Object element) { return base.contains(element); }
    public boolean add(E element) { return base.add(element); }
    public boolean remove(Object element) { return base.remove(element); }
    public void clear() { base.clear(); }
    public Iterator<E> iterator() { return base.$descending(); }
    public void addFirst(E element) { base.addLast(element); }
    public void addLast(E element) { base.addFirst(element); }
    public SequencedSet<E> reversed() { return base; }
}
class $SequencedKeys<K, V> extends $Keys<K, V> implements SequencedSet<K> {
    private final SequencedMap<K, V> map;
    $SequencedKeys(SequencedMap<K, V> map) {
        super(map);
        this.map = map;
    }
    public SequencedSet<K> reversed() { return new $SequencedKeys<K, V>(map.reversed()); }
}
class $SequencedValues<K, V> extends $Values<K, V> implements SequencedCollection<V> {
    private final SequencedMap<K, V> map;
    $SequencedValues(SequencedMap<K, V> map) {
        super(map);
        this.map = map;
    }
    public SequencedCollection<V> reversed() { return new $SequencedValues<K, V>(map.reversed()); }
}
class $SequencedEntries<K, V> extends AbstractSet<Map.Entry<K, V>> implements SequencedSet<Map.Entry<K, V>> {
    private final SequencedMap<K, V> map;
    $SequencedEntries(SequencedMap<K, V> map) { this.map = map; }
    public int size() { return map.size(); }
    public void clear() { map.clear(); }
    public boolean contains(Object other) { return map.entrySet().contains(other); }
    public boolean remove(Object other) { return map.entrySet().remove(other); }
    public Iterator<Map.Entry<K, V>> iterator() { return map.entrySet().iterator(); }
    public SequencedSet<Map.Entry<K, V>> reversed() { return new $SequencedEntries<K, V>(map.reversed()); }
}

// ---- From before Java 1.2

interface Enumeration<E> {
    boolean hasMoreElements();
    E nextElement();
    default Iterator<E> asIterator() {
        Enumeration<E> source = this;
        return new Iterator<E>() {
            public boolean hasNext() { return source.hasMoreElements(); }
            public E next() { return source.nextElement(); }
        };
    }
}
class $Enumeration<E> implements Enumeration<E> {
    private final Iterator<? extends E> iterator;
    $Enumeration(Iterator<? extends E> iterator) { this.iterator = iterator; }
    public boolean hasMoreElements() { return iterator.hasNext(); }
    public E nextElement() { return iterator.next(); }
}

class Vector<E> extends AbstractList<E> {
    private Object[] elements;
    private int count;
    private final int increment;

    public Vector() { this(10); }
    public Vector(int capacity) { this(capacity, 0); }
    public Vector(int capacity, int increment) {
        if (capacity < 0) throw new IllegalArgumentException("Illegal Capacity: " + capacity);
        elements = new Object[capacity];
        this.increment = increment;
    }
    public Vector(Collection<? extends E> other) {
        elements = other.toArray();
        count = elements.length;
        increment = 0;
    }

    private void reserve(int needed) {
        int old = elements.length;
        if (needed < 0) throw new OutOfMemoryError("Required length exceeds implementation limit");
        if (needed > old) resize(Math.max(needed, old + (increment > 0 ? increment : old)));
    }
    private void resize(int capacity) {
        Object[] other = new Object[capacity];
        System.arraycopy(elements, 0, other, 0, count);
        elements = other;
    }
    public synchronized int size() { return count; }
    public synchronized boolean isEmpty() { return count == 0; }
    public synchronized int capacity() { return elements.length; }
    public synchronized void ensureCapacity(int capacity) {
        modCount++;
        if (capacity > 0) reserve(capacity);
    }
    public synchronized void trimToSize() {
        modCount++;
        if (count < elements.length) resize(count);
    }
    public synchronized void setSize(int size) {
        modCount++;
        reserve(size);
        for (int i = size; i < count; i++) elements[i] = null;
        count = size;
    }

    @SuppressWarnings("unchecked")
    public synchronized E get(int index) {
        if (index >= count) throw new ArrayIndexOutOfBoundsException(index);
        return (E) elements[index];
    }
    public synchronized E set(int index, E element) {
        E previous = get(index);
        elements[index] = element;
        return previous;
    }
    public synchronized boolean add(E element) {
        modCount++;
        reserve(count + 1);
        elements[count++] = element;
        return true;
    }
    public synchronized void add(int index, E element) {
        if (index > count) throw new ArrayIndexOutOfBoundsException(index + " > " + count);
        modCount++;
        reserve(count + 1);
        System.arraycopy(elements, index, elements, index + 1, count - index);
        elements[index] = element;
        count++;
    }
    public synchronized boolean addAll(Collection<? extends E> other) {
        Object[] added = other.toArray();
        modCount++;
        reserve(count + added.length);
        System.arraycopy(added, 0, elements, count, added.length);
        count += added.length;
        return added.length > 0;
    }
    public synchronized boolean addAll(int index, Collection<? extends E> other) {
        if (index < 0 || index > count) throw new ArrayIndexOutOfBoundsException(index);
        Object[] added = other.toArray();
        modCount++;
        reserve(count + added.length);
        System.arraycopy(elements, index, elements, index + added.length, count - index);
        System.arraycopy(added, 0, elements, index, added.length);
        count += added.length;
        return added.length > 0;
    }
    public synchronized E remove(int index) {
        E removed = get(index);
        $removeRange(index, index + 1);
        return removed;
    }
    public synchronized boolean remove(Object element) {
        int index = indexOf(element);
        if (index >= 0) $removeRange(index, index + 1);
        return index >= 0;
    }
    synchronized void $removeRange(int start, int end) {
        modCount++;
        System.arraycopy(elements, end, elements, start, count - end);
        int rest = count - (end - start);
        for (int i = rest; i < count; i++) elements[i] = null;
        count = rest;
    }
    public boolean contains(Object element) { return indexOf(element) >= 0; }
    public int indexOf(Object element) { return indexOf(element, 0); }
    public synchronized int indexOf(Object element, int start) {
        for (int i = start; i < count; i++) if (Objects.equals(element, elements[i])) return i;
        return -1;
    }
    public synchronized int lastIndexOf(Object element) { return lastIndexOf(element, count - 1); }
    public synchronized int lastIndexOf(Object element, int start) {
        if (start >= count) throw new IndexOutOfBoundsException(start + " >= " + count);
        for (int i = start; i >= 0; i--) if (Objects.equals(element, elements[i])) return i;
        return -1;
    }
    public synchronized Object[] toArray() {
        Object[] copy = new Object[count];
        System.arraycopy(elements, 0, copy, 0, count);
        return copy;
    }
    public synchronized void copyInto(Object[] target) { System.arraycopy(elements, 0, target, 0, count); }
    public synchronized void forEach(Consumer<? super E> action) {
        Objects.requireNonNull(action);
        int expected = modCount, end = count;
        for (int i = 0; modCount == expected && i < end; i++) action.accept(get(i));
        if (modCount != expected) throw new ConcurrentModificationException();
    }

    private void check(int index) {
        if (index >= count) throw new ArrayIndexOutOfBoundsException(index + " >= " + count);
        if (index < 0) $Throw.arrayIndex(index, elements.length);
    }
    public synchronized E elementAt(int index) {
        check(index);
        return get(index);
    }
    public synchronized E firstElement() {
        if (count == 0) throw new NoSuchElementException();
        return get(0);
    }
    public synchronized E lastElement() {
        if (count == 0) throw new NoSuchElementException();
        return get(count - 1);
    }
    public synchronized void setElementAt(E element, int index) {
        check(index);
        elements[index] = element;
    }
    public synchronized void removeElementAt(int index) {
        if (index < 0) throw new ArrayIndexOutOfBoundsException(index);
        check(index);
        $removeRange(index, index + 1);
    }
    public void insertElementAt(E element, int index) { add(index, element); }
    public void addElement(E element) { add(element); }
    public boolean removeElement(Object element) { return remove(element); }
    public void removeAllElements() { clear(); }
    public Enumeration<E> elements() {
        return new Enumeration<E>() {
            private int next;
            public boolean hasMoreElements() { return next < size(); }
            public E nextElement() {
                if (next >= size()) throw new NoSuchElementException("Vector Enumeration");
                return get(next++);
            }
        };
    }
}

// The order of the elements is that of Java, which goes through the table from its end.
class Hashtable<K, V> extends AbstractMap<K, V> {
    static class $Node<K, V> extends $Entry<K, V> {
        final int hash;
        $Node<K, V> next;
        $Node(int hash, K key, V value, $Node<K, V> next) {
            super(key, value, false);
            this.hash = hash;
            this.next = next;
        }
        public V setValue(V value) { return super.setValue(Objects.requireNonNull(value)); }
    }
    private $Node<K, V>[] table;
    private int count, limit;
    private final float loadFactor;
    int $changes;

    public Hashtable() { this(11, 0.75f); }
    public Hashtable(int capacity) { this(capacity, 0.75f); }
    public Hashtable(int capacity, float loadFactor) {
        if (capacity < 0) throw new IllegalArgumentException("Illegal Capacity: " + capacity);
        if (loadFactor <= 0 || Float.isNaN(loadFactor)) throw new IllegalArgumentException("Illegal Load: " + loadFactor);
        this.loadFactor = loadFactor;
        create(Math.max(capacity, 1));
    }
    public Hashtable(Map<? extends K, ? extends V> other) {
        this(Math.max(2 * other.size(), 11), 0.75f);
        putAll(other);
    }
    @SuppressWarnings("unchecked")
    private void create(int capacity) {
        table = ($Node<K, V>[]) new $Node[capacity];
        limit = (int) Math.min(capacity * loadFactor, Integer.MAX_VALUE - 7);
    }
    private int place(int hash) { return (hash & 0x7fffffff) % table.length; }
    private void rehash() {
        $Node<K, V>[] old = table;
        create(old.length * 2 + 1);
        for (int i = old.length - 1; i >= 0; i--) {
            for ($Node<K, V> node = old[i]; node != null; ) {
                $Node<K, V> next = node.next;
                int index = place(node.hash);
                node.next = table[index];
                table[index] = node;
                node = next;
            }
        }
    }
    $Node<K, V> $from(int index) {
        for (int i = index; i >= 0; i--) if (table[i] != null) return table[i];
        return null;
    }
    $Node<K, V> $first() { return $from(table.length - 1); }
    $Node<K, V> $following($Node<K, V> node) { return node.next != null ? node.next : $from(place(node.hash) - 1); }

    synchronized Map.Entry<K, V> $find(Object key) {
        int hash = key.hashCode();
        for ($Node<K, V> node = table[place(hash)]; node != null; node = node.next) {
            if (node.hash == hash && node.getKey().equals(key)) return node;
        }
        return null;
    }
    public synchronized int size() { return count; }
    public synchronized V put(K key, V value) {
        Objects.requireNonNull(value);
        Map.Entry<K, V> found = $find(key);
        if (found != null) return found.setValue(value);
        if (count >= limit) rehash();
        int hash = key.hashCode(), index = place(hash);
        table[index] = new $Node<K, V>(hash, key, value, table[index]);
        count++;
        $changes++;
        return null;
    }
    public synchronized V remove(Object key) {
        int hash = key.hashCode(), index = place(hash);
        for ($Node<K, V> node = table[index], before = null; node != null; before = node, node = node.next) {
            if (node.hash == hash && node.getKey().equals(key)) {
                if (before == null) table[index] = node.next; else before.next = node.next;
                count--;
                $changes++;
                return node.$value;
            }
        }
        return null;
    }
    public synchronized void clear() {
        for (int i = 0; i < table.length; i++) table[i] = null;
        count = 0;
        $changes++;
    }
    public boolean containsValue(Object value) { return contains(value); }
    public synchronized boolean contains(Object value) {
        Objects.requireNonNull(value);
        for (Map.Entry<K, V> e : entrySet()) if (e.getValue().equals(value)) return true;
        return false;
    }
    public synchronized V putIfAbsent(K key, V value) { return super.putIfAbsent(key, value); }
    public synchronized V getOrDefault(Object key, V other) { return super.getOrDefault(key, other); }
    public Set<Map.Entry<K, V>> entrySet() { return new $TableEntries<K, V>(this); }
    public Enumeration<K> keys() { return new $Enumeration<K>(new $KeyIterator<K, V>(new $TableIterator<K, V>(this, false))); }
    public Enumeration<V> elements() { return new $Enumeration<V>(new $ValueIterator<K, V>(new $TableIterator<K, V>(this, false))); }
    public synchronized String toString() { return super.toString(); }
}
class $TableEntries<K, V> extends AbstractSet<Map.Entry<K, V>> {
    private final Hashtable<K, V> map;
    $TableEntries(Hashtable<K, V> map) { this.map = map; }
    public int size() { return map.size(); }
    public void clear() { map.clear(); }
    public boolean contains(Object other) {
        return other instanceof Map.Entry<?, ?> e && e.equals(map.$find(e.getKey()));
    }
    public boolean remove(Object other) {
        if (!contains(other)) return false;
        map.remove(((Map.Entry<?, ?>) other).getKey());
        return true;
    }
    public Iterator<Map.Entry<K, V>> iterator() { return new $TableIterator<K, V>(map, true); }
}
class $TableIterator<K, V> implements Iterator<Map.Entry<K, V>> {
    private final Hashtable<K, V> map;
    // Enumerations do not notice changes.
    private final boolean isStrict;
    private Hashtable.$Node<K, V> next, returned;
    private int expected;
    $TableIterator(Hashtable<K, V> map, boolean isStrict) {
        this.map = map;
        this.isStrict = isStrict;
        next = map.$first();
        expected = map.$changes;
    }
    public boolean hasNext() { return next != null; }
    public Map.Entry<K, V> next() {
        if (isStrict && map.$changes != expected) throw new ConcurrentModificationException();
        if (next == null) throw new NoSuchElementException("Hashtable Enumerator");
        returned = next;
        next = map.$following(next);
        return returned;
    }
    public void remove() {
        if (!isStrict) throw new UnsupportedOperationException();
        if (returned == null) throw new IllegalStateException("Hashtable Enumerator");
        if (map.$changes != expected) throw new ConcurrentModificationException();
        map.remove(returned.getKey());
        returned = null;
        expected = map.$changes;
    }
}

class Properties extends Hashtable<Object, Object> {
    protected Properties defaults;
    // Java uses this as well since version 9, which decides on the order.
    private final ConcurrentHashMap<Object, Object> map = new ConcurrentHashMap<Object, Object>(8);

    public Properties() { super(1); }
    public Properties(int capacity) { super(1); }
    public Properties(Properties defaults) {
        super(1);
        this.defaults = defaults;
    }
    public int size() { return map.size(); }
    Map.Entry<Object, Object> $find(Object key) {
        Object value = map.get(key);
        return value == null ? null : new $Entry<Object, Object>(key, value, true);
    }
    public Object get(Object key) { return map.get(key); }
    public boolean containsKey(Object key) { return map.containsKey(key); }
    public Object put(Object key, Object value) { return map.put(key, value); }
    public Object remove(Object key) { return map.remove(key); }
    public void clear() { map.clear(); }
    public Set<Map.Entry<Object, Object>> entrySet() { return map.entrySet(); }
    public Enumeration<Object> keys() { return new $Enumeration<Object>(map.keySet().iterator()); }
    public Enumeration<Object> elements() { return new $Enumeration<Object>(map.values().iterator()); }

    public Object setProperty(String name, String value) { return put(name, value); }
    public String getProperty(String name) {
        Object value = map.get(name);
        return value instanceof String text ? text : defaults != null ? defaults.getProperty(name) : null;
    }
    public String getProperty(String name, String other) {
        String value = getProperty(name);
        return value == null ? other : value;
    }
    private void $collect(Map<String, String> all) {
        if (defaults != null) defaults.$collect(all);
        for (Map.Entry<Object, Object> e : entrySet()) {
            if (e.getKey() instanceof String name && e.getValue() instanceof String value) all.put(name, value);
        }
    }
    public Set<String> stringPropertyNames() {
        Map<String, String> all = new HashMap<String, String>();
        $collect(all);
        return Collections.<String>unmodifiableSet(all.keySet());
    }
    public Enumeration<?> propertyNames() {
        Hashtable<String, Object> all = new Hashtable<String, Object>();
        $names(all);
        return all.keys();
    }
    private void $names(Hashtable<String, Object> all) {
        if (defaults != null) defaults.$names(all);
        for (Map.Entry<Object, Object> e : entrySet()) all.put((String) e.getKey(), e.getValue());
    }

    private static boolean isSpace(char c) { return c == ' ' || c == '\t' || c == '\f'; }
    public synchronized void load(Reader reader) throws IOException {
        Objects.requireNonNull(reader, "reader parameter is null");
        StringBuilder line = new StringBuilder();
        int next = reader.read();
        while (next != -1) {
            // A line begins with spaces that do not count, and can continue in the next one.
            line.setLength(0);
            boolean isStart = true, isFirst = true, isComment = false, isEscaped = false;
            while (next != -1) {
                char c = (char) next;
                next = reader.read();
                if (c == '\n' || c == '\r') {
                    if (isEscaped && !isComment) {
                        line.setLength(line.length() - 1);
                        if (c == '\r' && next == '\n') next = reader.read();
                        isEscaped = false;
                        isStart = true;
                        continue;
                    }
                    break;
                }
                if (isStart && isSpace(c)) continue;
                if (isFirst && (c == '#' || c == '!')) isComment = true;
                isStart = isFirst = false;
                if (isComment) continue;
                line.append(c);
                isEscaped = c == '\\' && !isEscaped;
            }
            if (isEscaped && !isComment) line.setLength(line.length() - 1);
            if (line.length() > 0) $add(line.toString());
        }
    }
    private void $add(String line) {
        int end = 0;
        while (end < line.length()) {
            char c = line.charAt(end);
            if (c == '=' || c == ':' || isSpace(c)) break;
            end += c == '\\' ? 2 : 1;
        }
        end = Math.min(end, line.length());
        int start = end;
        while (start < line.length() && isSpace(line.charAt(start))) start++;
        if (start < line.length() && (line.charAt(start) == '=' || line.charAt(start) == ':')) start++;
        while (start < line.length() && isSpace(line.charAt(start))) start++;
        put($plain(line.substring(0, end)), $plain(line.substring(start)));
    }
    private static String $plain(String text) {
        StringBuilder result = new StringBuilder();
        for (int i = 0; i < text.length(); i++) {
            char c = text.charAt(i);
            if (c != '\\' || i + 1 == text.length()) {
                result.append(c);
                continue;
            }
            c = text.charAt(++i);
            if (c == 'u') {
                if (i + 4 >= text.length()) throw new IllegalArgumentException("Malformed \\uxxxx encoding.");
                int value = 0;
                for (int k = 0; k < 4; k++) {
                    int digit = $Hex.digit(text.charAt(++i));
                    if (digit < 0) throw new IllegalArgumentException("Malformed \\uxxxx encoding.");
                    value = value * 16 + digit;
                }
                result.append((char) value);
            } else {
                int control = "tnrf".indexOf(c);
                result.append(control < 0 ? c : "\t\n\r\f".charAt(control));
            }
        }
        return result.toString();
    }
    public void list(PrintStream output) {
        output.println("-- listing properties --");
        Map<String, String> all = new HashMap<String, String>();
        $collect(all);
        for (Map.Entry<String, String> e : all.entrySet()) {
            String value = e.getValue();
            if (value.length() > 40) value = value.substring(0, 37) + "...";
            output.println(e.getKey() + "=" + value);
        }
    }
}

// ---- Collections for enums

class EnumMap<K extends Enum<K>, V> extends AbstractMap<K, V> {
    final Object[] $keys, $values;
    final boolean[] $isUsed;
    private final Class<K> type;
    private int size;

    public EnumMap(Class<K> type) {
        this.type = type;
        $keys = (Object[]) type.getEnumConstants();
        Objects.requireNonNull($keys);
        $values = new Object[$keys.length];
        $isUsed = new boolean[$keys.length];
    }
    public EnumMap(EnumMap<K, ? extends V> other) {
        this(other.type);
        putAll(other);
    }
    private static <K extends Enum<K>> Class<K> $type(Map<K, ?> other) {
        if (other instanceof EnumMap<?, ?> map) return (Class<K>) (Object) map.type;
        if (other.isEmpty()) throw new IllegalArgumentException("Specified map is empty");
        return other.keySet().iterator().next().getDeclaringClass();
    }
    public EnumMap(Map<K, ? extends V> other) {
        this(EnumMap.<K>$type(other));
        putAll(other);
    }
    // The position of a key, or -1 for anything that cannot be one.
    int $place(Object key) {
        if (!(key instanceof Enum<?> constant)) return -1;
        int place = constant.ordinal();
        return place < $keys.length && $keys[place] == key ? place : -1;
    }
    public int size() { return size; }
    Map.Entry<K, V> $find(Object key) {
        int place = $place(key);
        return place >= 0 && $isUsed[place] ? new $EnumEntry<K, V>(this, place) : null;
    }
    public boolean containsKey(Object key) {
        int place = $place(key);
        return place >= 0 && $isUsed[place];
    }
    @SuppressWarnings("unchecked")
    public V get(Object key) {
        int place = $place(key);
        return place < 0 ? null : (V) $values[place];
    }
    @SuppressWarnings("unchecked")
    public V put(K key, V value) {
        int place = key.ordinal();
        V previous = (V) $values[place];
        $values[place] = value;
        if (!$isUsed[place]) size++;
        $isUsed[place] = true;
        return previous;
    }
    public V remove(Object key) {
        int place = $place(key);
        return place < 0 ? null : $remove(place);
    }
    @SuppressWarnings("unchecked")
    V $remove(int place) {
        V previous = (V) $values[place];
        $values[place] = null;
        if ($isUsed[place]) size--;
        $isUsed[place] = false;
        return previous;
    }
    public void clear() { for (int i = 0; i < $keys.length; i++) $remove(i); }
    public Set<Map.Entry<K, V>> entrySet() { return new $EnumEntries<K, V>(this); }
}
class $EnumEntry<K extends Enum<K>, V> implements Map.Entry<K, V> {
    private final EnumMap<K, V> map;
    private final int place;
    $EnumEntry(EnumMap<K, V> map, int place) {
        this.map = map;
        this.place = place;
    }
    @SuppressWarnings("unchecked")
    public K getKey() { return (K) map.$keys[place]; }
    @SuppressWarnings("unchecked")
    public V getValue() { return (V) map.$values[place]; }
    public V setValue(V value) {
        V previous = getValue();
        map.$values[place] = value;
        return previous;
    }
    public boolean equals(Object other) {
        return other instanceof Map.Entry<?, ?> e && e.getKey() == (Object) getKey() && Objects.equals(getValue(), e.getValue());
    }
    public int hashCode() { return getKey().hashCode() ^ Objects.hashCode(getValue()); }
    public String toString() { return getKey() + "=" + getValue(); }
}
class $EnumEntries<K extends Enum<K>, V> extends AbstractSet<Map.Entry<K, V>> {
    private final EnumMap<K, V> map;
    $EnumEntries(EnumMap<K, V> map) { this.map = map; }
    public int size() { return map.size(); }
    public void clear() { map.clear(); }
    public boolean contains(Object other) {
        return other instanceof Map.Entry<?, ?> e && e.equals(map.$find(e.getKey()));
    }
    public boolean remove(Object other) {
        if (!contains(other)) return false;
        map.remove(((Map.Entry<?, ?>) other).getKey());
        return true;
    }
    public Iterator<Map.Entry<K, V>> iterator() {
        return new Iterator<Map.Entry<K, V>>() {
            private int next, returned = -1;
            public boolean hasNext() {
                while (next < map.$isUsed.length && !map.$isUsed[next]) next++;
                return next < map.$isUsed.length;
            }
            public Map.Entry<K, V> next() {
                if (!hasNext()) throw new NoSuchElementException();
                returned = next++;
                return new $EnumEntry<K, V>(map, returned);
            }
            public void remove() {
                if (returned < 0) throw new IllegalStateException();
                map.$remove(returned);
                returned = -1;
            }
        };
    }
}

class EnumSet<E extends Enum<E>> extends AbstractSet<E> {
    private final Object[] constants;
    private final boolean[] isContained;
    private int size;

    private EnumSet(Object[] constants) {
        this.constants = constants;
        isContained = new boolean[constants.length];
    }
    static <E extends Enum<E>> EnumSet<E> noneOf(Class<E> type) {
        Object[] constants = (Object[]) type.getEnumConstants();
        if (constants == null) throw new ClassCastException(type + " not an enum");
        return new EnumSet<E>(constants);
    }
    static <E extends Enum<E>> EnumSet<E> allOf(Class<E> type) { return EnumSet.<E>complementOf(EnumSet.<E>noneOf(type)); }
    static <E extends Enum<E>> EnumSet<E> complementOf(EnumSet<E> other) {
        EnumSet<E> set = new EnumSet<E>(other.constants);
        for (int i = 0; i < set.isContained.length; i++) set.isContained[i] = !other.isContained[i];
        set.size = set.isContained.length - other.size;
        return set;
    }
    static <E extends Enum<E>> EnumSet<E> copyOf(EnumSet<E> other) {
        EnumSet<E> set = new EnumSet<E>(other.constants);
        set.addAll(other);
        return set;
    }
    static <E extends Enum<E>> EnumSet<E> copyOf(Collection<E> other) {
        if (other instanceof EnumSet<?> set) return EnumSet.<E>copyOf((EnumSet<E>) (Object) set);
        if (other.isEmpty()) throw new IllegalArgumentException("Collection is empty");
        EnumSet<E> copy = EnumSet.<E>noneOf(other.iterator().next().getDeclaringClass());
        copy.addAll(other);
        return copy;
    }
    static <E extends Enum<E>> EnumSet<E> of(E first, E... rest) {
        EnumSet<E> set = EnumSet.<E>noneOf(first.getDeclaringClass());
        set.add(first);
        for (E e : rest) set.add(e);
        return set;
    }
    static <E extends Enum<E>> EnumSet<E> range(E from, E to) {
        if (from.compareTo(to) > 0) throw new IllegalArgumentException(from + " > " + to);
        EnumSet<E> set = EnumSet.<E>noneOf(from.getDeclaringClass());
        for (int i = from.ordinal(); i <= to.ordinal(); i++) set.isContained[i] = true;
        set.size = to.ordinal() - from.ordinal() + 1;
        return set;
    }
    // The position of an element, or -1 for anything that cannot be one.
    private int place(Object element) {
        if (!(element instanceof Enum<?> constant)) return -1;
        int place = constant.ordinal();
        return place < constants.length && constants[place] == element ? place : -1;
    }
    public int size() { return size; }
    public boolean contains(Object element) {
        int place = place(element);
        return place >= 0 && isContained[place];
    }
    public boolean add(E element) {
        int place = element.ordinal();
        if (isContained[place]) return false;
        isContained[place] = true;
        size++;
        return true;
    }
    public boolean remove(Object element) {
        int place = place(element);
        if (place < 0 || !isContained[place]) return false;
        isContained[place] = false;
        size--;
        return true;
    }
    public Iterator<E> iterator() {
        return new Iterator<E>() {
            private int next, returned = -1;
            public boolean hasNext() {
                while (next < isContained.length && !isContained[next]) next++;
                return next < isContained.length;
            }
            @SuppressWarnings("unchecked")
            public E next() {
                if (!hasNext()) throw new NoSuchElementException();
                returned = next++;
                return (E) constants[returned];
            }
            public void remove() {
                if (returned < 0) throw new IllegalStateException();
                EnumSet.this.remove(constants[returned]);
                returned = -1;
            }
        };
    }
}

// ---- Identifiers

class $Hex {
    static int digit(char c) {
        if (c >= '0' && c <= '9') return c - '0';
        int letter = c | 32;
        return c < 128 && letter >= 'a' && letter <= 'f' ? letter - 'a' + 10 : -1;
    }
}

final class UUID implements Comparable<UUID>, Serializable {
    private final long most, least;

    public UUID(long most, long least) {
        this.most = most;
        this.least = least;
    }
    static UUID randomUUID() {
        long most = $Clock.random(), least = $Clock.random();
        return new UUID(most & ~0xf000L | 0x4000, least & ~(3L << 62) | 1L << 63);
    }
    static UUID fromString(String name) {
        if (name.length() > 36) throw new IllegalArgumentException("UUID string too large");
        int[] ends = new int[5];
        int start = 0;
        for (int i = 0; i < 4; i++) {
            ends[i] = name.indexOf('-', start);
            if (ends[i] < 0) throw new IllegalArgumentException("Invalid UUID string: " + name);
            start = ends[i] + 1;
        }
        if (name.indexOf('-', start) >= 0) throw new IllegalArgumentException("Invalid UUID string: " + name);
        ends[4] = name.length();
        long[] parts = new long[5];
        start = 0;
        for (int i = 0; i < 5; i++) {
            parts[i] = parse(name.substring(start, ends[i]));
            start = ends[i] + 1;
        }
        return new UUID((parts[0] & 0xffffffffL) << 32 | (parts[1] & 0xffff) << 16 | parts[2] & 0xffff,
                (parts[3] & 0xffff) << 48 | parts[4] & 0xffffffffffffL);
    }
    private static long parse(String text) {
        if (text.isEmpty()) throw new NumberFormatException("");
        long value = 0;
        for (int i = 0; i < text.length(); i++) {
            int digit = $Hex.digit(text.charAt(i));
            if (digit < 0 || value >>> 59 != 0) throw new NumberFormatException("Error at index " + i + " in: \"" + text + "\"");
            value = value << 4 | digit;
        }
        return value;
    }
    public long getMostSignificantBits() { return most; }
    public long getLeastSignificantBits() { return least; }
    public int version() { return (int) (most >> 12) & 15; }
    public int variant() { return (int) (least >>> (int) (64 - (least >>> 62)) & least >> 63); }
    private static void add(StringBuilder text, long value, int digits) {
        for (int i = digits - 1; i >= 0; i--) text.append("0123456789abcdef".charAt((int) (value >>> i * 4) & 15));
    }
    public String toString() {
        StringBuilder text = new StringBuilder(36);
        add(text, most >>> 32, 8);
        text.append('-');
        add(text, most >>> 16, 4);
        text.append('-');
        add(text, most, 4);
        text.append('-');
        add(text, least >>> 48, 4);
        text.append('-');
        add(text, least, 12);
        return text.toString();
    }
    public int hashCode() {
        long both = most ^ least;
        return (int) (both >> 32) ^ (int) both;
    }
    public boolean equals(Object other) { return other instanceof UUID that && most == that.most && least == that.least; }
    public int compareTo(UUID other) {
        int comparison = Long.compare(most, other.most);
        return comparison != 0 ? comparison : Long.compare(least, other.least);
    }
}

class SecureRandom extends Random {
    public SecureRandom() { super(0); }
    // The numbers come from the operating system, so they do not depend on it.
    public void setSeed(long seed) { }
    protected int next(int bits) { return (int) ($Clock.random() >>> 64 - bits); }
}

// ---- Encodings

final class Charset implements Comparable<Charset> {
    private final String name;
    final int $kind;
    Charset(String name, int kind) {
        this.name = name;
        $kind = kind;
    }
    static Charset defaultCharset() { return StandardCharsets.UTF_8; }
    static Charset forName(String name) {
        switch ($Bytes.find(name)) {
            case 0: return StandardCharsets.UTF_8;
            case 1: return StandardCharsets.US_ASCII;
            case 2: return StandardCharsets.ISO_8859_1;
            case 3: return StandardCharsets.UTF_16;
            case 4: return StandardCharsets.UTF_16BE;
            default: return StandardCharsets.UTF_16LE;
        }
    }
    public String name() { return name; }
    public String displayName() { return name; }
    public String toString() { return name; }
    public int hashCode() { return name.hashCode(); }
    public boolean equals(Object other) { return this == other; }
    public int compareTo(Charset other) { return name.compareToIgnoreCase(other.name); }
}
final class StandardCharsets {
    static final Charset UTF_8 = new Charset("UTF-8", 0);
    static final Charset US_ASCII = new Charset("US-ASCII", 1);
    static final Charset ISO_8859_1 = new Charset("ISO-8859-1", 2);
    static final Charset UTF_16 = new Charset("UTF-16", 3);
    static final Charset UTF_16BE = new Charset("UTF-16BE", 4);
    static final Charset UTF_16LE = new Charset("UTF-16LE", 5);
}

// Text as bytes. The kinds of encodings are those of the constants above.
class $Bytes {
    static int find(String name) {
        switch (name.toUpperCase()) {
            case "UTF-8", "UTF8": return 0;
            case "US-ASCII", "ASCII": return 1;
            case "ISO-8859-1", "ISO8859_1", "ISO8859-1", "LATIN1": return 2;
            case "UTF-16", "UTF16", "UTF_16": return 3;
            case "UTF-16BE", "UTF_16BE": return 4;
            case "UTF-16LE", "UTF_16LE": return 5;
            default: throw new UnsupportedOperationException("not supported yet: the encoding " + name);
        }
    }
    static int kind(String name) throws UnsupportedEncodingException { return find(name); }

    static byte[] encode(String text, int kind) {
        int length = text.length(), count = 0;
        byte[] bytes = new byte[kind == 0 ? Math.multiplyExact(length, 3) : kind < 3 ? length : Math.addExact(Math.multiplyExact(length, 2), 2)];
        if (kind == 3 && length > 0) {
            bytes[count++] = (byte) 0xfe;
            bytes[count++] = (byte) 0xff;
        }
        for (int i = 0; i < length; i++) {
            char c = text.charAt(i);
            boolean isHalf = c >= 0xd800 && c <= 0xdfff;
            boolean isPair = c < 0xdc00 && isHalf && i + 1 < length && text.charAt(i + 1) >= 0xdc00 && text.charAt(i + 1) <= 0xdfff;
            if (kind >= 3) {
                int low = kind == 5 ? 0 : 8;
                if (isHalf && !isPair) c = 0xfffd;
                bytes[count++] = (byte) (c >> low);
                bytes[count++] = (byte) (c >> 8 - low);
                if (isPair) {
                    c = text.charAt(++i);
                    bytes[count++] = (byte) (c >> low);
                    bytes[count++] = (byte) (c >> 8 - low);
                }
            } else if (c < 0x80 || kind == 2 && c < 0x100) {
                bytes[count++] = (byte) c;
            } else if (kind != 0 || isHalf && !isPair) {
                bytes[count++] = '?';
                if (isPair) i++;
            } else if (c < 0x800) {
                bytes[count++] = (byte) (0xc0 | c >> 6);
                bytes[count++] = (byte) (0x80 | c & 63);
            } else if (!isPair) {
                bytes[count++] = (byte) (0xe0 | c >> 12);
                bytes[count++] = (byte) (0x80 | c >> 6 & 63);
                bytes[count++] = (byte) (0x80 | c & 63);
            } else {
                int character = text.codePointAt(i++);
                bytes[count++] = (byte) (0xf0 | character >> 18);
                bytes[count++] = (byte) (0x80 | character >> 12 & 63);
                bytes[count++] = (byte) (0x80 | character >> 6 & 63);
                bytes[count++] = (byte) (0x80 | character & 63);
            }
        }
        return count == bytes.length ? bytes : Arrays.copyOf(bytes, count);
    }

    // What `new String(...)` does with bytes.
    static String decode(byte[] bytes) { return decode(bytes, 0, bytes.length, 0); }
    static String decode(byte[] bytes, Charset encoding) { return decode(bytes, 0, bytes.length, encoding.$kind); }
    static String decode(byte[] bytes, String encoding) throws UnsupportedEncodingException { return decode(bytes, 0, bytes.length, find(encoding)); }
    static String decode(byte[] bytes, int start, int count) { return decode(bytes, start, count, 0); }
    static String decode(byte[] bytes, int start, int count, Charset encoding) { return decode(bytes, start, count, encoding.$kind); }
    static String decode(byte[] bytes, int start, int count, String encoding) throws UnsupportedEncodingException {
        return decode(bytes, start, count, find(encoding));
    }
    static String decode(byte[] bytes, int start, int count, int kind) {
        if (start < 0 || count < 0 || start > bytes.length - count) $Throw.part(start, count, bytes.length);
        char[] text = new char[count + 1];
        int length = 0, end = start + count, i = start;
        if (kind == 3) {
            kind = 4;
            if (count >= 2 && (bytes[i] == -2 && bytes[i + 1] == -1 || bytes[i] == -1 && bytes[i + 1] == -2)) {
                if (bytes[i] == -1) kind = 5;
                i += 2;
            }
        }
        while (i < end) {
            int first = bytes[i++] & 255;
            if (kind >= 4) {
                if (i == end) {
                    text[length++] = 0xfffd;
                    break;
                }
                int c = unit(first, bytes[i++], kind);
                if (c < 0xd800 || c > 0xdfff) {
                    text[length++] = (char) c;
                    continue;
                }
                if (c >= 0xdc00) {
                    text[length++] = 0xfffd;
                    continue;
                }
                if (end - i < 2) {
                    // The rest counts as one mistake.
                    text[length++] = 0xfffd;
                    break;
                }
                int low = unit(bytes[i] & 255, bytes[i + 1], kind);
                i += 2;
                if (low < 0xdc00 || low > 0xdfff) {
                    // Both count as one mistake.
                    text[length++] = 0xfffd;
                    continue;
                }
                text[length++] = (char) c;
                text[length++] = (char) low;
            } else if (first < 0x80 || kind == 2) {
                text[length++] = (char) first;
            } else if (kind == 1 || first < 0xc2 || first > 0xf4) {
                text[length++] = 0xfffd;
            } else {
                // Each part that could have been the beginning of a character counts as one mistake.
                int more = first < 0xe0 ? 1 : first < 0xf0 ? 2 : 3, value = first & 63 >> more;
                int least = first == 0xe0 ? 0xa0 : first == 0xf0 ? 0x90 : 0x80;
                int most = first == 0xf4 ? 0x8f : 0xbf;
                while (more > 0 && i < end && (bytes[i] & 255) >= least && (bytes[i] & 255) <= most) {
                    value = value << 6 | bytes[i++] & 63;
                    least = 0x80;
                    most = 0xbf;
                    more--;
                }
                // Halves of characters are not valid, but count as one mistake.
                if (more > 0 || value >= 0xd800 && value <= 0xdfff) {
                    text[length++] = 0xfffd;
                } else if (value < 0x10000) {
                    text[length++] = (char) value;
                } else {
                    text[length++] = (char) (0xd800 + (value - 0x10000 >> 10));
                    text[length++] = (char) (0xdc00 + (value & 0x3ff));
                }
            }
        }
        return $Text.from_part(text, 0, length);
    }
    private static int unit(int first, byte second, int kind) {
        return kind == 4 ? first << 8 | second & 255 : (second & 255) << 8 | first;
    }
}

class Base64 {
    static class Encoder {
        private final String digits;
        private final boolean isPadded;
        // How many characters a line has, or 0 for one line.
        private final int length;
        private final String separator;
        Encoder(String digits, boolean isPadded, int length, String separator) {
            this.digits = digits;
            this.isPadded = isPadded;
            this.length = length;
            this.separator = separator;
        }
        public Encoder withoutPadding() { return new Encoder(digits, false, length, separator); }
        public byte[] encode(byte[] source) { return encodeToString(source).getBytes(StandardCharsets.ISO_8859_1); }
        public String encodeToString(byte[] source) {
            StringBuilder text = new StringBuilder(source.length / 3 * 4 + 4);
            int inLine = 0;
            for (int i = 0; i < source.length; i += 3) {
                if (length > 0 && inLine == length) {
                    text.append(separator);
                    inLine = 0;
                }
                inLine += 4;
                int left = source.length - i;
                int bits = (source[i] & 255) << 16 | (left > 1 ? (source[i + 1] & 255) << 8 : 0) | (left > 2 ? source[i + 2] & 255 : 0);
                text.append(digits.charAt(bits >> 18)).append(digits.charAt(bits >> 12 & 63));
                if (left > 1) text.append(digits.charAt(bits >> 6 & 63)); else if (isPadded) text.append('=');
                if (left > 2) text.append(digits.charAt(bits & 63)); else if (isPadded) text.append('=');
            }
            return text.toString();
        }
    }
    static class Decoder {
        private final boolean isForAddresses, isMime;
        Decoder(boolean isForAddresses, boolean isMime) {
            this.isForAddresses = isForAddresses;
            this.isMime = isMime;
        }
        // The value of a digit, -2 for padding, or -1.
        private int digit(int c) {
            if (c >= 'A' && c <= 'Z') return c - 'A';
            if (c >= 'a' && c <= 'z') return c - 'a' + 26;
            if (c >= '0' && c <= '9') return c - '0' + 52;
            if (c == (isForAddresses ? '-' : '+')) return 62;
            if (c == (isForAddresses ? '_' : '/')) return 63;
            return c == '=' ? -2 : -1;
        }
        public byte[] decode(String source) { return decode(source.getBytes(StandardCharsets.ISO_8859_1)); }
        public byte[] decode(byte[] source) {
            int end = source.length, next = 0, count = 0, bits = 0, shift = 18;
            if (end == 0) return new byte[0];
            if (end < 2 && !isMime) {
                throw new IllegalArgumentException("Input byte[] should at least have 2 bytes for base64 bytes");
            }
            byte[] result = new byte[end / 4 * 3 + 3];
            while (next < end) {
                int digit = digit(source[next++] & 255);
                if (digit == -2) {
                    if (shift == 6 && (next == end || source[next++] != '=') || shift == 18) {
                        throw new IllegalArgumentException("Input byte array has wrong 4-byte ending unit");
                    }
                    break;
                }
                if (digit == -1) {
                    if (isMime) continue;
                    throw new IllegalArgumentException("Illegal base64 character " + Integer.toString(source[next - 1], 16));
                }
                bits |= digit << shift;
                shift -= 6;
                if (shift < 0) {
                    result[count++] = (byte) (bits >> 16);
                    result[count++] = (byte) (bits >> 8);
                    result[count++] = (byte) bits;
                    shift = 18;
                    bits = 0;
                }
            }
            if (shift == 12) throw new IllegalArgumentException("Last unit does not have enough valid bits");
            if (shift <= 6) result[count++] = (byte) (bits >> 16);
            if (shift == 0) result[count++] = (byte) (bits >> 8);
            while (next < end) {
                if (isMime && digit(source[next++] & 255) < 0) continue;
                throw new IllegalArgumentException("Input byte array has incorrect ending byte at " + next);
            }
            return Arrays.copyOf(result, count);
        }
    }
    private static final String LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    static Encoder getEncoder() { return new Encoder(LETTERS + "+/", true, 0, ""); }
    static Encoder getUrlEncoder() { return new Encoder(LETTERS + "-_", true, 0, ""); }
    static Encoder getMimeEncoder() { return new Encoder(LETTERS + "+/", true, 76, "\r\n"); }
    static Decoder getDecoder() { return new Decoder(false, false); }
    static Decoder getUrlDecoder() { return new Decoder(true, false); }
    static Decoder getMimeDecoder() { return new Decoder(false, true); }
}
