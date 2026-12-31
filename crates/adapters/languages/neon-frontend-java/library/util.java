// The part of java.util that NeonMulti provides, apart from the functional interfaces and
// exceptions in lang.java. This is our own code. It behaves like that of Java where programs
// can tell, which includes the order of the elements in hash tables.

// Must stay the first class. The compiler takes those from here on to be in java.util.
interface Iterator<E> {
    boolean hasNext();
    E next();
    default void remove() { throw new UnsupportedOperationException("remove"); }
    default void forEachRemaining(Consumer<? super E> action) { while (hasNext()) action.accept(next()); }
}

interface ListIterator<E> extends Iterator<E> {
    boolean hasPrevious();
    E previous();
    int nextIndex();
    int previousIndex();
    void set(E element);
    void add(E element);
}

interface Collection<E> extends Iterable<E> {
    int size();
    boolean isEmpty();
    boolean contains(Object element);
    boolean add(E element);
    boolean remove(Object element);
    boolean containsAll(Collection<?> other);
    boolean addAll(Collection<? extends E> other);
    boolean removeAll(Collection<?> other);
    boolean retainAll(Collection<?> other);
    void clear();
    Object[] toArray();
    <T> T[] toArray(T[] array);
    default <T> T[] toArray(IntFunction<T[]> create) { return toArray(create.apply(0)); }
    default Stream<E> stream() { return Stream.<E>$of(this, false); }
    default Stream<E> parallelStream() { return stream().parallel(); }
    default boolean removeIf(Predicate<? super E> condition) {
        Objects.requireNonNull(condition);
        boolean isChanged = false;
        for (Iterator<E> i = iterator(); i.hasNext(); ) {
            if (condition.test(i.next())) {
                i.remove();
                isChanged = true;
            }
        }
        return isChanged;
    }
}

// Collections with an order that can also be seen from the other end.
interface SequencedCollection<E> extends Collection<E> {
    SequencedCollection<E> reversed();
    default void addFirst(E element) { throw new UnsupportedOperationException(); }
    default void addLast(E element) { throw new UnsupportedOperationException(); }
    default E getFirst() { return iterator().next(); }
    default E getLast() { return reversed().iterator().next(); }
    default E removeFirst() {
        Iterator<E> i = iterator();
        E element = i.next();
        i.remove();
        return element;
    }
    default E removeLast() {
        Iterator<E> i = reversed().iterator();
        E element = i.next();
        i.remove();
        return element;
    }
}
interface SequencedSet<E> extends Set<E>, SequencedCollection<E> { SequencedSet<E> reversed(); }

abstract class AbstractCollection<E> implements Collection<E> {
    public abstract Iterator<E> iterator();
    public abstract int size();

    public boolean isEmpty() { return size() == 0; }
    public boolean add(E element) { throw new UnsupportedOperationException(); }
    public boolean contains(Object element) {
        for (E e : this) if (Objects.equals(element, e)) return true;
        return false;
    }
    public boolean remove(Object element) {
        for (Iterator<E> i = iterator(); i.hasNext(); ) {
            if (Objects.equals(element, i.next())) {
                i.remove();
                return true;
            }
        }
        return false;
    }
    public boolean containsAll(Collection<?> other) {
        for (Object e : other) if (!contains(e)) return false;
        return true;
    }
    public boolean addAll(Collection<? extends E> other) {
        boolean isChanged = false;
        for (E e : other) if (add(e)) isChanged = true;
        return isChanged;
    }
    public boolean removeAll(Collection<?> other) { return $keep(other, false); }
    public boolean retainAll(Collection<?> other) { return $keep(other, true); }
    boolean $keep(Collection<?> other, boolean isKept) {
        Objects.requireNonNull(other);
        boolean isChanged = false;
        for (Iterator<E> i = iterator(); i.hasNext(); ) {
            if (other.contains(i.next()) != isKept) {
                i.remove();
                isChanged = true;
            }
        }
        return isChanged;
    }
    public void clear() {
        for (Iterator<E> i = iterator(); i.hasNext(); ) {
            i.next();
            i.remove();
        }
    }
    public Object[] toArray() {
        Object[] array = new Object[size()];
        int i = 0;
        for (E e : this) array[i++] = e;
        return array;
    }
    @SuppressWarnings("unchecked")
    public <T> T[] toArray(T[] array) {
        int size = size(), i = 0;
        if (array.length < size) array = (T[]) $Type.new_like(array, size);
        for (E e : this) array[i++] = (T) (Object) e;
        if (array.length > size) array[size] = null;
        return array;
    }
    public String toString() {
        StringBuilder text = new StringBuilder("[");
        boolean isFirst = true;
        for (E e : this) {
            if (!isFirst) text.append(", ");
            isFirst = false;
            if (e == (Object) this) text.append("(this Collection)"); else text.append(e);
        }
        return text.append(']').toString();
    }
}

interface List<E> extends SequencedCollection<E> {
    E get(int index);
    E set(int index, E element);
    void add(int index, E element);
    E remove(int index);
    int indexOf(Object element);
    int lastIndexOf(Object element);
    boolean addAll(int index, Collection<? extends E> other);
    ListIterator<E> listIterator();
    ListIterator<E> listIterator(int index);
    List<E> subList(int start, int end);
    default void addFirst(E element) { add(0, element); }
    default void addLast(E element) { add(element); }
    default E getFirst() {
        if (isEmpty()) throw new NoSuchElementException();
        return get(0);
    }
    default E getLast() {
        if (isEmpty()) throw new NoSuchElementException();
        return get(size() - 1);
    }
    default E removeFirst() {
        if (isEmpty()) throw new NoSuchElementException();
        return remove(0);
    }
    default E removeLast() {
        if (isEmpty()) throw new NoSuchElementException();
        return remove(size() - 1);
    }
    default List<E> reversed() { return new $ReversedList<E>(this); }
    @SuppressWarnings("unchecked")
    default void sort(Comparator<? super E> order) {
        Object[] sorted = toArray();
        Arrays.sort(sorted, (Comparator) order);
        ListIterator<E> i = listIterator();
        for (Object e : sorted) {
            i.next();
            i.set((E) e);
        }
    }
    default void replaceAll(UnaryOperator<E> change) {
        Objects.requireNonNull(change);
        for (ListIterator<E> i = listIterator(); i.hasNext(); ) i.set(change.apply(i.next()));
    }

    static <E> List<E> of(E... elements) {
        Object[] copy = new Object[elements.length];
        for (int i = 0; i < copy.length; i++) copy[i] = Objects.requireNonNull(elements[i]);
        return new $FixedList<E>(copy, false);
    }
    static <E> List<E> copyOf(Collection<? extends E> other) {
        if (other instanceof $FixedList<?> fixed && !fixed.hasNulls) return (List<E>) other;
        return (List<E>) of(other.toArray());
    }
}

abstract class AbstractList<E> extends AbstractCollection<E> implements List<E> {
    protected int modCount;

    public abstract E get(int index);
    public E set(int index, E element) { throw new UnsupportedOperationException(); }
    public void add(int index, E element) { throw new UnsupportedOperationException(); }
    public E remove(int index) { throw new UnsupportedOperationException(); }
    public boolean add(E element) {
        add(size(), element);
        return true;
    }
    public boolean addAll(int index, Collection<? extends E> other) {
        $checkPosition(index, size());
        for (E e : other) add(index++, e);
        return !other.isEmpty();
    }
    public void clear() { $removeRange(0, size()); }
    void $removeRange(int start, int end) { for (int i = end - 1; i >= start; i--) remove(i); }

    public int indexOf(Object element) {
        int index = 0;
        for (E e : this) {
            if (Objects.equals(element, e)) return index;
            index++;
        }
        return -1;
    }
    public int lastIndexOf(Object element) {
        for (ListIterator<E> i = listIterator(size()); i.hasPrevious(); ) {
            if (Objects.equals(element, i.previous())) return i.nextIndex();
        }
        return -1;
    }
    public Iterator<E> iterator() { return new $ListIterator<E>(this, 0); }
    public ListIterator<E> listIterator() { return listIterator(0); }
    public ListIterator<E> listIterator(int index) {
        $checkPosition(index, size());
        return new $ListIterator<E>(this, index);
    }
    public List<E> subList(int start, int end) {
        if (start < 0) throw new IndexOutOfBoundsException("fromIndex = " + start);
        if (end > size()) throw new IndexOutOfBoundsException("toIndex = " + end);
        if (start > end) {
            throw new IllegalArgumentException("fromIndex(" + start + ") > toIndex(" + end + ")");
        }
        return new $SubList<E>(this, start, end - start);
    }
    public boolean equals(Object other) {
        if (other == this) return true;
        if (!(other instanceof List<?> list)) return false;
        Iterator<E> i = iterator();
        Iterator<?> k = list.iterator();
        while (i.hasNext() && k.hasNext()) if (!Objects.equals(i.next(), k.next())) return false;
        return !i.hasNext() && !k.hasNext();
    }
    public int hashCode() {
        int hash = 1;
        for (E e : this) hash = 31 * hash + Objects.hashCode(e);
        return hash;
    }

    static void $check(int index, int size) {
        if (index < 0 || index >= size) {
            throw new IndexOutOfBoundsException("Index " + index + " out of bounds for length " + size);
        }
    }
    static void $checkPosition(int index, int size) {
        if (index < 0 || index > size) {
            throw new IndexOutOfBoundsException("Index: " + index + ", Size: " + size);
        }
    }
}

class $ListIterator<E> implements ListIterator<E> {
    private final AbstractList<E> list;
    private int next, last = -1, expected;

    $ListIterator(AbstractList<E> list, int next) {
        this.list = list;
        this.next = next;
        expected = list.modCount;
    }
    private void check() { if (list.modCount != expected) throw new ConcurrentModificationException(); }
    public boolean hasNext() { return next != list.size(); }
    public boolean hasPrevious() { return next != 0; }
    public int nextIndex() { return next; }
    public int previousIndex() { return next - 1; }
    public E next() {
        check();
        if (next >= list.size()) throw new NoSuchElementException();
        last = next++;
        return list.get(last);
    }
    public E previous() {
        check();
        if (next <= 0) throw new NoSuchElementException();
        last = --next;
        return list.get(last);
    }
    public void remove() {
        if (last < 0) throw new IllegalStateException();
        check();
        list.remove(last);
        next = last;
        last = -1;
        expected = list.modCount;
    }
    public void set(E element) {
        if (last < 0) throw new IllegalStateException();
        check();
        list.set(last, element);
        expected = list.modCount;
    }
    public void add(E element) {
        check();
        list.add(next++, element);
        last = -1;
        expected = list.modCount;
    }
}

class $SubList<E> extends AbstractList<E> {
    private final AbstractList<E> list;
    private final int start;
    private int size;

    $SubList(AbstractList<E> list, int start, int size) {
        this.list = list;
        this.start = start;
        this.size = size;
        modCount = list.modCount;
    }
    private void check() { if (list.modCount != modCount) throw new ConcurrentModificationException(); }
    public int size() {
        check();
        return size;
    }
    public E get(int index) {
        $check(index, size);
        check();
        return list.get(start + index);
    }
    public E set(int index, E element) {
        $check(index, size);
        check();
        return list.set(start + index, element);
    }
    public void add(int index, E element) {
        $checkPosition(index, size);
        check();
        list.add(start + index, element);
        size++;
        modCount = list.modCount;
    }
    public E remove(int index) {
        $check(index, size);
        check();
        E removed = list.remove(start + index);
        size--;
        modCount = list.modCount;
        return removed;
    }
    void $removeRange(int from, int to) {
        check();
        list.$removeRange(start + from, start + to);
        size -= to - from;
        modCount = list.modCount;
    }
}

// Lists that cannot change their length, for `List.of` and `Arrays.asList`.
class $FixedList<E> extends AbstractList<E> {
    private final Object[] elements;
    final boolean hasNulls;

    $FixedList(Object[] elements, boolean isArray) {
        this.elements = elements;
        hasNulls = isArray;
    }
    public int size() { return elements.length; }
    @SuppressWarnings("unchecked")
    public E get(int index) {
        if (index < 0 || index >= elements.length) {
            if (!hasNulls && (elements.length == 1 || elements.length == 2)) {
                throw new IndexOutOfBoundsException("Index: " + index + " Size: " + elements.length);
            }
            $Throw.arrayIndex(index, elements.length);
        }
        return (E) elements[index];
    }
    public E set(int index, E element) {
        if (!hasNulls) throw new UnsupportedOperationException();
        E previous = get(index);
        elements[index] = element;
        return previous;
    }
    public boolean contains(Object element) { return indexOf(element) >= 0; }
    public int indexOf(Object element) {
        if (!hasNulls) Objects.requireNonNull(element);
        return super.indexOf(element);
    }
    public boolean add(E element) { throw new UnsupportedOperationException(); }
    public boolean remove(Object element) {
        if (!hasNulls) throw new UnsupportedOperationException();
        return super.remove(element);
    }
    public boolean addAll(Collection<? extends E> other) {
        if (!hasNulls) throw new UnsupportedOperationException();
        return super.addAll(other);
    }
    public boolean removeIf(Predicate<? super E> condition) {
        if (!hasNulls) throw new UnsupportedOperationException();
        return super.removeIf(condition);
    }
    public void sort(Comparator<? super E> order) {
        if (!hasNulls) throw new UnsupportedOperationException();
        Arrays.sort(elements, (Comparator) order);
    }
    public void clear() { if (!hasNulls || size() > 0) throw new UnsupportedOperationException(); }
}

class ArrayList<E> extends AbstractList<E> {
    private Object[] elements;
    private int size;

    public ArrayList() { elements = new Object[10]; }
    public ArrayList(int capacity) {
        if (capacity < 0) throw new IllegalArgumentException("Illegal Capacity: " + capacity);
        elements = new Object[capacity];
    }
    public ArrayList(Collection<? extends E> other) {
        elements = other.toArray();
        size = elements.length;
    }

    private void reserve(int added) {
        int needed = size + added;
        if (needed < 0) throw new OutOfMemoryError("Required length exceeds implementation limit");
        if (needed <= elements.length) return;
        Object[] larger = new Object[Math.max(needed, elements.length + (elements.length >> 1) + 1)];
        for (int i = 0; i < size; i++) larger[i] = elements[i];
        elements = larger;
    }
    public void ensureCapacity(int capacity) { if (capacity > size) reserve(capacity - size); }
    public void trimToSize() { modCount++; }

    public int size() { return size; }
    public boolean isEmpty() { return size == 0; }
    @SuppressWarnings("unchecked")
    public E get(int index) {
        $check(index, size);
        return (E) elements[index];
    }
    public E set(int index, E element) {
        E previous = get(index);
        elements[index] = element;
        return previous;
    }
    public boolean add(E element) {
        modCount++;
        if (size == elements.length) reserve(1);
        elements[size++] = element;
        return true;
    }
    public void add(int index, E element) {
        $checkPosition(index, size);
        modCount++;
        reserve(1);
        for (int i = size; i > index; i--) elements[i] = elements[i - 1];
        elements[index] = element;
        size++;
    }
    public E remove(int index) {
        E removed = get(index);
        $removeRange(index, index + 1);
        return removed;
    }
    public boolean remove(Object element) {
        int index = indexOf(element);
        if (index >= 0) $removeRange(index, index + 1);
        return index >= 0;
    }
    void $removeRange(int start, int end) {
        modCount++;
        for (int i = end; i < size; i++) elements[start + i - end] = elements[i];
        int rest = size - (end - start);
        for (int i = rest; i < size; i++) elements[i] = null;
        size = rest;
    }
    public boolean addAll(Collection<? extends E> other) { return addAll(size, other); }
    public boolean addAll(int index, Collection<? extends E> other) {
        $checkPosition(index, size);
        Object[] added = other.toArray();
        modCount++;
        reserve(added.length);
        for (int i = size - 1; i >= index; i--) elements[i + added.length] = elements[i];
        for (int i = 0; i < added.length; i++) elements[index + i] = added[i];
        size += added.length;
        return added.length > 0;
    }
    public boolean contains(Object element) { return indexOf(element) >= 0; }
    public int indexOf(Object element) {
        for (int i = 0; i < size; i++) if (Objects.equals(element, elements[i])) return i;
        return -1;
    }
    public int lastIndexOf(Object element) {
        for (int i = size - 1; i >= 0; i--) if (Objects.equals(element, elements[i])) return i;
        return -1;
    }
    public boolean removeIf(Predicate<? super E> condition) {
        Objects.requireNonNull(condition);
        int expected = modCount, end = size;
        boolean[] isRemoved = new boolean[end];
        int count = 0;
        for (int i = 0; i < end; i++) {
            if (condition.test(get(i))) {
                isRemoved[i] = true;
                count++;
            }
        }
        if (modCount != expected) throw new ConcurrentModificationException();
        if (count == 0) return false;
        int kept = 0;
        for (int i = 0; i < end; i++) if (!isRemoved[i]) elements[kept++] = elements[i];
        $removeRange(kept, end);
        return true;
    }
    boolean $keep(Collection<?> other, boolean isKept) {
        Objects.requireNonNull(other);
        return removeIf(e -> other.contains(e) != isKept);
    }
    public void forEach(Consumer<? super E> action) {
        Objects.requireNonNull(action);
        int expected = modCount, end = size;
        for (int i = 0; modCount == expected && i < end; i++) action.accept(get(i));
        if (modCount != expected) throw new ConcurrentModificationException();
    }
    public void replaceAll(UnaryOperator<E> change) {
        Objects.requireNonNull(change);
        int expected = modCount;
        for (int i = 0; modCount == expected && i < size; i++) elements[i] = change.apply(get(i));
        if (modCount != expected) throw new ConcurrentModificationException();
    }
    public void sort(Comparator<? super E> order) {
        int expected = modCount;
        Arrays.sort(elements, 0, size, (Comparator) order);
        if (modCount != expected) throw new ConcurrentModificationException();
        modCount++;
    }
    public Object[] toArray() {
        Object[] copy = new Object[size];
        for (int i = 0; i < size; i++) copy[i] = elements[i];
        return copy;
    }
}

interface Queue<E> extends Collection<E> {
    boolean offer(E element);
    E remove();
    E poll();
    E element();
    E peek();
}

interface Deque<E> extends Queue<E>, SequencedCollection<E> {
    default Deque<E> reversed() { return new $ReversedDeque<E>(this); }
    void addFirst(E element);
    void addLast(E element);
    boolean offerFirst(E element);
    boolean offerLast(E element);
    E removeFirst();
    E removeLast();
    E pollFirst();
    E pollLast();
    E getFirst();
    E getLast();
    E peekFirst();
    E peekLast();
    boolean removeFirstOccurrence(Object element);
    boolean removeLastOccurrence(Object element);
    void push(E element);
    E pop();
    Iterator<E> descendingIterator();
}

class LinkedList<E> extends AbstractList<E> implements Deque<E> {
    static class $Node<E> {
        E value;
        $Node<E> before, after;
        $Node(E value) { this.value = value; }
    }

    private $Node<E> first, last;
    private int size;

    public LinkedList() { }
    public LinkedList(Collection<? extends E> other) { addAll(other); }

    $Node<E> $node(int index) {
        $Node<E> node;
        if (index < size / 2) {
            node = first;
            for (int i = 0; i < index; i++) node = node.after;
        } else {
            node = last;
            for (int i = size - 1; i > index; i--) node = node.before;
        }
        return node;
    }
    void $insert(E element, $Node<E> after) {
        $Node<E> node = new $Node<E>(element), before = after == null ? last : after.before;
        node.before = before;
        node.after = after;
        if (before == null) first = node; else before.after = node;
        if (after == null) last = node; else after.before = node;
        size++;
        modCount++;
    }
    E $unlink($Node<E> node) {
        if (node.before == null) first = node.after; else node.before.after = node.after;
        if (node.after == null) last = node.before; else node.after.before = node.before;
        size--;
        modCount++;
        return node.value;
    }
    private E required($Node<E> node) {
        if (node == null) throw new NoSuchElementException();
        return node.value;
    }
    private static void check(int index, int size) {
        if (index < 0 || index >= size) {
            throw new IndexOutOfBoundsException("Index: " + index + ", Size: " + size);
        }
    }

    public int size() { return size; }
    public E get(int index) {
        check(index, size);
        return $node(index).value;
    }
    public E set(int index, E element) {
        check(index, size);
        $Node<E> node = $node(index);
        E previous = node.value;
        node.value = element;
        return previous;
    }
    public boolean add(E element) {
        $insert(element, null);
        return true;
    }
    public void add(int index, E element) {
        $checkPosition(index, size);
        $insert(element, index == size ? null : $node(index));
    }
    public boolean addAll(Collection<? extends E> other) { return addAll(size, other); }
    public boolean addAll(int index, Collection<? extends E> other) {
        $checkPosition(index, size);
        Object[] added = other.toArray();
        $Node<E> after = index == size ? null : $node(index);
        for (Object e : added) $insert((E) e, after);
        return added.length > 0;
    }
    public E remove(int index) {
        check(index, size);
        return $unlink($node(index));
    }
    public boolean remove(Object element) { return removeFirstOccurrence(element); }
    public void clear() {
        first = last = null;
        size = 0;
        modCount++;
    }
    public ListIterator<E> listIterator(int index) {
        $checkPosition(index, size);
        return new $LinkedIterator<E>(this, index == size ? null : $node(index), index);
    }
    public Iterator<E> iterator() { return listIterator(0); }
    public Iterator<E> descendingIterator() { return new $Descending<E>(listIterator(size)); }
    public LinkedList<E> reversed() { return new $ReversedLinkedList<E>(this); }
    $Node<E> $last() { return last; }

    public void addFirst(E element) { $insert(element, first); }
    public void addLast(E element) { $insert(element, null); }
    public boolean offer(E element) { return add(element); }
    public boolean offerFirst(E element) {
        addFirst(element);
        return true;
    }
    public boolean offerLast(E element) { return add(element); }
    public E getFirst() { return required(first); }
    public E getLast() { return required(last); }
    public E element() { return getFirst(); }
    public E peek() { return first == null ? null : first.value; }
    public E peekFirst() { return peek(); }
    public E peekLast() { return last == null ? null : last.value; }
    public E removeFirst() {
        required(first);
        return $unlink(first);
    }
    public E removeLast() {
        required(last);
        return $unlink(last);
    }
    public E remove() { return removeFirst(); }
    public E pop() { return removeFirst(); }
    public void push(E element) { addFirst(element); }
    public E poll() { return first == null ? null : $unlink(first); }
    public E pollFirst() { return poll(); }
    public E pollLast() { return last == null ? null : $unlink(last); }
    public boolean removeFirstOccurrence(Object element) {
        for ($Node<E> node = first; node != null; node = node.after) {
            if (Objects.equals(element, node.value)) {
                $unlink(node);
                return true;
            }
        }
        return false;
    }
    public boolean removeLastOccurrence(Object element) {
        for ($Node<E> node = last; node != null; node = node.before) {
            if (Objects.equals(element, node.value)) {
                $unlink(node);
                return true;
            }
        }
        return false;
    }
}

class $LinkedIterator<E> implements ListIterator<E> {
    private final LinkedList<E> list;
    private LinkedList.$Node<E> next, returned;
    private int index, expected;

    $LinkedIterator(LinkedList<E> list, LinkedList.$Node<E> next, int index) {
        this.list = list;
        this.next = next;
        this.index = index;
        expected = list.modCount;
    }
    private void check() { if (list.modCount != expected) throw new ConcurrentModificationException(); }
    public boolean hasNext() { return index < list.size(); }
    public boolean hasPrevious() { return index > 0; }
    public int nextIndex() { return index; }
    public int previousIndex() { return index - 1; }
    public E next() {
        check();
        if (!hasNext()) throw new NoSuchElementException();
        returned = next;
        next = next.after;
        index++;
        return returned.value;
    }
    public E previous() {
        check();
        if (!hasPrevious()) throw new NoSuchElementException();
        returned = next = next == null ? list.$last() : next.before;
        index--;
        return returned.value;
    }
    public void remove() {
        check();
        if (returned == null) throw new IllegalStateException();
        if (next == returned) next = returned.after; else index--;
        list.$unlink(returned);
        returned = null;
        expected++;
    }
    public void set(E element) {
        if (returned == null) throw new IllegalStateException();
        check();
        returned.value = element;
    }
    public void add(E element) {
        check();
        returned = null;
        list.$insert(element, next);
        index++;
        expected++;
    }
}

class $Descending<E> implements Iterator<E> {
    private final ListIterator<E> iterator;
    $Descending(ListIterator<E> iterator) { this.iterator = iterator; }
    public boolean hasNext() { return iterator.hasPrevious(); }
    public E next() { return iterator.previous(); }
    public void remove() { iterator.remove(); }
}

class ArrayDeque<E> extends AbstractCollection<E> implements Deque<E> {
    // A ring: the element at `position` is at `(first + position) & (elements.length - 1)`.
    private Object[] elements = new Object[16];
    private int first, size;

    public ArrayDeque() { }
    public ArrayDeque(int capacity) { }
    public ArrayDeque(Collection<? extends E> other) { addAll(other); }

    @SuppressWarnings("unchecked")
    E $get(int position) { return (E) elements[first + position & elements.length - 1]; }
    private void reserve() {
        if (size < elements.length) return;
        Object[] larger = new Object[size * 2];
        for (int i = 0; i < size; i++) larger[i] = $get(i);
        elements = larger;
        first = 0;
    }
    void $removeAt(int position) {
        for (int i = position; i < size - 1; i++) {
            elements[first + i & elements.length - 1] = elements[first + i + 1 & elements.length - 1];
        }
        elements[first + --size & elements.length - 1] = null;
    }
    private void required() { if (size == 0) throw new NoSuchElementException(); }

    public int size() { return size; }
    public void addFirst(E element) {
        Objects.requireNonNull(element);
        reserve();
        first = first - 1 & elements.length - 1;
        elements[first] = element;
        size++;
    }
    public void addLast(E element) {
        Objects.requireNonNull(element);
        reserve();
        elements[first + size++ & elements.length - 1] = element;
    }
    public E pollFirst() {
        if (size == 0) return null;
        E removed = $get(0);
        elements[first] = null;
        first = first + 1 & elements.length - 1;
        size--;
        return removed;
    }
    public E pollLast() {
        if (size == 0) return null;
        E removed = $get(size - 1);
        elements[first + --size & elements.length - 1] = null;
        return removed;
    }
    public E peekFirst() { return size == 0 ? null : $get(0); }
    public E peekLast() { return size == 0 ? null : $get(size - 1); }
    public boolean add(E element) {
        addLast(element);
        return true;
    }
    public boolean offer(E element) { return add(element); }
    public boolean offerLast(E element) { return add(element); }
    public boolean offerFirst(E element) {
        addFirst(element);
        return true;
    }
    public E removeFirst() {
        required();
        return pollFirst();
    }
    public E removeLast() {
        required();
        return pollLast();
    }
    public E getFirst() {
        required();
        return $get(0);
    }
    public E getLast() {
        required();
        return $get(size - 1);
    }
    public E remove() { return removeFirst(); }
    public E pop() { return removeFirst(); }
    public void push(E element) { addFirst(element); }
    public E poll() { return pollFirst(); }
    public E element() { return getFirst(); }
    public E peek() { return peekFirst(); }
    public boolean remove(Object element) { return removeFirstOccurrence(element); }
    public boolean removeFirstOccurrence(Object element) {
        for (int i = 0; i < size; i++) {
            if ($get(i).equals(element)) {
                $removeAt(i);
                return true;
            }
        }
        return false;
    }
    public boolean removeLastOccurrence(Object element) {
        for (int i = size - 1; i >= 0; i--) {
            if ($get(i).equals(element)) {
                $removeAt(i);
                return true;
            }
        }
        return false;
    }
    public void clear() {
        elements = new Object[16];
        first = size = 0;
    }
    public Iterator<E> iterator() { return new $DequeIterator<E>(this, false); }
    public Iterator<E> descendingIterator() { return new $DequeIterator<E>(this, true); }
}

class $DequeIterator<E> implements Iterator<E> {
    private final ArrayDeque<E> deque;
    private final boolean isDescending;
    private int next, last = -1, rest;

    $DequeIterator(ArrayDeque<E> deque, boolean isDescending) {
        this.deque = deque;
        this.isDescending = isDescending;
        rest = deque.size();
        next = isDescending ? rest - 1 : 0;
    }
    public boolean hasNext() { return rest > 0; }
    public E next() {
        if (rest <= 0) throw new NoSuchElementException();
        if (next >= deque.size()) throw new ConcurrentModificationException();
        last = next;
        next += isDescending ? -1 : 1;
        rest--;
        return deque.$get(last);
    }
    public void remove() {
        if (last < 0) throw new IllegalStateException();
        deque.$removeAt(last);
        if (!isDescending) next--;
        last = -1;
    }
}

class Stack<E> extends Vector<E> {
    public Stack() { }
    public E push(E element) {
        add(element);
        return element;
    }
    public synchronized E peek() {
        if (size() == 0) throw new EmptyStackException();
        return get(size() - 1);
    }
    public synchronized E pop() {
        E top = peek();
        remove(size() - 1);
        return top;
    }
    public boolean empty() { return size() == 0; }
    public synchronized int search(Object element) {
        int index = lastIndexOf(element);
        return index < 0 ? -1 : size() - index;
    }
}

class PriorityQueue<E> extends AbstractCollection<E> implements Queue<E> {
    // Each element comes before those at twice its position plus one or two.
    private Object[] elements;
    private int size;
    int $changes;
    private final Comparator<? super E> order;

    public PriorityQueue() { this(11, null); }
    public PriorityQueue(int capacity) { this(capacity, null); }
    public PriorityQueue(Comparator<? super E> order) { this(11, order); }
    public PriorityQueue(int capacity, Comparator<? super E> order) {
        if (capacity < 1) throw new IllegalArgumentException();
        elements = new Object[capacity];
        this.order = order;
    }
    public PriorityQueue(Collection<? extends E> other) {
        this(Math.max(1, other.size()), null);
        for (Object e : other) elements[size++] = Objects.requireNonNull(e);
        for (int i = (size >>> 1) - 1; i >= 0; i--) down(i, $get(i));
    }

    public Comparator<? super E> comparator() { return order; }
    @SuppressWarnings("unchecked")
    E $get(int index) { return (E) elements[index]; }
    @SuppressWarnings("unchecked")
    private int compare(E a, E b) {
        return order != null ? order.compare(a, b) : ((Comparable<? super E>) a).compareTo(b);
    }
    private void up(int index, E element) {
        while (index > 0) {
            int parent = index - 1 >>> 1;
            if (compare(element, $get(parent)) >= 0) break;
            elements[index] = elements[parent];
            index = parent;
        }
        elements[index] = element;
    }
    private void down(int index, E element) {
        int half = size >>> 1;
        while (index < half) {
            int child = 2 * index + 1;
            if (child + 1 < size && compare($get(child), $get(child + 1)) > 0) child++;
            if (compare(element, $get(child)) <= 0) break;
            elements[index] = elements[child];
            index = child;
        }
        elements[index] = element;
    }

    public int size() { return size; }
    public boolean add(E element) { return offer(element); }
    public boolean offer(E element) {
        Objects.requireNonNull(element);
        $changes++;
        if (size == elements.length) {
            Object[] larger = new Object[size * 2 + 2];
            for (int i = 0; i < size; i++) larger[i] = elements[i];
            elements = larger;
        }
        if (size == 0) compare(element, element);
        up(size++, element);
        return true;
    }
    public E peek() { return $get(0); }
    public E element() {
        if (size == 0) throw new NoSuchElementException();
        return peek();
    }
    public E remove() {
        if (size == 0) throw new NoSuchElementException();
        return poll();
    }
    public E poll() {
        if (size == 0) return null;
        $changes++;
        E result = $get(0), moved = $get(--size);
        elements[size] = null;
        if (size > 0) down(0, moved);
        return result;
    }
    // Returns whether the element that took the place moved in front of it.
    boolean $removeAt(int index) {
        $changes++;
        E moved = $get(--size);
        elements[size] = null;
        if (index == size) return false;
        down(index, moved);
        if (elements[index] != moved) return false;
        up(index, moved);
        return elements[index] != moved;
    }
    private int indexOf(Object element) {
        if (element != null) for (int i = 0; i < size; i++) if (element.equals(elements[i])) return i;
        return -1;
    }
    public boolean contains(Object element) { return indexOf(element) >= 0; }
    public boolean remove(Object element) {
        int index = indexOf(element);
        if (index >= 0) $removeAt(index);
        return index >= 0;
    }
    public void clear() {
        $changes++;
        for (int i = 0; i < size; i++) elements[i] = null;
        size = 0;
    }
    public Iterator<E> iterator() { return new $QueueIterator<E>(this); }
}

class $QueueIterator<E> implements Iterator<E> {
    private final PriorityQueue<E> queue;
    // Elements that a removal moved to the part that has been visited.
    private ArrayDeque<E> moved;
    private E returned;
    private int next, last = -1, expected;

    $QueueIterator(PriorityQueue<E> queue) {
        this.queue = queue;
        expected = queue.$changes;
    }
    public boolean hasNext() { return next < queue.size() || moved != null && !moved.isEmpty(); }
    public E next() {
        if (queue.$changes != expected) throw new ConcurrentModificationException();
        if (next < queue.size()) return queue.$get(last = next++);
        last = -1;
        if (moved != null) {
            returned = moved.poll();
            if (returned != null) return returned;
        }
        throw new NoSuchElementException();
    }
    public void remove() {
        if (queue.$changes != expected) throw new ConcurrentModificationException();
        if (last >= 0) {
            E end = queue.$get(queue.size() - 1);
            if (queue.$removeAt(last)) {
                if (moved == null) moved = new ArrayDeque<E>();
                moved.add(end);
            } else {
                next--;
            }
            last = -1;
        } else if (returned != null) {
            for (int i = 0; i < queue.size(); i++) {
                if (queue.$get(i) == returned) {
                    queue.$removeAt(i);
                    break;
                }
            }
            returned = null;
        } else {
            throw new IllegalStateException();
        }
        expected = queue.$changes;
    }
}

interface SequencedMap<K, V> extends Map<K, V> {
    SequencedMap<K, V> reversed();
    private static <K, V> Map.Entry<K, V> $next(Iterator<Map.Entry<K, V>> i, boolean isRemoved) {
        if (!i.hasNext()) return null;
        Map.Entry<K, V> e = i.next(), copy = new $HeldEntry<K, V>(e.getKey(), e.getValue());
        if (isRemoved) i.remove();
        return copy;
    }
    default Map.Entry<K, V> firstEntry() { return SequencedMap.<K, V>$next(entrySet().iterator(), false); }
    default Map.Entry<K, V> lastEntry() { return SequencedMap.<K, V>$next(reversed().entrySet().iterator(), false); }
    default Map.Entry<K, V> pollFirstEntry() { return SequencedMap.<K, V>$next(entrySet().iterator(), true); }
    default Map.Entry<K, V> pollLastEntry() { return SequencedMap.<K, V>$next(reversed().entrySet().iterator(), true); }
    default V putFirst(K key, V value) { throw new UnsupportedOperationException(); }
    default V putLast(K key, V value) { throw new UnsupportedOperationException(); }
    default SequencedSet<K> sequencedKeySet() { return new $SequencedKeys<K, V>(this); }
    default SequencedCollection<V> sequencedValues() { return new $SequencedValues<K, V>(this); }
    default SequencedSet<Map.Entry<K, V>> sequencedEntrySet() { return new $SequencedEntries<K, V>(this); }
}

interface Map<K, V> {
    interface Entry<K, V> {
        K getKey();
        V getValue();
        V setValue(V value);
        static <K extends Comparable<? super K>, V> Comparator<Map.Entry<K, V>> comparingByKey() {
            return (a, b) -> a.getKey().compareTo(b.getKey());
        }
        static <K, V extends Comparable<? super V>> Comparator<Map.Entry<K, V>> comparingByValue() {
            return (a, b) -> a.getValue().compareTo(b.getValue());
        }
        static <K, V> Comparator<Map.Entry<K, V>> comparingByKey(Comparator<? super K> order) {
            return (a, b) -> order.compare(a.getKey(), b.getKey());
        }
        static <K, V> Comparator<Map.Entry<K, V>> comparingByValue(Comparator<? super V> order) {
            return (a, b) -> order.compare(a.getValue(), b.getValue());
        }
    }

    int size();
    boolean isEmpty();
    boolean containsKey(Object key);
    boolean containsValue(Object value);
    V get(Object key);
    V put(K key, V value);
    V remove(Object key);
    void putAll(Map<? extends K, ? extends V> other);
    void clear();
    Set<K> keySet();
    Collection<V> values();
    Set<Map.Entry<K, V>> entrySet();

    default V getOrDefault(Object key, V other) {
        V value = get(key);
        return value != null || containsKey(key) ? value : other;
    }
    default void forEach(BiConsumer<? super K, ? super V> action) {
        Objects.requireNonNull(action);
        for (Map.Entry<K, V> e : entrySet()) action.accept(e.getKey(), e.getValue());
    }
    default void replaceAll(BiFunction<? super K, ? super V, ? extends V> change) {
        Objects.requireNonNull(change);
        for (Map.Entry<K, V> e : entrySet()) e.setValue(change.apply(e.getKey(), e.getValue()));
    }
    default V putIfAbsent(K key, V value) {
        V previous = get(key);
        if (previous == null) put(key, value);
        return previous;
    }
    default boolean remove(Object key, Object value) {
        V current = get(key);
        if (!Objects.equals(current, value) || current == null && !containsKey(key)) return false;
        remove(key);
        return true;
    }
    default boolean replace(K key, V previous, V value) {
        V current = get(key);
        if (!Objects.equals(current, previous) || current == null && !containsKey(key)) return false;
        put(key, value);
        return true;
    }
    default V replace(K key, V value) {
        V current = get(key);
        return current != null || containsKey(key) ? put(key, value) : current;
    }
    default V computeIfAbsent(K key, Function<? super K, ? extends V> create) {
        Objects.requireNonNull(create);
        $prepare();
        V value = get(key);
        if (value == null) {
            int changes = $changes();
            value = create.apply(key);
            if ($changes() != changes) throw new ConcurrentModificationException();
            if (value != null) $store(key, value);
        }
        return value;
    }
    default V computeIfPresent(K key, BiFunction<? super K, ? super V, ? extends V> change) {
        Objects.requireNonNull(change);
        V previous = get(key);
        return previous == null ? null : $store(key, change.apply(key, previous));
    }
    default V compute(K key, BiFunction<? super K, ? super V, ? extends V> change) {
        Objects.requireNonNull(change);
        $prepare();
        int changes = $changes();
        V value = change.apply(key, get(key));
        if ($changes() != changes) throw new ConcurrentModificationException();
        return $store(key, value);
    }
    default V merge(K key, V value, BiFunction<? super V, ? super V, ? extends V> join) {
        Objects.requireNonNull(join);
        Objects.requireNonNull(value);
        $prepare();
        V previous = get(key);
        int changes = $changes();
        V result = previous == null ? value : join.apply(previous, value);
        if ($changes() != changes) throw new ConcurrentModificationException();
        return $store(key, result);
    }
    // Runs before a function decides what to store.
    default void $prepare() { }
    // How often keys were added or removed, if the map counts that.
    default int $changes() { return 0; }
    default V $store(K key, V value) {
        if (value != null) put(key, value); else remove(key);
        return value;
    }

    static <K, V> Map.Entry<K, V> entry(K key, V value) {
        return new $Entry<K, V>(Objects.requireNonNull(key), Objects.requireNonNull(value), true);
    }
    static <K, V> Map<K, V> ofEntries(Map.Entry<? extends K, ? extends V>... entries) {
        $FixedMap<K, V> map = new $FixedMap<K, V>();
        for (Map.Entry<? extends K, ? extends V> e : entries) map.$add(e.getKey(), e.getValue());
        return map;
    }
    static <K, V> Map<K, V> copyOf(Map<? extends K, ? extends V> other) {
        if (other instanceof $FixedMap<?, ?>) return (Map<K, V>) other;
        $FixedMap<K, V> map = new $FixedMap<K, V>();
        for (Map.Entry<? extends K, ? extends V> e : other.entrySet()) map.$add(e.getKey(), e.getValue());
        return map;
    }
    static <K, V> Map<K, V> of() { return new $FixedMap<K, V>(); }
    static <K, V> Map<K, V> of(K k1, V v1) {
        $FixedMap<K, V> map = new $FixedMap<K, V>();
        map.$add(k1, v1);
        return map;
    }
    static <K, V> Map<K, V> of(K k1, V v1, K k2, V v2) {
        $FixedMap<K, V> map = new $FixedMap<K, V>();
        map.$add(k1, v1); map.$add(k2, v2);
        return map;
    }
    static <K, V> Map<K, V> of(K k1, V v1, K k2, V v2, K k3, V v3) {
        $FixedMap<K, V> map = new $FixedMap<K, V>();
        map.$add(k1, v1); map.$add(k2, v2); map.$add(k3, v3);
        return map;
    }
    static <K, V> Map<K, V> of(K k1, V v1, K k2, V v2, K k3, V v3, K k4, V v4) {
        $FixedMap<K, V> map = new $FixedMap<K, V>();
        map.$add(k1, v1); map.$add(k2, v2); map.$add(k3, v3); map.$add(k4, v4);
        return map;
    }
    static <K, V> Map<K, V> of(K k1, V v1, K k2, V v2, K k3, V v3, K k4, V v4, K k5, V v5) {
        $FixedMap<K, V> map = new $FixedMap<K, V>();
        map.$add(k1, v1); map.$add(k2, v2); map.$add(k3, v3); map.$add(k4, v4); map.$add(k5, v5);
        return map;
    }
    static <K, V> Map<K, V> of(K k1, V v1, K k2, V v2, K k3, V v3, K k4, V v4, K k5, V v5, K k6, V v6) {
        $FixedMap<K, V> map = new $FixedMap<K, V>();
        map.$add(k1, v1); map.$add(k2, v2); map.$add(k3, v3); map.$add(k4, v4); map.$add(k5, v5); map.$add(k6, v6);
        return map;
    }
    static <K, V> Map<K, V> of(K k1, V v1, K k2, V v2, K k3, V v3, K k4, V v4, K k5, V v5, K k6, V v6, K k7, V v7) {
        $FixedMap<K, V> map = new $FixedMap<K, V>();
        map.$add(k1, v1); map.$add(k2, v2); map.$add(k3, v3); map.$add(k4, v4); map.$add(k5, v5); map.$add(k6, v6); map.$add(k7, v7);
        return map;
    }
    static <K, V> Map<K, V> of(K k1, V v1, K k2, V v2, K k3, V v3, K k4, V v4, K k5, V v5, K k6, V v6, K k7, V v7, K k8, V v8) {
        $FixedMap<K, V> map = new $FixedMap<K, V>();
        map.$add(k1, v1); map.$add(k2, v2); map.$add(k3, v3); map.$add(k4, v4); map.$add(k5, v5); map.$add(k6, v6); map.$add(k7, v7); map.$add(k8, v8);
        return map;
    }
    static <K, V> Map<K, V> of(K k1, V v1, K k2, V v2, K k3, V v3, K k4, V v4, K k5, V v5, K k6, V v6, K k7, V v7, K k8, V v8, K k9, V v9) {
        $FixedMap<K, V> map = new $FixedMap<K, V>();
        map.$add(k1, v1); map.$add(k2, v2); map.$add(k3, v3); map.$add(k4, v4); map.$add(k5, v5); map.$add(k6, v6); map.$add(k7, v7); map.$add(k8, v8); map.$add(k9, v9);
        return map;
    }
    static <K, V> Map<K, V> of(K k1, V v1, K k2, V v2, K k3, V v3, K k4, V v4, K k5, V v5, K k6, V v6, K k7, V v7, K k8, V v8, K k9, V v9, K k10, V v10) {
        $FixedMap<K, V> map = new $FixedMap<K, V>();
        map.$add(k1, v1); map.$add(k2, v2); map.$add(k3, v3); map.$add(k4, v4); map.$add(k5, v5); map.$add(k6, v6); map.$add(k7, v7); map.$add(k8, v8); map.$add(k9, v9); map.$add(k10, v10);
        return map;
    }
}

class $HeldEntry<K, V> extends $Entry<K, V> {
    $HeldEntry(K key, V value) { super(key, value, true); }
    public V setValue(V value) { throw new UnsupportedOperationException("not supported"); }
}
class $Entry<K, V> implements Map.Entry<K, V> {
    private final K key;
    V $value;
    private final boolean isFixed;

    $Entry(K key, V value, boolean isFixed) {
        this.key = key;
        this.$value = value;
        this.isFixed = isFixed;
    }
    public K getKey() { return key; }
    public V getValue() { return $value; }
    public V setValue(V value) {
        if (isFixed) throw new UnsupportedOperationException(isFixed ? null : "");
        V previous = $value;
        $value = value;
        return previous;
    }
    public boolean equals(Object other) {
        return other instanceof Map.Entry<?, ?> e && Objects.equals(key, e.getKey())
                && Objects.equals($value, e.getValue());
    }
    public int hashCode() { return Objects.hashCode(key) ^ Objects.hashCode($value); }
    public String toString() { return key + "=" + $value; }
}

abstract class AbstractMap<K, V> implements Map<K, V> {
    static class SimpleEntry<K, V> extends $Entry<K, V> {
        public SimpleEntry(K key, V value) { super(key, value, false); }
    }
    static class SimpleImmutableEntry<K, V> extends $Entry<K, V> {
        public SimpleImmutableEntry(K key, V value) { super(key, value, true); }
    }

    public abstract Set<Map.Entry<K, V>> entrySet();
    public int size() { return entrySet().size(); }
    public boolean isEmpty() { return size() == 0; }
    public V put(K key, V value) { throw new UnsupportedOperationException(); }
    Map.Entry<K, V> $find(Object key) {
        for (Map.Entry<K, V> e : entrySet()) if (Objects.equals(key, e.getKey())) return e;
        return null;
    }
    public V get(Object key) {
        Map.Entry<K, V> e = $find(key);
        return e == null ? null : e.getValue();
    }
    public boolean containsKey(Object key) { return $find(key) != null; }
    public boolean containsValue(Object value) {
        for (Map.Entry<K, V> e : entrySet()) if (Objects.equals(value, e.getValue())) return true;
        return false;
    }
    public V remove(Object key) {
        for (Iterator<Map.Entry<K, V>> i = entrySet().iterator(); i.hasNext(); ) {
            Map.Entry<K, V> e = i.next();
            if (Objects.equals(key, e.getKey())) {
                V value = e.getValue();
                i.remove();
                return value;
            }
        }
        return null;
    }
    public void putAll(Map<? extends K, ? extends V> other) {
        for (Map.Entry<? extends K, ? extends V> e : other.entrySet()) put(e.getKey(), e.getValue());
    }
    public void clear() { entrySet().clear(); }
    public Set<K> keySet() { return new $Keys<K, V>(this); }
    public Collection<V> values() { return new $Values<K, V>(this); }
    public boolean equals(Object other) {
        if (other == this) return true;
        if (!(other instanceof Map<?, ?> map) || map.size() != size()) return false;
        for (Map.Entry<K, V> e : entrySet()) {
            Object value = map.get(e.getKey());
            if (!Objects.equals(e.getValue(), value)) return false;
            if (value == null && !map.containsKey(e.getKey())) return false;
        }
        return true;
    }
    public int hashCode() {
        int hash = 0;
        for (Map.Entry<K, V> e : entrySet()) hash += e.hashCode();
        return hash;
    }
    public String toString() {
        StringBuilder text = new StringBuilder("{");
        boolean isFirst = true;
        for (Map.Entry<K, V> e : entrySet()) {
            if (!isFirst) text.append(", ");
            isFirst = false;
            K key = e.getKey();
            V value = e.getValue();
            if (key == (Object) this) text.append("(this Map)"); else text.append(key);
            text.append('=');
            if (value == (Object) this) text.append("(this Map)"); else text.append(value);
        }
        return text.append('}').toString();
    }
}

class $KeyIterator<K, V> implements Iterator<K> {
    private final Iterator<Map.Entry<K, V>> entries;
    $KeyIterator(Iterator<Map.Entry<K, V>> entries) { this.entries = entries; }
    public boolean hasNext() { return entries.hasNext(); }
    public K next() { return entries.next().getKey(); }
    public void remove() { entries.remove(); }
}

class $ValueIterator<K, V> implements Iterator<V> {
    private final Iterator<Map.Entry<K, V>> entries;
    $ValueIterator(Iterator<Map.Entry<K, V>> entries) { this.entries = entries; }
    public boolean hasNext() { return entries.hasNext(); }
    public V next() { return entries.next().getValue(); }
    public void remove() { entries.remove(); }
}

class $Keys<K, V> extends AbstractSet<K> {
    private final Map<K, V> map;
    $Keys(Map<K, V> map) { this.map = map; }
    public int size() { return map.size(); }
    public boolean contains(Object key) { return map.containsKey(key); }
    public boolean remove(Object key) {
        if (!map.containsKey(key)) return false;
        map.remove(key);
        return true;
    }
    public void clear() { map.clear(); }
    public Iterator<K> iterator() { return new $KeyIterator<K, V>(map.entrySet().iterator()); }
}

class $Values<K, V> extends AbstractCollection<V> {
    private final Map<K, V> map;
    $Values(Map<K, V> map) { this.map = map; }
    public int size() { return map.size(); }
    public boolean contains(Object value) { return map.containsValue(value); }
    public void clear() { map.clear(); }
    public Iterator<V> iterator() { return new $ValueIterator<K, V>(map.entrySet().iterator()); }
}

interface Set<E> extends Collection<E> {
    static <E> Set<E> of(E... elements) {
        $FixedMap<E, Boolean> map = new $FixedMap<E, Boolean>();
        for (E e : elements) {
            if (map.containsKey(Objects.requireNonNull(e))) {
                throw new IllegalArgumentException("duplicate element: " + e);
            }
            map.$add(e, true);
        }
        return new $FixedSet<E>(map);
    }
    static <E> Set<E> copyOf(Collection<? extends E> other) {
        if (other instanceof $FixedSet<?>) return (Set<E>) other;
        $FixedMap<E, Boolean> map = new $FixedMap<E, Boolean>();
        for (E e : other) if (!map.containsKey(Objects.requireNonNull(e))) map.$add(e, true);
        return new $FixedSet<E>(map);
    }
}

abstract class AbstractSet<E> extends AbstractCollection<E> implements Set<E> {
    public boolean equals(Object other) {
        return other == this || other instanceof Set<?> set && set.size() == size() && containsAll(set);
    }
    public int hashCode() {
        int hash = 0;
        for (E e : this) hash += Objects.hashCode(e);
        return hash;
    }
    public boolean removeAll(Collection<?> other) {
        if (size() <= other.size()) return super.removeAll(other);
        boolean isChanged = false;
        for (Object e : other) if (remove(e)) isChanged = true;
        return isChanged;
    }
}

class HashMap<K, V> extends AbstractMap<K, V> {
    // `before` and `after` are for LinkedHashMap.
    static class $Node<K, V> extends $Entry<K, V> {
        final int hash;
        $Node<K, V> next, before, after;
        $Node(int hash, K key, V value) {
            super(key, value, false);
            this.hash = hash;
        }
    }

    private $Node<K, V>[] table;
    private int size, limit;
    int $changes;
    private final float loadFactor;

    public HashMap() { loadFactor = 0.75f; }
    public HashMap(int capacity) { this(capacity, 0.75f); }
    public HashMap(int capacity, float loadFactor) {
        if (capacity < 0) throw new IllegalArgumentException("Illegal initial capacity: " + capacity);
        if (loadFactor <= 0 || Float.isNaN(loadFactor)) {
            throw new IllegalArgumentException("Illegal load factor: " + loadFactor);
        }
        this.loadFactor = loadFactor;
        limit = sizeFor(capacity);
    }
    public HashMap(Map<? extends K, ? extends V> other) {
        loadFactor = 0.75f;
        putAll(other);
    }

    private static int sizeFor(int capacity) {
        int size = 1;
        while (size < capacity && size < 1 << 30) size <<= 1;
        return size;
    }
    // The upper half influences the position as well.
    private static int spread(Object key) {
        int hash = key == null ? 0 : key.hashCode();
        return hash ^ hash >>> 16;
    }
    @SuppressWarnings("unchecked")
    private void resize() {
        // Without a table, the limit is the size that it should get.
        int count = table != null ? table.length * 2 : limit > 0 ? limit : 16;
        if (count > 1 << 30 || count < 0) {
            limit = Integer.MAX_VALUE;
            return;
        }
        $Node<K, V>[] old = table;
        table = ($Node<K, V>[]) new $Node[count];
        limit = (int) Math.min(count * loadFactor, Integer.MAX_VALUE);
        if (old == null) return;
        // The nodes of each place keep their order, which decides that of iteration.
        for ($Node<K, V> first : old) {
            $Node<K, V> low = null, high = null;
            for ($Node<K, V> node = first; node != null; ) {
                $Node<K, V> next = node.next;
                node.next = null;
                int index = node.hash & count - 1;
                if (index < old.length) {
                    if (low == null) table[index] = node; else low.next = node;
                    low = node;
                } else {
                    if (high == null) table[index] = node; else high.next = node;
                    high = node;
                }
                node = next;
            }
        }
    }
    $Node<K, V> $first(int from) {
        if (table != null) for (int i = from; i < table.length; i++) if (table[i] != null) return table[i];
        return null;
    }
    $Node<K, V> $following($Node<K, V> node) {
        return node.next != null ? node.next : $first((node.hash & table.length - 1) + 1);
    }

    Map.Entry<K, V> $find(Object key) {
        if (table == null) return null;
        int hash = spread(key);
        for ($Node<K, V> node = table[hash & table.length - 1]; node != null; node = node.next) {
            if (node.hash == hash) {
                K other = node.getKey();
                if (other == key || key != null && key.equals(other)) return node;
            }
        }
        return null;
    }
    // What LinkedHashMap does in addition.
    void $added($Node<K, V> node) { }
    void $inserted() { }
    void $used($Node<K, V> node) { }
    void $removed($Node<K, V> node) { }

    public int size() { return size; }
    int $changes() { return $changes; }
    public V put(K key, V value) {
        $Node<K, V> found = ($Node<K, V>) $find(key);
        if (found != null) {
            V previous = found.setValue(value);
            $used(found);
            return previous;
        }
        if (table == null) resize();
        return $insert(key, value, false);
    }
    void $prepare() { if (table == null || size > limit) resize(); }
    // Unlike `put`, the methods that compute a value add it in front of others, and leave it to
    // the next call to make the table larger.
    V $store(K key, V value) {
        if (value == null) {
            remove(key);
        } else if ($find(key) != null) {
            put(key, value);
        } else {
            $insert(key, value, true);
        }
        return value;
    }
    private V $insert(K key, V value, boolean isInFront) {
        $Node<K, V> node = new $Node<K, V>(spread(key), key, value);
        int index = node.hash & table.length - 1;
        if (table[index] == null || isInFront) {
            node.next = table[index];
            table[index] = node;
        } else {
            $Node<K, V> last = table[index];
            while (last.next != null) last = last.next;
            last.next = node;
        }
        $added(node);
        $changes++;
        if (++size > limit && !isInFront) resize();
        $inserted();
        return null;
    }
    public V putIfAbsent(K key, V value) {
        $Node<K, V> found = ($Node<K, V>) $find(key);
        if (found == null || found.$value == null) return put(key, value);
        $used(found);
        return found.$value;
    }
    public V remove(Object key) {
        $Node<K, V> node = ($Node<K, V>) $find(key);
        if (node == null) return null;
        int index = node.hash & table.length - 1;
        if (table[index] == node) {
            table[index] = node.next;
        } else {
            $Node<K, V> before = table[index];
            while (before.next != node) before = before.next;
            before.next = node.next;
        }
        $changes++;
        size--;
        $removed(node);
        return node.$value;
    }
    public void putAll(Map<? extends K, ? extends V> other) {
        int count = other.size();
        if (count == 0) return;
        if (table == null) {
            float needed = count / loadFactor + 1.0f;
            int wanted = needed < 1 << 30 ? (int) needed : 1 << 30;
            if (wanted > limit) limit = sizeFor(wanted);
        } else {
            while (count > limit && table.length < 1 << 30) resize();
        }
        super.putAll(other);
    }
    public void clear() {
        $changes++;
        if (table != null) for (int i = 0; i < table.length; i++) table[i] = null;
        size = 0;
    }
    public void forEach(BiConsumer<? super K, ? super V> action) {
        Objects.requireNonNull(action);
        int expected = $changes;
        for (Map.Entry<K, V> e : entrySet()) action.accept(e.getKey(), e.getValue());
        if ($changes != expected) throw new ConcurrentModificationException();
    }
    public Set<Map.Entry<K, V>> entrySet() { return new $HashEntries<K, V>(this); }
}

class $HashEntries<K, V> extends AbstractSet<Map.Entry<K, V>> {
    private final HashMap<K, V> map;
    $HashEntries(HashMap<K, V> map) { this.map = map; }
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
    public Iterator<Map.Entry<K, V>> iterator() { return new $HashIterator<K, V>(map); }
}

class $HashIterator<K, V> implements Iterator<Map.Entry<K, V>> {
    private final HashMap<K, V> map;
    private HashMap.$Node<K, V> next, returned;
    private int expected;

    $HashIterator(HashMap<K, V> map) {
        this.map = map;
        next = map.$first(0);
        expected = map.$changes;
    }
    public boolean hasNext() { return next != null; }
    public Map.Entry<K, V> next() {
        if (map.$changes != expected) throw new ConcurrentModificationException();
        if (next == null) throw new NoSuchElementException();
        returned = next;
        next = map.$following(next);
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

class LinkedHashMap<K, V> extends HashMap<K, V> implements SequencedMap<K, V> {
    private HashMap.$Node<K, V> first, last;
    private final boolean isByUse;
    private boolean isAddedInFront;

    public LinkedHashMap() { isByUse = false; }
    public LinkedHashMap(int capacity) { this(capacity, 0.75f); }
    public LinkedHashMap(int capacity, float loadFactor) { this(capacity, loadFactor, false); }
    public LinkedHashMap(int capacity, float loadFactor, boolean isByUse) {
        super(capacity, loadFactor);
        this.isByUse = isByUse;
    }
    public LinkedHashMap(Map<? extends K, ? extends V> other) {
        isByUse = false;
        putAll(other);
    }

    protected boolean removeEldestEntry(Map.Entry<K, V> eldest) { return false; }

    HashMap.$Node<K, V> $first(int from) { return first; }
    HashMap.$Node<K, V> $following(HashMap.$Node<K, V> node) { return node.after; }
    HashMap.$Node<K, V> $last() { return last; }
    void $added(HashMap.$Node<K, V> node) {
        if (isAddedInFront) {
            node.before = null;
            node.after = first;
            if (first == null) last = node; else first.before = node;
            first = node;
            return;
        }
        node.before = last;
        node.after = null;
        if (last == null) first = node; else last.after = node;
        last = node;
    }
    void $inserted() { if (first != null && removeEldestEntry(first)) remove(first.getKey()); }
    void $used(HashMap.$Node<K, V> node) {
        if (!isByUse || node == last) return;
        $removed(node);
        $added(node);
        $changes++;
    }
    void $removed(HashMap.$Node<K, V> node) {
        if (node.before == null) first = node.after; else node.before.after = node.after;
        if (node.after == null) last = node.before; else node.after.before = node.before;
    }
    public SequencedMap<K, V> reversed() { return new $ReversedMap<K, V>(this); }
    private V $move(K key, V value, boolean isToFront) {
        HashMap.$Node<K, V> node = (HashMap.$Node<K, V>) $find(key);
        try {
            isAddedInFront = isToFront;
            if (node == null) return put(key, value);
            V previous = node.setValue(value);
            if (node != (isToFront ? first : last)) {
                $removed(node);
                $added(node);
                $changes++;
            }
            return previous;
        } finally {
            isAddedInFront = false;
        }
    }
    public V putFirst(K key, V value) { return $move(key, value, true); }
    public V putLast(K key, V value) { return $move(key, value, false); }
    public V get(Object key) {
        HashMap.$Node<K, V> node = (HashMap.$Node<K, V>) $find(key);
        if (node == null) return null;
        $used(node);
        return node.$value;
    }
    public V getOrDefault(Object key, V other) {
        HashMap.$Node<K, V> node = (HashMap.$Node<K, V>) $find(key);
        if (node == null) return other;
        $used(node);
        return node.$value;
    }
    public void clear() {
        super.clear();
        first = last = null;
    }
}

class HashSet<E> extends AbstractSet<E> {
    final Map<E, Object> $map;

    public HashSet() { $map = new HashMap<E, Object>(); }
    public HashSet(int capacity) { $map = new HashMap<E, Object>(capacity); }
    public HashSet(int capacity, float loadFactor) { $map = new HashMap<E, Object>(capacity, loadFactor); }
    public HashSet(Collection<? extends E> other) {
        $map = new HashMap<E, Object>(Math.max((int) (other.size() / 0.75f) + 1, 16));
        addAll(other);
    }
    HashSet(Map<E, Object> map) { $map = map; }

    public int size() { return $map.size(); }
    public boolean contains(Object element) { return $map.containsKey(element); }
    public boolean add(E element) { return $map.put(element, Boolean.TRUE) == null; }
    public boolean remove(Object element) { return $map.remove(element) != null; }
    public void clear() { $map.clear(); }
    public Iterator<E> iterator() { return $map.keySet().iterator(); }
}

class LinkedHashSet<E> extends HashSet<E> implements SequencedSet<E> {
    private LinkedHashMap<E, Object> linked;
    private LinkedHashSet(LinkedHashMap<E, Object> map) {
        super(map);
        linked = map;
    }
    public LinkedHashSet() { this(new LinkedHashMap<E, Object>()); }
    public LinkedHashSet(int capacity) { this(new LinkedHashMap<E, Object>(capacity)); }
    public LinkedHashSet(int capacity, float loadFactor) { this(new LinkedHashMap<E, Object>(capacity, loadFactor)); }
    public LinkedHashSet(Collection<? extends E> other) {
        this(new LinkedHashMap<E, Object>());
        addAll(other);
    }
    public void addFirst(E element) { linked.putFirst(element, Boolean.TRUE); }
    public void addLast(E element) { linked.putLast(element, Boolean.TRUE); }
    Iterator<E> $descending() { return new $KeyIterator<E, Object>(new $LinkedDescending<E, Object>(linked)); }
    public SequencedSet<E> reversed() { return new $ReversedSet<E>(this); }
}

// Maps that cannot change, for `Map.of`. Java does not specify their order, which even
// differs between runs of a program.
class $FixedMap<K, V> extends LinkedHashMap<K, V> {
    private boolean isAdding;

    $FixedMap() { }
    void $add(K key, V value) {
        Objects.requireNonNull(key);
        Objects.requireNonNull(value);
        if (containsKey(key)) throw new IllegalArgumentException("duplicate key: " + key);
        isAdding = true;
        super.put(key, value);
        isAdding = false;
    }
    private static UnsupportedOperationException fixed() { return new UnsupportedOperationException(); }
    public V put(K key, V value) {
        if (isAdding) return super.put(key, value);
        throw fixed();
    }
    public V putIfAbsent(K key, V value) { throw fixed(); }
    public V remove(Object key) { throw fixed(); }
    public boolean remove(Object key, Object value) { throw fixed(); }
    public void putAll(Map<? extends K, ? extends V> other) { throw fixed(); }
    public void clear() { throw fixed(); }
    public V computeIfAbsent(K key, Function<? super K, ? extends V> create) { throw fixed(); }
    public V computeIfPresent(K key, BiFunction<? super K, ? super V, ? extends V> change) { throw fixed(); }
    public V compute(K key, BiFunction<? super K, ? super V, ? extends V> change) { throw fixed(); }
    public V merge(K key, V value, BiFunction<? super V, ? super V, ? extends V> join) { throw fixed(); }
    public V replace(K key, V value) { throw fixed(); }
    public boolean replace(K key, V previous, V value) { throw fixed(); }
    public void replaceAll(BiFunction<? super K, ? super V, ? extends V> change) { throw fixed(); }
    public V get(Object key) { return super.get(Objects.requireNonNull(key)); }
    public boolean containsKey(Object key) { return super.containsKey(Objects.requireNonNull(key)); }
    public Set<Map.Entry<K, V>> entrySet() { return new $FixedSet<Map.Entry<K, V>>(super.entrySet()); }
    public Set<K> keySet() { return new $FixedSet<K>(super.keySet()); }
    public Collection<V> values() { return Collections.unmodifiableCollection(super.values()); }
}

// Views that cannot change what they show.
class $FixedCollection<E> extends AbstractCollection<E> {
    final Collection<? extends E> $source;

    $FixedCollection(Collection<? extends E> source) { $source = Objects.requireNonNull(source); }
    public int size() { return $source.size(); }
    public boolean contains(Object element) { return $source.contains(element); }
    public boolean remove(Object element) { throw new UnsupportedOperationException(); }
    public boolean addAll(Collection<? extends E> other) { throw new UnsupportedOperationException(); }
    public boolean removeIf(Predicate<? super E> condition) { throw new UnsupportedOperationException(); }
    boolean $keep(Collection<?> other, boolean isKept) { throw new UnsupportedOperationException(); }
    public void clear() { throw new UnsupportedOperationException(); }
    public Iterator<E> iterator() { return new $FixedIterator<E>($source.iterator()); }
    public String toString() { return $source.toString(); }
}

class $FixedSet<E> extends $FixedCollection<E> implements Set<E> {
    $FixedSet(Collection<? extends E> source) { super(source); }
    $FixedSet($FixedMap<E, Boolean> map) { super(map.keySet()); }
    public boolean equals(Object other) {
        return other == this || other instanceof Set<?> set && set.size() == size() && containsAll(set);
    }
    public int hashCode() {
        int hash = 0;
        for (E e : this) hash += Objects.hashCode(e);
        return hash;
    }
}

class $MapSet<E> extends AbstractSet<E> {
    private final Map<E, Boolean> map;
    $MapSet(Map<E, Boolean> map) { this.map = map; }
    public int size() { return map.size(); }
    public boolean contains(Object element) { return map.containsKey(element); }
    public boolean add(E element) { return map.put(element, Boolean.TRUE) == null; }
    public boolean remove(Object element) { return map.remove(element) != null; }
    public void clear() { map.clear(); }
    public Iterator<E> iterator() { return map.keySet().iterator(); }
}

// Collections that threads share. As in Java, a program has to use them as a lock itself
// while it iterates over them.
class $LockedCollection<E> implements Collection<E> {
    final Collection<E> $source;
    $LockedCollection(Collection<E> source) { $source = Objects.requireNonNull(source); }
    public synchronized int size() { return $source.size(); }
    public synchronized boolean isEmpty() { return $source.isEmpty(); }
    public synchronized boolean contains(Object element) { return $source.contains(element); }
    public synchronized boolean add(E element) { return $source.add(element); }
    public synchronized boolean remove(Object element) { return $source.remove(element); }
    public synchronized boolean containsAll(Collection<?> other) { return $source.containsAll(other); }
    public synchronized boolean addAll(Collection<? extends E> other) { return $source.addAll(other); }
    public synchronized boolean removeAll(Collection<?> other) { return $source.removeAll(other); }
    public synchronized boolean retainAll(Collection<?> other) { return $source.retainAll(other); }
    public synchronized boolean removeIf(Predicate<? super E> condition) { return $source.removeIf(condition); }
    public synchronized void forEach(Consumer<? super E> action) { $source.forEach(action); }
    public synchronized void clear() { $source.clear(); }
    public synchronized Object[] toArray() { return $source.toArray(); }
    public synchronized <T> T[] toArray(T[] array) { return $source.toArray(array); }
    public Iterator<E> iterator() { return $source.iterator(); }
    public synchronized String toString() { return $source.toString(); }
}
class $LockedSet<E> extends $LockedCollection<E> implements Set<E> {
    $LockedSet(Set<E> source) { super(source); }
    public synchronized boolean equals(Object other) { return this == other || $source.equals(other); }
    public synchronized int hashCode() { return $source.hashCode(); }
}
class $LockedList<E> extends $LockedCollection<E> implements List<E> {
    private final List<E> source;
    $LockedList(List<E> source) {
        super(source);
        this.source = source;
    }
    public synchronized E get(int index) { return source.get(index); }
    public synchronized E set(int index, E element) { return source.set(index, element); }
    public synchronized void add(int index, E element) { source.add(index, element); }
    public synchronized E remove(int index) { return source.remove(index); }
    public synchronized boolean addAll(int index, Collection<? extends E> other) { return source.addAll(index, other); }
    public synchronized int indexOf(Object element) { return source.indexOf(element); }
    public synchronized int lastIndexOf(Object element) { return source.lastIndexOf(element); }
    public ListIterator<E> listIterator() { return source.listIterator(); }
    public ListIterator<E> listIterator(int index) { return source.listIterator(index); }
    public synchronized List<E> subList(int start, int end) { return new $LockedList<E>(source.subList(start, end)); }
    public synchronized void sort(Comparator<? super E> order) { source.sort(order); }
    public synchronized void replaceAll(UnaryOperator<E> change) { source.replaceAll(change); }
    public synchronized boolean equals(Object other) { return this == other || source.equals(other); }
    public synchronized int hashCode() { return source.hashCode(); }
}
class $LockedMap<K, V> implements Map<K, V> {
    private final Map<K, V> source;
    $LockedMap(Map<K, V> source) { this.source = Objects.requireNonNull(source); }
    public synchronized int size() { return source.size(); }
    public synchronized boolean isEmpty() { return source.isEmpty(); }
    public synchronized boolean containsKey(Object key) { return source.containsKey(key); }
    public synchronized boolean containsValue(Object value) { return source.containsValue(value); }
    public synchronized V get(Object key) { return source.get(key); }
    public synchronized V put(K key, V value) { return source.put(key, value); }
    public synchronized V remove(Object key) { return source.remove(key); }
    public synchronized void putAll(Map<? extends K, ? extends V> other) { source.putAll(other); }
    public synchronized void clear() { source.clear(); }
    public Set<K> keySet() { return source.keySet(); }
    public Collection<V> values() { return source.values(); }
    public Set<Map.Entry<K, V>> entrySet() { return source.entrySet(); }
    public synchronized V getOrDefault(Object key, V other) { return source.getOrDefault(key, other); }
    public synchronized void forEach(BiConsumer<? super K, ? super V> action) { source.forEach(action); }
    public synchronized void replaceAll(BiFunction<? super K, ? super V, ? extends V> change) { source.replaceAll(change); }
    public synchronized V putIfAbsent(K key, V value) { return source.putIfAbsent(key, value); }
    public synchronized boolean remove(Object key, Object value) { return source.remove(key, value); }
    public synchronized boolean replace(K key, V previous, V value) { return source.replace(key, previous, value); }
    public synchronized V replace(K key, V value) { return source.replace(key, value); }
    public synchronized V computeIfAbsent(K key, Function<? super K, ? extends V> create) { return source.computeIfAbsent(key, create); }
    public synchronized V computeIfPresent(K key, BiFunction<? super K, ? super V, ? extends V> change) { return source.computeIfPresent(key, change); }
    public synchronized V compute(K key, BiFunction<? super K, ? super V, ? extends V> change) { return source.compute(key, change); }
    public synchronized V merge(K key, V value, BiFunction<? super V, ? super V, ? extends V> join) { return source.merge(key, value, join); }
    public synchronized boolean equals(Object other) { return this == other || source.equals(other); }
    public synchronized int hashCode() { return source.hashCode(); }
    public synchronized String toString() { return source.toString(); }
}

class $FixedIterator<E> implements Iterator<E> {
    private final Iterator<? extends E> iterator;
    $FixedIterator(Iterator<? extends E> iterator) { this.iterator = iterator; }
    public boolean hasNext() { return iterator.hasNext(); }
    public E next() {
        E next = iterator.next();
        // Entries of a map that cannot change cannot either.
        if (next instanceof $Entry<?, ?> e) {
            return (E) (Object) new $Entry<Object, Object>(e.getKey(), e.getValue(), true);
        }
        return next;
    }
    public void remove() { throw new UnsupportedOperationException(); }
}

class $FixedListView<E> extends AbstractList<E> {
    private final List<? extends E> source;
    $FixedListView(List<? extends E> source) { this.source = Objects.requireNonNull(source); }
    public int size() { return source.size(); }
    public E get(int index) { return source.get(index); }
    public Iterator<E> iterator() { return new $FixedIterator<E>(source.iterator()); }
    public boolean add(E element) { throw new UnsupportedOperationException(); }
    public boolean remove(Object element) { throw new UnsupportedOperationException(); }
    public boolean addAll(Collection<? extends E> other) { throw new UnsupportedOperationException(); }
    public boolean removeIf(Predicate<? super E> condition) { throw new UnsupportedOperationException(); }
    boolean $keep(Collection<?> other, boolean isKept) { throw new UnsupportedOperationException(); }
    public void sort(Comparator<? super E> order) { throw new UnsupportedOperationException(); }
    public void clear() { throw new UnsupportedOperationException(); }
}

class $FixedMapView<K, V> extends AbstractMap<K, V> {
    private final Map<? extends K, ? extends V> source;
    $FixedMapView(Map<? extends K, ? extends V> source) { this.source = Objects.requireNonNull(source); }
    public int size() { return source.size(); }
    public V get(Object key) { return source.get(key); }
    public boolean containsKey(Object key) { return source.containsKey(key); }
    public V remove(Object key) { throw new UnsupportedOperationException(); }
    public void putAll(Map<? extends K, ? extends V> other) { throw new UnsupportedOperationException(); }
    public void clear() { throw new UnsupportedOperationException(); }
    public V putIfAbsent(K key, V value) { throw new UnsupportedOperationException(); }
    V $store(K key, V value) { throw new UnsupportedOperationException(); }
    public V computeIfAbsent(K key, Function<? super K, ? extends V> create) { throw new UnsupportedOperationException(); }
    @SuppressWarnings("unchecked")
    public Set<Map.Entry<K, V>> entrySet() { return new $FixedSet<Map.Entry<K, V>>((Set) source.entrySet()); }
    public Set<K> keySet() { return new $FixedSet<K>(source.keySet()); }
    public Collection<V> values() { return new $FixedCollection<V>(source.values()); }
}

interface SortedMap<K, V> extends SequencedMap<K, V> {
    Comparator<? super K> comparator();
    K firstKey();
    K lastKey();
    SortedMap<K, V> subMap(K from, K to);
    SortedMap<K, V> headMap(K to);
    SortedMap<K, V> tailMap(K from);
    SortedMap<K, V> reversed();
}

interface NavigableMap<K, V> extends SortedMap<K, V> {
    Map.Entry<K, V> firstEntry();
    Map.Entry<K, V> lastEntry();
    Map.Entry<K, V> lowerEntry(K key);
    Map.Entry<K, V> floorEntry(K key);
    Map.Entry<K, V> ceilingEntry(K key);
    Map.Entry<K, V> higherEntry(K key);
    K lowerKey(K key);
    K floorKey(K key);
    K ceilingKey(K key);
    K higherKey(K key);
    Map.Entry<K, V> pollFirstEntry();
    Map.Entry<K, V> pollLastEntry();
    NavigableMap<K, V> descendingMap();
    NavigableSet<K> navigableKeySet();
    NavigableSet<K> descendingKeySet();
    NavigableMap<K, V> subMap(K from, boolean isFromIncluded, K to, boolean isToIncluded);
    NavigableMap<K, V> headMap(K to, boolean isIncluded);
    NavigableMap<K, V> tailMap(K from, boolean isIncluded);
    default NavigableMap<K, V> reversed() { return descendingMap(); }
}

// A binary search tree in which the heights of both sides of a node differ by at most one.
class TreeMap<K, V> extends AbstractMap<K, V> implements NavigableMap<K, V> {
    static class $Node<K, V> extends $Entry<K, V> {
        $Node<K, V> left, right;
        int height = 1;
        $Node(K key, V value) { super(key, value, false); }
    }

    private final Comparator<? super K> order;
    private $Node<K, V> root;
    private int size;
    int $changes;

    public TreeMap() { order = null; }
    public TreeMap(Comparator<? super K> order) { this.order = order; }
    public TreeMap(Map<? extends K, ? extends V> other) {
        order = other instanceof SortedMap<?, ?> sorted ? (Comparator<? super K>) (Object) sorted.comparator() : null;
        putAll(other);
    }

    @SuppressWarnings("unchecked")
    private int compare(Object a, Object b) {
        return order != null ? order.compare((K) a, (K) b) : ((Comparable<Object>) Objects.requireNonNull(a)).compareTo(b);
    }
    int $compare(Object a, Object b) { return compare(a, b); }
    private static int height($Node<?, ?> node) { return node == null ? 0 : node.height; }
    private static <K, V> void measure($Node<K, V> node) {
        node.height = Math.max(height(node.left), height(node.right)) + 1;
    }
    private static <K, V> $Node<K, V> rotateRight($Node<K, V> node) {
        $Node<K, V> top = node.left;
        node.left = top.right;
        top.right = node;
        measure(node);
        measure(top);
        return top;
    }
    private static <K, V> $Node<K, V> rotateLeft($Node<K, V> node) {
        $Node<K, V> top = node.right;
        node.right = top.left;
        top.left = node;
        measure(node);
        measure(top);
        return top;
    }
    private static <K, V> $Node<K, V> balance($Node<K, V> node) {
        int difference = height(node.left) - height(node.right);
        if (difference > 1) {
            if (height(node.left.left) < height(node.left.right)) node.left = rotateLeft(node.left);
            return rotateRight(node);
        }
        if (difference < -1) {
            if (height(node.right.right) < height(node.right.left)) node.right = rotateRight(node.right);
            return rotateLeft(node);
        }
        measure(node);
        return node;
    }
    private $Node<K, V> insert($Node<K, V> node, $Node<K, V> added) {
        if (node == null) return added;
        if (compare(added.getKey(), node.getKey()) < 0) {
            node.left = insert(node.left, added);
        } else {
            node.right = insert(node.right, added);
        }
        return balance(node);
    }
    private static <K, V> $Node<K, V> withoutFirst($Node<K, V> node) {
        if (node.left == null) return node.right;
        node.left = withoutFirst(node.left);
        return balance(node);
    }
    private static <K, V> $Node<K, V> leftmost($Node<K, V> node) {
        while (node != null && node.left != null) node = node.left;
        return node;
    }
    private $Node<K, V> without($Node<K, V> node, Object key) {
        int comparison = compare(key, node.getKey());
        if (comparison < 0) {
            node.left = without(node.left, key);
        } else if (comparison > 0) {
            node.right = without(node.right, key);
        } else {
            if (node.left == null) return node.right;
            if (node.right == null) return node.left;
            $Node<K, V> next = leftmost(node.right);
            next.right = withoutFirst(node.right);
            next.left = node.left;
            return balance(next);
        }
        return balance(node);
    }

    Map.Entry<K, V> $find(Object key) {
        if (order == null) Objects.requireNonNull(key);
        $Node<K, V> node = root;
        while (node != null) {
            int comparison = compare(key, node.getKey());
            if (comparison == 0) return node;
            node = comparison < 0 ? node.left : node.right;
        }
        return null;
    }
    // The nearest node after a key, or before it. Includes the key itself if `isIncluded`.
    $Node<K, V> $after(Object key, boolean isIncluded) {
        $Node<K, V> node = root, found = null;
        while (node != null) {
            int comparison = compare(key, node.getKey());
            if (comparison < 0 || isIncluded && comparison == 0) {
                found = node;
                node = node.left;
            } else {
                node = node.right;
            }
        }
        return found;
    }
    $Node<K, V> $before(Object key, boolean isIncluded) {
        $Node<K, V> node = root, found = null;
        while (node != null) {
            int comparison = compare(key, node.getKey());
            if (comparison > 0 || isIncluded && comparison == 0) {
                found = node;
                node = node.right;
            } else {
                node = node.left;
            }
        }
        return found;
    }
    $Node<K, V> $first() { return leftmost(root); }
    $Node<K, V> $last() {
        $Node<K, V> node = root;
        while (node != null && node.right != null) node = node.right;
        return node;
    }

    public Comparator<? super K> comparator() { return order; }
    public int size() { return size; }
    int $changes() { return $changes; }
    public V put(K key, V value) {
        if (root == null) compare(key, key);
        Map.Entry<K, V> found = $find(key);
        if (found != null) return found.setValue(value);
        root = insert(root, new $Node<K, V>(key, value));
        size++;
        $changes++;
        return null;
    }
    public V remove(Object key) {
        Map.Entry<K, V> found = $find(key);
        if (found == null) return null;
        root = without(root, key);
        size--;
        $changes++;
        return found.getValue();
    }
    public void clear() {
        root = null;
        size = 0;
        $changes++;
    }
    public Set<Map.Entry<K, V>> entrySet() { return new $TreeEntries<K, V>(this); }

    private static <K, V> K key($Node<K, V> node) { return node == null ? null : node.getKey(); }
    static <K, V> Map.Entry<K, V> copy($Node<K, V> node) {
        return node == null ? null : new $Entry<K, V>(node.getKey(), node.$value, true);
    }
    private static <K, V> K required($Node<K, V> node) {
        if (node == null) throw new NoSuchElementException();
        return node.getKey();
    }
    public NavigableMap<K, V> descendingMap() { return new $SubMap<K, V>(this, null, null, 0, 0, true); }
    public NavigableSet<K> navigableKeySet() { return new $NavigableKeys<K>(this); }
    public NavigableSet<K> descendingKeySet() { return descendingMap().navigableKeySet(); }
    public SortedMap<K, V> subMap(K from, K to) { return subMap(from, true, to, false); }
    public SortedMap<K, V> headMap(K to) { return headMap(to, false); }
    public SortedMap<K, V> tailMap(K from) { return tailMap(from, true); }
    public NavigableMap<K, V> subMap(K from, boolean isFromIncluded, K to, boolean isToIncluded) {
        return new $SubMap<K, V>(this, from, to, isFromIncluded ? 1 : 2, isToIncluded ? 1 : 2, false);
    }
    public NavigableMap<K, V> headMap(K to, boolean isIncluded) { return new $SubMap<K, V>(this, null, to, 0, isIncluded ? 1 : 2, false); }
    public NavigableMap<K, V> tailMap(K from, boolean isIncluded) { return new $SubMap<K, V>(this, from, null, isIncluded ? 1 : 2, 0, false); }
    public K firstKey() { return required($first()); }
    public K lastKey() { return required($last()); }
    public Map.Entry<K, V> firstEntry() { return copy($first()); }
    public Map.Entry<K, V> lastEntry() { return copy($last()); }
    public Map.Entry<K, V> lowerEntry(K key) { return copy($before(key, false)); }
    public Map.Entry<K, V> floorEntry(K key) { return copy($before(key, true)); }
    public Map.Entry<K, V> ceilingEntry(K key) { return copy($after(key, true)); }
    public Map.Entry<K, V> higherEntry(K key) { return copy($after(key, false)); }
    public K lowerKey(K key) { return key($before(key, false)); }
    public K floorKey(K key) { return key($before(key, true)); }
    public K ceilingKey(K key) { return key($after(key, true)); }
    public K higherKey(K key) { return key($after(key, false)); }
    public Map.Entry<K, V> pollFirstEntry() {
        Map.Entry<K, V> entry = firstEntry();
        if (entry != null) remove(entry.getKey());
        return entry;
    }
    public Map.Entry<K, V> pollLastEntry() {
        Map.Entry<K, V> entry = lastEntry();
        if (entry != null) remove(entry.getKey());
        return entry;
    }
}

class $TreeEntries<K, V> extends AbstractSet<Map.Entry<K, V>> {
    private final TreeMap<K, V> map;
    $TreeEntries(TreeMap<K, V> map) { this.map = map; }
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
    public Iterator<Map.Entry<K, V>> iterator() { return new $TreeIterator<K, V>(map); }
}

class $TreeIterator<K, V> implements Iterator<Map.Entry<K, V>> {
    private final TreeMap<K, V> map;
    private TreeMap.$Node<K, V> next, returned;
    private int expected;

    $TreeIterator(TreeMap<K, V> map) {
        this.map = map;
        next = map.$first();
        expected = map.$changes;
    }
    public boolean hasNext() { return next != null; }
    public Map.Entry<K, V> next() {
        if (next == null) throw new NoSuchElementException();
        if (map.$changes != expected) throw new ConcurrentModificationException();
        returned = next;
        K key = next.getKey();
        next = map.$after(key, false);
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

interface SortedSet<E> extends SequencedSet<E> {
    Comparator<? super E> comparator();
    E first();
    E last();
    SortedSet<E> subSet(E from, E to);
    SortedSet<E> headSet(E to);
    SortedSet<E> tailSet(E from);
    SortedSet<E> reversed();
    default E getFirst() { return first(); }
    default E getLast() { return last(); }
}

interface NavigableSet<E> extends SortedSet<E> {
    E lower(E element);
    E floor(E element);
    E ceiling(E element);
    E higher(E element);
    E pollFirst();
    E pollLast();
    Iterator<E> descendingIterator();
    NavigableSet<E> descendingSet();
    NavigableSet<E> subSet(E from, boolean isFromIncluded, E to, boolean isToIncluded);
    NavigableSet<E> headSet(E to, boolean isIncluded);
    NavigableSet<E> tailSet(E from, boolean isIncluded);
    default NavigableSet<E> reversed() { return descendingSet(); }
}

// The keys of a sorted map.
class $NavigableKeys<E> extends AbstractSet<E> implements NavigableSet<E> {
    final NavigableMap<E, Object> $map;

    $NavigableKeys(NavigableMap<E, ?> map) { $map = (NavigableMap<E, Object>) (Object) map; }
    NavigableSet<E> $view(NavigableMap<E, Object> map) { return new $NavigableKeys<E>(map); }

    public Comparator<? super E> comparator() { return $map.comparator(); }
    public int size() { return $map.size(); }
    public boolean contains(Object element) { return $map.containsKey(element); }
    public boolean remove(Object element) {
        int before = size();
        $map.remove(element);
        return size() != before;
    }
    public void clear() { $map.clear(); }
    public Iterator<E> iterator() { return new $KeyIterator<E, Object>($map.entrySet().iterator()); }
    public Iterator<E> descendingIterator() { return new $KeyIterator<E, Object>($map.descendingMap().entrySet().iterator()); }
    public E first() { return $map.firstKey(); }
    public E last() { return $map.lastKey(); }
    public E lower(E element) { return $map.lowerKey(element); }
    public E floor(E element) { return $map.floorKey(element); }
    public E ceiling(E element) { return $map.ceilingKey(element); }
    public E higher(E element) { return $map.higherKey(element); }
    public E pollFirst() {
        Map.Entry<E, Object> entry = $map.pollFirstEntry();
        return entry == null ? null : entry.getKey();
    }
    public E pollLast() {
        Map.Entry<E, Object> entry = $map.pollLastEntry();
        return entry == null ? null : entry.getKey();
    }
    public NavigableSet<E> descendingSet() { return $view($map.descendingMap()); }
    public SortedSet<E> subSet(E from, E to) { return subSet(from, true, to, false); }
    public SortedSet<E> headSet(E to) { return headSet(to, false); }
    public SortedSet<E> tailSet(E from) { return tailSet(from, true); }
    public NavigableSet<E> subSet(E from, boolean isFromIncluded, E to, boolean isToIncluded) {
        return $view($map.subMap(from, isFromIncluded, to, isToIncluded));
    }
    public NavigableSet<E> headSet(E to, boolean isIncluded) { return $view($map.headMap(to, isIncluded)); }
    public NavigableSet<E> tailSet(E from, boolean isIncluded) { return $view($map.tailMap(from, isIncluded)); }
}

class TreeSet<E> extends $NavigableKeys<E> {
    private TreeSet(NavigableMap<E, Object> map) { super(map); }
    public TreeSet() { this(new TreeMap<E, Object>()); }
    public TreeSet(Comparator<? super E> order) { this(new TreeMap<E, Object>(order)); }
    public TreeSet(Collection<? extends E> other) {
        this(new TreeMap<E, Object>(other instanceof SortedSet<?> set ? (Comparator<? super E>) (Object) set.comparator() : null));
        addAll(other);
    }
    NavigableSet<E> $view(NavigableMap<E, Object> map) { return new TreeSet<E>(map); }
    public Stream<E> stream() { return Stream.<E>$of(this, comparator() == null); }
    public boolean add(E element) { return $map.put(element, Boolean.TRUE) == null; }
    public boolean remove(Object element) { return $map.remove(element) != null; }
}

// Part of a TreeMap, perhaps in the opposite order. The kinds of the bounds are 0 for none, 1 if
// the bound itself belongs to the part, or else 2.
class $SubMap<K, V> extends AbstractMap<K, V> implements NavigableMap<K, V> {
    final TreeMap<K, V> $map;
    private final K low, high;
    private final int lowKind, highKind;
    private final boolean isDescending;

    $SubMap(TreeMap<K, V> map, K low, K high, int lowKind, int highKind, boolean isDescending) {
        if (lowKind != 0) map.$compare(low, low);
        if (highKind != 0) map.$compare(high, high);
        if (lowKind != 0 && highKind != 0 && map.$compare(low, high) > 0) throw new IllegalArgumentException("fromKey > toKey");
        $map = map;
        this.low = low;
        this.high = high;
        this.lowKind = lowKind;
        this.highKind = highKind;
        this.isDescending = isDescending;
    }
    private boolean isBelow(Object key) {
        if (lowKind == 0) return false;
        int comparison = $map.$compare(key, low);
        return comparison < 0 || comparison == 0 && lowKind == 2;
    }
    private boolean isAbove(Object key) {
        if (highKind == 0) return false;
        int comparison = $map.$compare(key, high);
        return comparison > 0 || comparison == 0 && highKind == 2;
    }
    private boolean isInside(Object key) { return !isBelow(key) && !isAbove(key); }
    // Bounds of smaller parts can be those of this one, even if they do not belong to it.
    private void check(K key, boolean isIncluded, String name) {
        boolean isFine = isIncluded ? isInside(key)
                : (lowKind == 0 || $map.$compare(key, low) >= 0) && (highKind == 0 || $map.$compare(high, key) >= 0);
        if (!isFine) throw new IllegalArgumentException(name + " out of range");
    }
    private TreeMap.$Node<K, V> least() {
        TreeMap.$Node<K, V> node = lowKind == 0 ? $map.$first() : $map.$after(low, lowKind == 1);
        return node == null || isAbove(node.getKey()) ? null : node;
    }
    private TreeMap.$Node<K, V> greatest() {
        TreeMap.$Node<K, V> node = highKind == 0 ? $map.$last() : $map.$before(high, highKind == 1);
        return node == null || isBelow(node.getKey()) ? null : node;
    }
    // The nearest node in the order of this map or against it, and the first or last one.
    TreeMap.$Node<K, V> $near(Object key, boolean isIncluded, boolean isForward) {
        if (isForward != isDescending) {
            if (isBelow(key)) return least();
            TreeMap.$Node<K, V> node = $map.$after(key, isIncluded);
            return node == null || isAbove(node.getKey()) ? null : node;
        }
        if (isAbove(key)) return greatest();
        TreeMap.$Node<K, V> node = $map.$before(key, isIncluded);
        return node == null || isBelow(node.getKey()) ? null : node;
    }
    TreeMap.$Node<K, V> $end(boolean isFirst) { return isFirst != isDescending ? least() : greatest(); }

    Map.Entry<K, V> $find(Object key) { return isInside(key) ? $map.$find(key) : null; }
    public Comparator<? super K> comparator() {
        Comparator<K> order = (Comparator<K>) (Object) $map.comparator();
        return isDescending ? Collections.<K>reverseOrder(order) : order;
    }
    public int size() {
        if (lowKind == 0 && highKind == 0) return $map.size();
        int count = 0;
        for (Iterator<Map.Entry<K, V>> i = entrySet().iterator(); i.hasNext(); i.next()) count++;
        return count;
    }
    public boolean isEmpty() { return $end(true) == null; }
    public V put(K key, V value) {
        if (!isInside(key)) throw new IllegalArgumentException("key out of range");
        return $map.put(key, value);
    }
    public V remove(Object key) { return isInside(key) ? $map.remove(key) : null; }
    public Set<Map.Entry<K, V>> entrySet() { return new $SubEntries<K, V>(this); }

    private static <K, V> K key(TreeMap.$Node<K, V> node) { return node == null ? null : node.getKey(); }
    private static <K, V> K required(TreeMap.$Node<K, V> node) {
        if (node == null) throw new NoSuchElementException();
        return node.getKey();
    }
    private Map.Entry<K, V> poll(boolean isFirst) {
        Map.Entry<K, V> entry = TreeMap.<K, V>copy($end(isFirst));
        if (entry != null) $map.remove(entry.getKey());
        return entry;
    }
    public K firstKey() { return $SubMap.<K, V>required($end(true)); }
    public K lastKey() { return $SubMap.<K, V>required($end(false)); }
    public Map.Entry<K, V> firstEntry() { return TreeMap.<K, V>copy($end(true)); }
    public Map.Entry<K, V> lastEntry() { return TreeMap.<K, V>copy($end(false)); }
    public Map.Entry<K, V> lowerEntry(K key) { return TreeMap.<K, V>copy($near(key, false, false)); }
    public Map.Entry<K, V> floorEntry(K key) { return TreeMap.<K, V>copy($near(key, true, false)); }
    public Map.Entry<K, V> ceilingEntry(K key) { return TreeMap.<K, V>copy($near(key, true, true)); }
    public Map.Entry<K, V> higherEntry(K key) { return TreeMap.<K, V>copy($near(key, false, true)); }
    public K lowerKey(K key) { return $SubMap.<K, V>key($near(key, false, false)); }
    public K floorKey(K key) { return $SubMap.<K, V>key($near(key, true, false)); }
    public K ceilingKey(K key) { return $SubMap.<K, V>key($near(key, true, true)); }
    public K higherKey(K key) { return $SubMap.<K, V>key($near(key, false, true)); }
    public Map.Entry<K, V> pollFirstEntry() { return poll(true); }
    public Map.Entry<K, V> pollLastEntry() { return poll(false); }

    public Set<K> keySet() { return navigableKeySet(); }
    public NavigableSet<K> navigableKeySet() { return new $NavigableKeys<K>(this); }
    public NavigableSet<K> descendingKeySet() { return descendingMap().navigableKeySet(); }
    public NavigableMap<K, V> descendingMap() { return new $SubMap<K, V>($map, low, high, lowKind, highKind, !isDescending); }
    public SortedMap<K, V> subMap(K from, K to) { return subMap(from, true, to, false); }
    public SortedMap<K, V> headMap(K to) { return headMap(to, false); }
    public SortedMap<K, V> tailMap(K from) { return tailMap(from, true); }
    public NavigableMap<K, V> subMap(K from, boolean isFromIncluded, K to, boolean isToIncluded) {
        check(from, isFromIncluded, "fromKey");
        check(to, isToIncluded, "toKey");
        int fromKind = isFromIncluded ? 1 : 2, toKind = isToIncluded ? 1 : 2;
        return isDescending ? new $SubMap<K, V>($map, to, from, toKind, fromKind, true)
                : new $SubMap<K, V>($map, from, to, fromKind, toKind, false);
    }
    public NavigableMap<K, V> headMap(K to, boolean isIncluded) {
        check(to, isIncluded, "toKey");
        int kind = isIncluded ? 1 : 2;
        return isDescending ? new $SubMap<K, V>($map, to, high, kind, highKind, true)
                : new $SubMap<K, V>($map, low, to, lowKind, kind, false);
    }
    public NavigableMap<K, V> tailMap(K from, boolean isIncluded) {
        check(from, isIncluded, "fromKey");
        int kind = isIncluded ? 1 : 2;
        return isDescending ? new $SubMap<K, V>($map, low, from, lowKind, kind, true)
                : new $SubMap<K, V>($map, from, high, kind, highKind, false);
    }
}
class $SubEntries<K, V> extends AbstractSet<Map.Entry<K, V>> {
    private final $SubMap<K, V> map;
    $SubEntries($SubMap<K, V> map) { this.map = map; }
    public int size() { return map.size(); }
    public boolean isEmpty() { return map.isEmpty(); }
    public boolean contains(Object other) {
        return other instanceof Map.Entry<?, ?> e && e.equals(map.$find(e.getKey()));
    }
    public boolean remove(Object other) {
        if (!contains(other)) return false;
        map.remove(((Map.Entry<?, ?>) other).getKey());
        return true;
    }
    public Iterator<Map.Entry<K, V>> iterator() { return new $SubIterator<K, V>(map); }
}
class $SubIterator<K, V> implements Iterator<Map.Entry<K, V>> {
    private final $SubMap<K, V> map;
    private TreeMap.$Node<K, V> next, returned;
    private int expected;

    $SubIterator($SubMap<K, V> map) {
        this.map = map;
        next = map.$end(true);
        expected = map.$map.$changes;
    }
    public boolean hasNext() { return next != null; }
    public Map.Entry<K, V> next() {
        if (next == null) throw new NoSuchElementException();
        if (map.$map.$changes != expected) throw new ConcurrentModificationException();
        returned = next;
        next = map.$near(next.getKey(), false, true);
        return returned;
    }
    public void remove() {
        if (returned == null) throw new IllegalStateException();
        if (map.$map.$changes != expected) throw new ConcurrentModificationException();
        map.$map.remove(returned.getKey());
        returned = null;
        expected = map.$map.$changes;
    }
}

final class Optional<T> {
    private final T value;
    private Optional(T value) { this.value = value; }

    static <T> Optional<T> empty() { return new Optional<T>(null); }
    static <T> Optional<T> of(T value) { return new Optional<T>(Objects.requireNonNull(value)); }
    static <T> Optional<T> ofNullable(T value) { return new Optional<T>(value); }
    public boolean isPresent() { return value != null; }
    public boolean isEmpty() { return value == null; }
    public T get() {
        if (value == null) throw new NoSuchElementException("No value present");
        return value;
    }
    public T orElseThrow() { return get(); }
    public <X extends Throwable> T orElseThrow(Supplier<? extends X> create) throws X {
        if (value == null) throw create.get();
        return value;
    }
    public Stream<T> stream() { return Stream.<T>ofNullable(value); }
    public T orElse(T other) { return value != null ? value : other; }
    public T orElseGet(Supplier<? extends T> other) { return value != null ? value : other.get(); }
    public void ifPresent(Consumer<? super T> action) { if (value != null) action.accept(value); }
    public void ifPresentOrElse(Consumer<? super T> action, Runnable other) {
        if (value != null) action.accept(value); else other.run();
    }
    public Optional<T> filter(Predicate<? super T> condition) {
        return value == null || condition.test(value) ? this : Optional.<T>empty();
    }
    public <U> Optional<U> map(Function<? super T, ? extends U> change) {
        return value == null ? Optional.<U>empty() : Optional.<U>ofNullable(change.apply(value));
    }
    @SuppressWarnings("unchecked")
    public <U> Optional<U> flatMap(Function<? super T, ? extends Optional<? extends U>> change) {
        return value == null ? Optional.<U>empty() : (Optional<U>) Objects.requireNonNull(change.apply(value));
    }
    public Optional<T> or(Supplier<? extends Optional<? extends T>> other) {
        return value != null ? this : (Optional<T>) Objects.requireNonNull(other.get());
    }
    public boolean equals(Object other) {
        return other instanceof Optional<?> that && Objects.equals(value, that.value);
    }
    public int hashCode() { return Objects.hashCode(value); }
    public String toString() { return value != null ? "Optional[" + value + "]" : "Optional.empty"; }
}

class Collections {
    static <T extends Comparable<? super T>> void sort(List<T> list) { list.sort(null); }
    static <T> void sort(List<T> list, Comparator<? super T> order) { list.sort(order); }
    static void reverse(List<?> list) { for (int i = 0, k = list.size() - 1; i < k; i++, k--) swap(list, i, k); }
    @SuppressWarnings("unchecked")
    static void swap(List<?> list, int i, int k) {
        List<Object> elements = (List<Object>) (Object) list;
        elements.set(i, elements.set(k, elements.get(i)));
    }
    static <T> Comparator<T> reverseOrder() { return (a, b) -> ((Comparable<T>) b).compareTo(a); }
    static <T> Comparator<T> reverseOrder(Comparator<T> order) {
        return order == null ? Collections.<T>reverseOrder() : order.reversed();
    }
    static <T extends Comparable<? super T>> T max(Collection<? extends T> elements) { return max(elements, null); }
    static <T extends Comparable<? super T>> T min(Collection<? extends T> elements) { return min(elements, null); }
    static <T> T max(Collection<? extends T> elements, Comparator<? super T> order) {
        Iterator<? extends T> i = elements.iterator();
        T best = i.next();
        while (i.hasNext()) {
            T next = i.next();
            if (Arrays.$compare(next, best, order) > 0) best = next;
        }
        return best;
    }
    static <T> T min(Collection<? extends T> elements, Comparator<? super T> order) {
        Iterator<? extends T> i = elements.iterator();
        T best = i.next();
        while (i.hasNext()) {
            T next = i.next();
            if (Arrays.$compare(next, best, order) < 0) best = next;
        }
        return best;
    }
    static int frequency(Collection<?> elements, Object element) {
        int count = 0;
        for (Object e : elements) if (Objects.equals(element, e)) count++;
        return count;
    }
    static void shuffle(List<?> list) { shuffle(list, new Random()); }
    static void shuffle(List<?> list, Random random) {
        for (int i = list.size(); i > 1; i--) swap(list, i - 1, random.nextInt(i));
    }
    static <T> boolean addAll(Collection<? super T> collection, T... elements) {
        boolean isChanged = false;
        for (T e : elements) isChanged |= collection.add(e);
        return isChanged;
    }
    static <T> void fill(List<? super T> list, T element) {
        for (int i = 0; i < list.size(); i++) list.set(i, element);
    }
    static <T> List<T> nCopies(int count, T element) {
        if (count < 0) throw new IllegalArgumentException("List length = " + count);
        Object[] elements = new Object[count];
        for (int i = 0; i < count; i++) elements[i] = element;
        return new $FixedListView<T>(new $FixedList<T>(elements, true));
    }
    static <T> int binarySearch(List<? extends Comparable<? super T>> list, T key) {
        return Arrays.binarySearch(list.toArray(), key);
    }
    static <T> int binarySearch(List<? extends T> list, T key, Comparator<? super T> order) {
        return Arrays.binarySearch((T[]) list.toArray(), key, order);
    }
    static boolean disjoint(Collection<?> a, Collection<?> b) {
        for (Object e : a) if (b.contains(e)) return false;
        return true;
    }
    static <T> List<T> emptyList() { return new $FixedListView<T>(new $FixedList<T>(new Object[0], true)); }
    static <T> Set<T> emptySet() { return new $FixedSet<T>(new HashSet<T>()); }
    static <K, V> Map<K, V> emptyMap() { return new $FixedMapView<K, V>(new HashMap<K, V>()); }
    static <T> List<T> singletonList(T element) { return nCopies(1, element); }
    static <T> Set<T> singleton(T element) {
        HashSet<T> set = new HashSet<T>();
        set.add(element);
        return new $FixedSet<T>(set);
    }
    static <K, V> Map<K, V> singletonMap(K key, V value) {
        HashMap<K, V> map = new HashMap<K, V>();
        map.put(key, value);
        return new $FixedMapView<K, V>(map);
    }
    static <T> Enumeration<T> enumeration(Collection<T> source) { return new $Enumeration<T>(source.iterator()); }
    static <T> ArrayList<T> list(Enumeration<T> source) {
        ArrayList<T> list = new ArrayList<T>();
        while (source.hasMoreElements()) list.add(source.nextElement());
        return list;
    }
    static <T> Collection<T> unmodifiableCollection(Collection<? extends T> source) { return new $FixedCollection<T>(source); }
    static <T> List<T> unmodifiableList(List<? extends T> source) { return new $FixedListView<T>(source); }
    static <T> Set<T> newSetFromMap(Map<T, Boolean> map) {
        if (!map.isEmpty()) throw new IllegalArgumentException("Map is non-empty");
        return new $MapSet<T>(map);
    }
    static <T> Collection<T> synchronizedCollection(Collection<T> source) { return new $LockedCollection<T>(source); }
    static <T> List<T> synchronizedList(List<T> source) { return new $LockedList<T>(source); }
    static <T> Set<T> synchronizedSet(Set<T> source) { return new $LockedSet<T>(source); }
    static <K, V> Map<K, V> synchronizedMap(Map<K, V> source) { return new $LockedMap<K, V>(source); }
    static <T> Set<T> unmodifiableSet(Set<? extends T> source) { return new $FixedSet<T>(source); }
    static <K, V> Map<K, V> unmodifiableMap(Map<? extends K, ? extends V> source) { return new $FixedMapView<K, V>(source); }
}

class Arrays {
    @SuppressWarnings("unchecked")
    static <T> int $compare(T a, T b, Comparator<? super T> order) {
        return order != null ? order.compare(a, b) : ((Comparable<T>) a).compareTo(b);
    }
    private static void checkRange(int length, int start, int end) {
        if (start > end) throw new IllegalArgumentException("fromIndex(" + start + ") > toIndex(" + end + ")");
        if (start < 0) throw new ArrayIndexOutOfBoundsException(start);
        if (end > length) throw new ArrayIndexOutOfBoundsException(end);
    }

    static <T> Stream<T> stream(T[] a) { return Stream.<T>$of((Object[]) a, 0, a.length); }
    static <T> Stream<T> stream(T[] a, int start, int end) {
        $checkSlice(a.length, start, end);
        return Stream.<T>$of((Object[]) a, start, end);
    }
    static IntStream stream(int[] a) { return IntStream.$of(a, 0, a.length); }
    static IntStream stream(int[] a, int start, int end) {
        $checkSlice(a.length, start, end);
        return IntStream.$of(a, start, end);
    }
    static LongStream stream(long[] a) { return LongStream.$of(a, 0, a.length); }
    static LongStream stream(long[] a, int start, int end) {
        $checkSlice(a.length, start, end);
        return LongStream.$of(a, start, end);
    }
    static DoubleStream stream(double[] a) { return DoubleStream.$of(a, 0, a.length); }
    static DoubleStream stream(double[] a, int start, int end) {
        $checkSlice(a.length, start, end);
        return DoubleStream.$of(a, start, end);
    }
    private static void $checkSlice(int length, int start, int end) {
        if (start > end) throw new ArrayIndexOutOfBoundsException("origin(" + start + ") > fence(" + end + ")");
        if (start < 0) throw new ArrayIndexOutOfBoundsException(start);
        if (end > length) throw new ArrayIndexOutOfBoundsException(end);
    }

    static <T> List<T> asList(T... elements) {
        return new $FixedList<T>(Objects.requireNonNull(elements), true);
    }

    static void sort(Object[] a) { sort(a, null); }
    static void sort(Object[] a, int start, int end) { sort(a, start, end, null); }
    static <T> void sort(T[] a, Comparator<? super T> order) { sort(a, 0, a.length, order); }
    static <T> void sort(T[] a, int start, int end, Comparator<? super T> order) {
        checkRange(a.length, start, end);
        if (end - start < 2) return;
        Object[] from = new Object[end - start], to = new Object[end - start];
        for (int i = 0; i < from.length; i++) from[i] = a[start + i];
        // Short runs are sorted by insertion, and then merged.
        for (int run = 0; run < from.length; run += 8) {
            int limit = Math.min(run + 8, from.length);
            for (int i = run + 1; i < limit; i++) {
                Object moved = from[i];
                int k = i;
                for (; k > run && $compare((T) from[k - 1], (T) moved, order) > 0; k--) from[k] = from[k - 1];
                from[k] = moved;
            }
        }
        for (int width = 8; width < from.length; width *= 2) {
            for (int left = 0; left < from.length; left += 2 * width) {
                int middle = Math.min(left + width, from.length), right = Math.min(left + 2 * width, from.length);
                int i = left, k = middle;
                for (int next = left; next < right; next++) {
                    // Elements that are equal keep their order.
                    boolean isLeft = i < middle && (k >= right || $compare((T) from[i], (T) from[k], order) <= 0);
                    to[next] = isLeft ? from[i++] : from[k++];
                }
            }
            Object[] other = from;
            from = to;
            to = other;
        }
        for (int i = 0; i < from.length; i++) a[start + i] = (T) from[i];
    }

    static <T> T[] copyOf(T[] a, int length) {
        if (length < 0) $Throw.negativeSize(length);
        T[] copy = (T[]) $Type.new_like(a, length);
        for (int i = Math.min(length, a.length) - 1; i >= 0; i--) copy[i] = a[i];
        return copy;
    }
    static <T> T[] copyOfRange(T[] a, int start, int end) {
        if (start > end) throw new IllegalArgumentException(start + " > " + end);
        if (start < 0 || start > a.length) throw new ArrayIndexOutOfBoundsException($range(start, a.length));
        T[] copy = (T[]) $Type.new_like(a, end - start);
        for (int i = Math.min(end, a.length) - 1; i >= start; i--) copy[i - start] = a[i];
        return copy;
    }
    static String $range(int start, int length) {
        return "arraycopy: " + (start < 0 ? "source index " + start + " out of bounds" : "length " + (length - start) + " is negative");
    }
    static <T> T[] $clone(T[] a) { return copyOf(a, a.length); }
    static void fill(Object[] a, Object value) { for (int i = 0; i < a.length; i++) a[i] = value; }
    static void fill(Object[] a, int start, int end, Object value) {
        checkRange(a.length, start, end);
        for (int i = start; i < end; i++) a[i] = value;
    }
    static <T> void setAll(T[] a, IntFunction<? extends T> create) { for (int i = 0; i < a.length; i++) a[i] = create.apply(i); }
    static void setAll(int[] a, IntUnaryOperator create) { for (int i = 0; i < a.length; i++) a[i] = create.applyAsInt(i); }
    static boolean equals(Object[] a, Object[] b) {
        if (a == b) return true;
        if (a == null || b == null || a.length != b.length) return false;
        for (int i = 0; i < a.length; i++) if (!Objects.equals(a[i], b[i])) return false;
        return true;
    }
    static int hashCode(Object[] a) { return Objects.hash(a); }
    static String toString(Object[] a) {
        if (a == null) return "null";
        StringBuilder text = new StringBuilder("[");
        for (int i = 0; i < a.length; i++) text.append(i == 0 ? "" : ", ").append(a[i]);
        return text.append(']').toString();
    }
    static int binarySearch(Object[] a, Object key) { return binarySearch(a, key, null); }
    static <T> int binarySearch(T[] a, T key, Comparator<? super T> order) {
        int low = 0, high = a.length - 1;
        while (low <= high) {
            int middle = low + high >>> 1, comparison = $compare(a[middle], key, order);
            if (comparison == 0) return middle;
            if (comparison < 0) low = middle + 1; else high = middle - 1;
        }
        return -low - 1;
    }
    static String deepToString(Object[] a) {
        if (a == null) return "null";
        StringBuilder text = new StringBuilder("[");
        for (int i = 0; i < a.length; i++) {
            if (i > 0) text.append(", ");
            Object e = a[i];
            if (e instanceof Object[] inner) text.append(inner == a ? "[...]" : deepToString(inner));
            else if (e instanceof int[] inner) text.append(toString(inner));
            else if (e instanceof long[] inner) text.append(toString(inner));
            else if (e instanceof double[] inner) text.append(toString(inner));
            else if (e instanceof char[] inner) text.append(toString(inner));
            else if (e instanceof byte[] inner) text.append(toString(inner));
            else if (e instanceof short[] inner) text.append(toString(inner));
            else if (e instanceof float[] inner) text.append(toString(inner));
            else if (e instanceof boolean[] inner) text.append(toString(inner));
            else text.append(e);
        }
        return text.append(']').toString();
    }
    static boolean deepEquals(Object[] a, Object[] b) {
        if (a == b) return true;
        if (a == null || b == null || a.length != b.length) return false;
        for (int i = 0; i < a.length; i++) {
            Object x = a[i], y = b[i];
            boolean isEqual;
            if (x instanceof Object[] p && y instanceof Object[] q) isEqual = deepEquals(p, q);
            else if (x instanceof int[] p && y instanceof int[] q) isEqual = equals(p, q);
            else if (x instanceof long[] p && y instanceof long[] q) isEqual = equals(p, q);
            else if (x instanceof double[] p && y instanceof double[] q) isEqual = equals(p, q);
            else if (x instanceof char[] p && y instanceof char[] q) isEqual = equals(p, q);
            else if (x instanceof byte[] p && y instanceof byte[] q) isEqual = equals(p, q);
            else if (x instanceof short[] p && y instanceof short[] q) isEqual = equals(p, q);
            else if (x instanceof float[] p && y instanceof float[] q) isEqual = equals(p, q);
            else if (x instanceof boolean[] p && y instanceof boolean[] q) isEqual = equals(p, q);
            else isEqual = Objects.equals(x, y);
            if (!isEqual) return false;
        }
        return true;
    }
    static int[] copyOf(int[] a, int length) {
        int[] copy = new int[length];
        for (int i = Math.min(length, a.length) - 1; i >= 0; i--) copy[i] = a[i];
        return copy;
    }
    static int[] copyOfRange(int[] a, int start, int end) {
        if (start > end) throw new IllegalArgumentException(start + " > " + end);
        if (start < 0 || start > a.length) throw new ArrayIndexOutOfBoundsException($range(start, a.length));
        int[] copy = new int[end - start];
        for (int i = Math.min(end, a.length) - 1; i >= start; i--) copy[i - start] = a[i];
        return copy;
    }
    static int[] $clone(int[] a) { return copyOf(a, a.length); }
    static void fill(int[] a, int value) { for (int i = 0; i < a.length; i++) a[i] = value; }
    static void fill(int[] a, int start, int end, int value) {
        checkRange(a.length, start, end);
        for (int i = start; i < end; i++) a[i] = value;
    }
    static boolean equals(int[] a, int[] b) {
        if (a == b) return true;
        if (a == null || b == null || a.length != b.length) return false;
        for (int i = 0; i < a.length; i++) if (a[i] != b[i]) return false;
        return true;
    }
    static int hashCode(int[] a) {
        if (a == null) return 0;
        int hash = 1;
        for (int e : a) hash = 31 * hash + Integer.hashCode(e);
        return hash;
    }
    static String toString(int[] a) {
        if (a == null) return "null";
        StringBuilder text = new StringBuilder("[");
        for (int i = 0; i < a.length; i++) text.append(i == 0 ? "" : ", ").append(a[i]);
        return text.append(']').toString();
    }
    private static boolean isLess(int a, int b) { return a < b; }
    static void sort(int[] a) { sort(a, 0, a.length); }
    static void sort(int[] a, int start, int end) {
        checkRange(a.length, start, end);
        int[] from = copyOfRange(a, start, end), to = new int[end - start];
        for (int run = 0; run < from.length; run += 16) {
            int limit = Math.min(run + 16, from.length);
            for (int i = run + 1; i < limit; i++) {
                int moved = from[i];
                int k = i;
                for (; k > run && isLess(moved, from[k - 1]); k--) from[k] = from[k - 1];
                from[k] = moved;
            }
        }
        for (int width = 16; width < from.length; width *= 2) {
            for (int left = 0; left < from.length; left += 2 * width) {
                int middle = Math.min(left + width, from.length), right = Math.min(left + 2 * width, from.length);
                int i = left, k = middle;
                for (int next = left; next < right; next++) {
                    to[next] = i < middle && (k >= right || !isLess(from[k], from[i])) ? from[i++] : from[k++];
                }
            }
            int[] other = from;
            from = to;
            to = other;
        }
        for (int i = 0; i < from.length; i++) a[start + i] = from[i];
    }
    static int binarySearch(int[] a, int key) {
        int low = 0, high = a.length - 1;
        while (low <= high) {
            int middle = low + high >>> 1;
            if (isLess(a[middle], key)) low = middle + 1;
            else if (isLess(key, a[middle])) high = middle - 1;
            else return middle;
        }
        return -low - 1;
    }
    static long[] copyOf(long[] a, int length) {
        long[] copy = new long[length];
        for (int i = Math.min(length, a.length) - 1; i >= 0; i--) copy[i] = a[i];
        return copy;
    }
    static long[] copyOfRange(long[] a, int start, int end) {
        if (start > end) throw new IllegalArgumentException(start + " > " + end);
        if (start < 0 || start > a.length) throw new ArrayIndexOutOfBoundsException($range(start, a.length));
        long[] copy = new long[end - start];
        for (int i = Math.min(end, a.length) - 1; i >= start; i--) copy[i - start] = a[i];
        return copy;
    }
    static long[] $clone(long[] a) { return copyOf(a, a.length); }
    static void fill(long[] a, long value) { for (int i = 0; i < a.length; i++) a[i] = value; }
    static void fill(long[] a, int start, int end, long value) {
        checkRange(a.length, start, end);
        for (int i = start; i < end; i++) a[i] = value;
    }
    static boolean equals(long[] a, long[] b) {
        if (a == b) return true;
        if (a == null || b == null || a.length != b.length) return false;
        for (int i = 0; i < a.length; i++) if (a[i] != b[i]) return false;
        return true;
    }
    static int hashCode(long[] a) {
        if (a == null) return 0;
        int hash = 1;
        for (long e : a) hash = 31 * hash + Long.hashCode(e);
        return hash;
    }
    static String toString(long[] a) {
        if (a == null) return "null";
        StringBuilder text = new StringBuilder("[");
        for (int i = 0; i < a.length; i++) text.append(i == 0 ? "" : ", ").append(a[i]);
        return text.append(']').toString();
    }
    private static boolean isLess(long a, long b) { return a < b; }
    static void sort(long[] a) { sort(a, 0, a.length); }
    static void sort(long[] a, int start, int end) {
        checkRange(a.length, start, end);
        long[] from = copyOfRange(a, start, end), to = new long[end - start];
        for (int run = 0; run < from.length; run += 16) {
            int limit = Math.min(run + 16, from.length);
            for (int i = run + 1; i < limit; i++) {
                long moved = from[i];
                int k = i;
                for (; k > run && isLess(moved, from[k - 1]); k--) from[k] = from[k - 1];
                from[k] = moved;
            }
        }
        for (int width = 16; width < from.length; width *= 2) {
            for (int left = 0; left < from.length; left += 2 * width) {
                int middle = Math.min(left + width, from.length), right = Math.min(left + 2 * width, from.length);
                int i = left, k = middle;
                for (int next = left; next < right; next++) {
                    to[next] = i < middle && (k >= right || !isLess(from[k], from[i])) ? from[i++] : from[k++];
                }
            }
            long[] other = from;
            from = to;
            to = other;
        }
        for (int i = 0; i < from.length; i++) a[start + i] = from[i];
    }
    static int binarySearch(long[] a, long key) {
        int low = 0, high = a.length - 1;
        while (low <= high) {
            int middle = low + high >>> 1;
            if (isLess(a[middle], key)) low = middle + 1;
            else if (isLess(key, a[middle])) high = middle - 1;
            else return middle;
        }
        return -low - 1;
    }
    static double[] copyOf(double[] a, int length) {
        double[] copy = new double[length];
        for (int i = Math.min(length, a.length) - 1; i >= 0; i--) copy[i] = a[i];
        return copy;
    }
    static double[] copyOfRange(double[] a, int start, int end) {
        if (start > end) throw new IllegalArgumentException(start + " > " + end);
        if (start < 0 || start > a.length) throw new ArrayIndexOutOfBoundsException($range(start, a.length));
        double[] copy = new double[end - start];
        for (int i = Math.min(end, a.length) - 1; i >= start; i--) copy[i - start] = a[i];
        return copy;
    }
    static double[] $clone(double[] a) { return copyOf(a, a.length); }
    static void fill(double[] a, double value) { for (int i = 0; i < a.length; i++) a[i] = value; }
    static void fill(double[] a, int start, int end, double value) {
        checkRange(a.length, start, end);
        for (int i = start; i < end; i++) a[i] = value;
    }
    static boolean equals(double[] a, double[] b) {
        if (a == b) return true;
        if (a == null || b == null || a.length != b.length) return false;
        for (int i = 0; i < a.length; i++) if (Double.compare(a[i], b[i]) != 0) return false;
        return true;
    }
    static int hashCode(double[] a) {
        if (a == null) return 0;
        int hash = 1;
        for (double e : a) hash = 31 * hash + Double.hashCode(e);
        return hash;
    }
    static String toString(double[] a) {
        if (a == null) return "null";
        StringBuilder text = new StringBuilder("[");
        for (int i = 0; i < a.length; i++) text.append(i == 0 ? "" : ", ").append(a[i]);
        return text.append(']').toString();
    }
    private static boolean isLess(double a, double b) { return Double.compare(a, b) < 0; }
    static void sort(double[] a) { sort(a, 0, a.length); }
    static void sort(double[] a, int start, int end) {
        checkRange(a.length, start, end);
        double[] from = copyOfRange(a, start, end), to = new double[end - start];
        for (int run = 0; run < from.length; run += 16) {
            int limit = Math.min(run + 16, from.length);
            for (int i = run + 1; i < limit; i++) {
                double moved = from[i];
                int k = i;
                for (; k > run && isLess(moved, from[k - 1]); k--) from[k] = from[k - 1];
                from[k] = moved;
            }
        }
        for (int width = 16; width < from.length; width *= 2) {
            for (int left = 0; left < from.length; left += 2 * width) {
                int middle = Math.min(left + width, from.length), right = Math.min(left + 2 * width, from.length);
                int i = left, k = middle;
                for (int next = left; next < right; next++) {
                    to[next] = i < middle && (k >= right || !isLess(from[k], from[i])) ? from[i++] : from[k++];
                }
            }
            double[] other = from;
            from = to;
            to = other;
        }
        for (int i = 0; i < from.length; i++) a[start + i] = from[i];
    }
    static int binarySearch(double[] a, double key) {
        int low = 0, high = a.length - 1;
        while (low <= high) {
            int middle = low + high >>> 1;
            if (isLess(a[middle], key)) low = middle + 1;
            else if (isLess(key, a[middle])) high = middle - 1;
            else return middle;
        }
        return -low - 1;
    }
    static char[] copyOf(char[] a, int length) {
        char[] copy = new char[length];
        for (int i = Math.min(length, a.length) - 1; i >= 0; i--) copy[i] = a[i];
        return copy;
    }
    static char[] copyOfRange(char[] a, int start, int end) {
        if (start > end) throw new IllegalArgumentException(start + " > " + end);
        if (start < 0 || start > a.length) throw new ArrayIndexOutOfBoundsException($range(start, a.length));
        char[] copy = new char[end - start];
        for (int i = Math.min(end, a.length) - 1; i >= start; i--) copy[i - start] = a[i];
        return copy;
    }
    static char[] $clone(char[] a) { return copyOf(a, a.length); }
    static void fill(char[] a, char value) { for (int i = 0; i < a.length; i++) a[i] = value; }
    static void fill(char[] a, int start, int end, char value) {
        checkRange(a.length, start, end);
        for (int i = start; i < end; i++) a[i] = value;
    }
    static boolean equals(char[] a, char[] b) {
        if (a == b) return true;
        if (a == null || b == null || a.length != b.length) return false;
        for (int i = 0; i < a.length; i++) if (a[i] != b[i]) return false;
        return true;
    }
    static int hashCode(char[] a) {
        if (a == null) return 0;
        int hash = 1;
        for (char e : a) hash = 31 * hash + Character.hashCode(e);
        return hash;
    }
    static String toString(char[] a) {
        if (a == null) return "null";
        StringBuilder text = new StringBuilder("[");
        for (int i = 0; i < a.length; i++) text.append(i == 0 ? "" : ", ").append(a[i]);
        return text.append(']').toString();
    }
    private static boolean isLess(char a, char b) { return a < b; }
    static void sort(char[] a) { sort(a, 0, a.length); }
    static void sort(char[] a, int start, int end) {
        checkRange(a.length, start, end);
        char[] from = copyOfRange(a, start, end), to = new char[end - start];
        for (int run = 0; run < from.length; run += 16) {
            int limit = Math.min(run + 16, from.length);
            for (int i = run + 1; i < limit; i++) {
                char moved = from[i];
                int k = i;
                for (; k > run && isLess(moved, from[k - 1]); k--) from[k] = from[k - 1];
                from[k] = moved;
            }
        }
        for (int width = 16; width < from.length; width *= 2) {
            for (int left = 0; left < from.length; left += 2 * width) {
                int middle = Math.min(left + width, from.length), right = Math.min(left + 2 * width, from.length);
                int i = left, k = middle;
                for (int next = left; next < right; next++) {
                    to[next] = i < middle && (k >= right || !isLess(from[k], from[i])) ? from[i++] : from[k++];
                }
            }
            char[] other = from;
            from = to;
            to = other;
        }
        for (int i = 0; i < from.length; i++) a[start + i] = from[i];
    }
    static int binarySearch(char[] a, char key) {
        int low = 0, high = a.length - 1;
        while (low <= high) {
            int middle = low + high >>> 1;
            if (isLess(a[middle], key)) low = middle + 1;
            else if (isLess(key, a[middle])) high = middle - 1;
            else return middle;
        }
        return -low - 1;
    }
    static byte[] copyOf(byte[] a, int length) {
        byte[] copy = new byte[length];
        for (int i = Math.min(length, a.length) - 1; i >= 0; i--) copy[i] = a[i];
        return copy;
    }
    static byte[] copyOfRange(byte[] a, int start, int end) {
        if (start > end) throw new IllegalArgumentException(start + " > " + end);
        if (start < 0 || start > a.length) throw new ArrayIndexOutOfBoundsException($range(start, a.length));
        byte[] copy = new byte[end - start];
        for (int i = Math.min(end, a.length) - 1; i >= start; i--) copy[i - start] = a[i];
        return copy;
    }
    static byte[] $clone(byte[] a) { return copyOf(a, a.length); }
    static void fill(byte[] a, byte value) { for (int i = 0; i < a.length; i++) a[i] = value; }
    static void fill(byte[] a, int start, int end, byte value) {
        checkRange(a.length, start, end);
        for (int i = start; i < end; i++) a[i] = value;
    }
    static boolean equals(byte[] a, byte[] b) {
        if (a == b) return true;
        if (a == null || b == null || a.length != b.length) return false;
        for (int i = 0; i < a.length; i++) if (a[i] != b[i]) return false;
        return true;
    }
    static int hashCode(byte[] a) {
        if (a == null) return 0;
        int hash = 1;
        for (byte e : a) hash = 31 * hash + Byte.hashCode(e);
        return hash;
    }
    static String toString(byte[] a) {
        if (a == null) return "null";
        StringBuilder text = new StringBuilder("[");
        for (int i = 0; i < a.length; i++) text.append(i == 0 ? "" : ", ").append(a[i]);
        return text.append(']').toString();
    }
    private static boolean isLess(byte a, byte b) { return a < b; }
    static void sort(byte[] a) { sort(a, 0, a.length); }
    static void sort(byte[] a, int start, int end) {
        checkRange(a.length, start, end);
        byte[] from = copyOfRange(a, start, end), to = new byte[end - start];
        for (int run = 0; run < from.length; run += 16) {
            int limit = Math.min(run + 16, from.length);
            for (int i = run + 1; i < limit; i++) {
                byte moved = from[i];
                int k = i;
                for (; k > run && isLess(moved, from[k - 1]); k--) from[k] = from[k - 1];
                from[k] = moved;
            }
        }
        for (int width = 16; width < from.length; width *= 2) {
            for (int left = 0; left < from.length; left += 2 * width) {
                int middle = Math.min(left + width, from.length), right = Math.min(left + 2 * width, from.length);
                int i = left, k = middle;
                for (int next = left; next < right; next++) {
                    to[next] = i < middle && (k >= right || !isLess(from[k], from[i])) ? from[i++] : from[k++];
                }
            }
            byte[] other = from;
            from = to;
            to = other;
        }
        for (int i = 0; i < from.length; i++) a[start + i] = from[i];
    }
    static int binarySearch(byte[] a, byte key) {
        int low = 0, high = a.length - 1;
        while (low <= high) {
            int middle = low + high >>> 1;
            if (isLess(a[middle], key)) low = middle + 1;
            else if (isLess(key, a[middle])) high = middle - 1;
            else return middle;
        }
        return -low - 1;
    }
    static short[] copyOf(short[] a, int length) {
        short[] copy = new short[length];
        for (int i = Math.min(length, a.length) - 1; i >= 0; i--) copy[i] = a[i];
        return copy;
    }
    static short[] copyOfRange(short[] a, int start, int end) {
        if (start > end) throw new IllegalArgumentException(start + " > " + end);
        if (start < 0 || start > a.length) throw new ArrayIndexOutOfBoundsException($range(start, a.length));
        short[] copy = new short[end - start];
        for (int i = Math.min(end, a.length) - 1; i >= start; i--) copy[i - start] = a[i];
        return copy;
    }
    static short[] $clone(short[] a) { return copyOf(a, a.length); }
    static void fill(short[] a, short value) { for (int i = 0; i < a.length; i++) a[i] = value; }
    static void fill(short[] a, int start, int end, short value) {
        checkRange(a.length, start, end);
        for (int i = start; i < end; i++) a[i] = value;
    }
    static boolean equals(short[] a, short[] b) {
        if (a == b) return true;
        if (a == null || b == null || a.length != b.length) return false;
        for (int i = 0; i < a.length; i++) if (a[i] != b[i]) return false;
        return true;
    }
    static int hashCode(short[] a) {
        if (a == null) return 0;
        int hash = 1;
        for (short e : a) hash = 31 * hash + Short.hashCode(e);
        return hash;
    }
    static String toString(short[] a) {
        if (a == null) return "null";
        StringBuilder text = new StringBuilder("[");
        for (int i = 0; i < a.length; i++) text.append(i == 0 ? "" : ", ").append(a[i]);
        return text.append(']').toString();
    }
    private static boolean isLess(short a, short b) { return a < b; }
    static void sort(short[] a) { sort(a, 0, a.length); }
    static void sort(short[] a, int start, int end) {
        checkRange(a.length, start, end);
        short[] from = copyOfRange(a, start, end), to = new short[end - start];
        for (int run = 0; run < from.length; run += 16) {
            int limit = Math.min(run + 16, from.length);
            for (int i = run + 1; i < limit; i++) {
                short moved = from[i];
                int k = i;
                for (; k > run && isLess(moved, from[k - 1]); k--) from[k] = from[k - 1];
                from[k] = moved;
            }
        }
        for (int width = 16; width < from.length; width *= 2) {
            for (int left = 0; left < from.length; left += 2 * width) {
                int middle = Math.min(left + width, from.length), right = Math.min(left + 2 * width, from.length);
                int i = left, k = middle;
                for (int next = left; next < right; next++) {
                    to[next] = i < middle && (k >= right || !isLess(from[k], from[i])) ? from[i++] : from[k++];
                }
            }
            short[] other = from;
            from = to;
            to = other;
        }
        for (int i = 0; i < from.length; i++) a[start + i] = from[i];
    }
    static int binarySearch(short[] a, short key) {
        int low = 0, high = a.length - 1;
        while (low <= high) {
            int middle = low + high >>> 1;
            if (isLess(a[middle], key)) low = middle + 1;
            else if (isLess(key, a[middle])) high = middle - 1;
            else return middle;
        }
        return -low - 1;
    }
    static float[] copyOf(float[] a, int length) {
        float[] copy = new float[length];
        for (int i = Math.min(length, a.length) - 1; i >= 0; i--) copy[i] = a[i];
        return copy;
    }
    static float[] copyOfRange(float[] a, int start, int end) {
        if (start > end) throw new IllegalArgumentException(start + " > " + end);
        if (start < 0 || start > a.length) throw new ArrayIndexOutOfBoundsException($range(start, a.length));
        float[] copy = new float[end - start];
        for (int i = Math.min(end, a.length) - 1; i >= start; i--) copy[i - start] = a[i];
        return copy;
    }
    static float[] $clone(float[] a) { return copyOf(a, a.length); }
    static void fill(float[] a, float value) { for (int i = 0; i < a.length; i++) a[i] = value; }
    static void fill(float[] a, int start, int end, float value) {
        checkRange(a.length, start, end);
        for (int i = start; i < end; i++) a[i] = value;
    }
    static boolean equals(float[] a, float[] b) {
        if (a == b) return true;
        if (a == null || b == null || a.length != b.length) return false;
        for (int i = 0; i < a.length; i++) if (Float.compare(a[i], b[i]) != 0) return false;
        return true;
    }
    static int hashCode(float[] a) {
        if (a == null) return 0;
        int hash = 1;
        for (float e : a) hash = 31 * hash + Float.hashCode(e);
        return hash;
    }
    static String toString(float[] a) {
        if (a == null) return "null";
        StringBuilder text = new StringBuilder("[");
        for (int i = 0; i < a.length; i++) text.append(i == 0 ? "" : ", ").append(a[i]);
        return text.append(']').toString();
    }
    private static boolean isLess(float a, float b) { return Float.compare(a, b) < 0; }
    static void sort(float[] a) { sort(a, 0, a.length); }
    static void sort(float[] a, int start, int end) {
        checkRange(a.length, start, end);
        float[] from = copyOfRange(a, start, end), to = new float[end - start];
        for (int run = 0; run < from.length; run += 16) {
            int limit = Math.min(run + 16, from.length);
            for (int i = run + 1; i < limit; i++) {
                float moved = from[i];
                int k = i;
                for (; k > run && isLess(moved, from[k - 1]); k--) from[k] = from[k - 1];
                from[k] = moved;
            }
        }
        for (int width = 16; width < from.length; width *= 2) {
            for (int left = 0; left < from.length; left += 2 * width) {
                int middle = Math.min(left + width, from.length), right = Math.min(left + 2 * width, from.length);
                int i = left, k = middle;
                for (int next = left; next < right; next++) {
                    to[next] = i < middle && (k >= right || !isLess(from[k], from[i])) ? from[i++] : from[k++];
                }
            }
            float[] other = from;
            from = to;
            to = other;
        }
        for (int i = 0; i < from.length; i++) a[start + i] = from[i];
    }
    static int binarySearch(float[] a, float key) {
        int low = 0, high = a.length - 1;
        while (low <= high) {
            int middle = low + high >>> 1;
            if (isLess(a[middle], key)) low = middle + 1;
            else if (isLess(key, a[middle])) high = middle - 1;
            else return middle;
        }
        return -low - 1;
    }
    static boolean[] copyOf(boolean[] a, int length) {
        boolean[] copy = new boolean[length];
        for (int i = Math.min(length, a.length) - 1; i >= 0; i--) copy[i] = a[i];
        return copy;
    }
    static boolean[] copyOfRange(boolean[] a, int start, int end) {
        if (start > end) throw new IllegalArgumentException(start + " > " + end);
        if (start < 0 || start > a.length) throw new ArrayIndexOutOfBoundsException($range(start, a.length));
        boolean[] copy = new boolean[end - start];
        for (int i = Math.min(end, a.length) - 1; i >= start; i--) copy[i - start] = a[i];
        return copy;
    }
    static boolean[] $clone(boolean[] a) { return copyOf(a, a.length); }
    static void fill(boolean[] a, boolean value) { for (int i = 0; i < a.length; i++) a[i] = value; }
    static void fill(boolean[] a, int start, int end, boolean value) {
        checkRange(a.length, start, end);
        for (int i = start; i < end; i++) a[i] = value;
    }
    static boolean equals(boolean[] a, boolean[] b) {
        if (a == b) return true;
        if (a == null || b == null || a.length != b.length) return false;
        for (int i = 0; i < a.length; i++) if (a[i] != b[i]) return false;
        return true;
    }
    static int hashCode(boolean[] a) {
        if (a == null) return 0;
        int hash = 1;
        for (boolean e : a) hash = 31 * hash + Boolean.hashCode(e);
        return hash;
    }
    static String toString(boolean[] a) {
        if (a == null) return "null";
        StringBuilder text = new StringBuilder("[");
        for (int i = 0; i < a.length; i++) text.append(i == 0 ? "" : ", ").append(a[i]);
        return text.append(']').toString();
    }
}
