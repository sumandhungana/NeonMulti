// The part of java.util.stream that NeonMulti provides. This is our own code. Each operation
// asks the one before it for the next element, so that nothing runs before it is needed and
// effects of the functions happen in the same order as in Java.

abstract class BaseStream<T, S extends BaseStream<T, S>> implements AutoCloseable {
    // The stream at the start, which knows what to do when any of them is closed.
    private final BaseStream<?, ?> $source;
    private boolean $isUsed, $isParallel;
    private Runnable $closing;
    // Whether the elements are known to be in their natural order.
    final boolean $isSorted;

    BaseStream(BaseStream<?, ?> from, boolean isSorted) {
        if (from != null) from.$use();
        $source = from == null ? this : from.$source;
        $isSorted = isSorted;
    }
    void $use() {
        if ($isUsed) throw new IllegalStateException("stream has already been operated upon or closed");
        $isUsed = true;
    }
    // Moves to the next element, which is then in `$value`.
    abstract boolean $advance();
    // The number of elements if it is known without looking at them, or -1.
    long $count() { return -1; }

    public abstract Iterator<T> iterator();
    @SuppressWarnings("unchecked")
    private S $self() { return (S) this; }
    public S sequential() { $source.$isParallel = false; return $self(); }
    public S parallel() { $source.$isParallel = true; return $self(); }
    public boolean isParallel() { return $source.$isParallel; }
    public S unordered() { return $self(); }
    public S onClose(Runnable action) {
        if ($isUsed) throw new IllegalStateException("stream has already been operated upon or closed");
        Objects.requireNonNull(action);
        Runnable first = $source.$closing;
        $source.$closing = first == null ? action : () -> {
            try {
                first.run();
            } catch (Throwable e) {
                try {
                    action.run();
                } catch (Throwable other) {
                    if (e != other) e.addSuppressed(other);
                }
                throw e;
            }
            action.run();
        };
        return $self();
    }
    public void close() {
        $isUsed = true;
        Runnable action = $source.$closing;
        $source.$closing = null;
        if (action != null) action.run();
    }
}

abstract class Stream<T> extends BaseStream<T, Stream<T>> {
    T $value;

    Stream(BaseStream<?, ?> from, boolean isSorted) { super(from, isSorted); }

    public Stream<T> filter(Predicate<? super T> condition) {
        Objects.requireNonNull(condition);
        return new Stream<T>(this, $isSorted) {
            boolean $advance() {
                while (Stream.this.$advance()) {
                    T value = Stream.this.$value;
                    if (condition.test(value)) {
                        $value = value;
                        return true;
                    }
                }
                return false;
            }
        };
    }
    public Stream<T> sorted() {
        if ($isSorted) return skip(0);
        return new Stream<T>(this, true) {
            private Object[] sorted;
            private int next;
            boolean $advance() {
                if (sorted == null) {
                    sorted = Stream.this.$rest();
                    Arrays.sort(sorted);
                }
                if (next == sorted.length) return false;
                $value = (T) sorted[next++];
                return true;
            }
            long $count() { return Stream.this.$count(); }
        };
    }
    public Stream<T> peek(Consumer<? super T> action) {
        Objects.requireNonNull(action);
        return new Stream<T>(this, $isSorted) {
            boolean $advance() {
                if (!Stream.this.$advance()) return false;
                $value = Stream.this.$value;
                action.accept($value);
                return true;
            }
            long $count() { return Stream.this.$count(); }
        };
    }
    public Stream<T> limit(long size) {
        if (size < 0) throw new IllegalArgumentException(Long.toString(size));
        return new Stream<T>(this, $isSorted) {
            private long left = size;
            boolean $advance() {
                if (left == 0 || !Stream.this.$advance()) return false;
                left--;
                $value = Stream.this.$value;
                return true;
            }
            long $count() { return Math.min(size, Stream.this.$count()); }
        };
    }
    public Stream<T> skip(long size) {
        if (size < 0) throw new IllegalArgumentException(Long.toString(size));
        return new Stream<T>(this, $isSorted) {
            private long left = size;
            boolean $advance() {
                for (; left > 0; left--) if (!Stream.this.$advance()) return false;
                if (!Stream.this.$advance()) return false;
                $value = Stream.this.$value;
                return true;
            }
            long $count() {
                long count = Stream.this.$count();
                return count < 0 ? count : Math.max(0, count - size);
            }
        };
    }
    public Stream<T> takeWhile(Predicate<? super T> condition) {
        Objects.requireNonNull(condition);
        return new Stream<T>(this, $isSorted) {
            private boolean isDone;
            boolean $advance() {
                if (isDone || !Stream.this.$advance()) return false;
                $value = Stream.this.$value;
                isDone = !condition.test($value);
                return !isDone;
            }
        };
    }
    public Stream<T> dropWhile(Predicate<? super T> condition) {
        Objects.requireNonNull(condition);
        return new Stream<T>(this, $isSorted) {
            private boolean isTaking;
            boolean $advance() {
                while (Stream.this.$advance()) {
                    $value = Stream.this.$value;
                    if (isTaking || !condition.test($value)) {
                        isTaking = true;
                        return true;
                    }
                }
                return false;
            }
        };
    }
    public void forEach(Consumer<? super T> action) {
        Objects.requireNonNull(action);
        $use();
        while ($advance()) action.accept($value);
    }
    public void forEachOrdered(Consumer<? super T> action) { forEach(action); }
    public long count() {
        $use();
        long count = $count();
        if (count < 0) for (count = 0; $advance(); ) count++;
        return count;
    }
    public boolean anyMatch(Predicate<? super T> condition) {
        Objects.requireNonNull(condition);
        $use();
        while ($advance()) if (condition.test($value)) return true;
        return false;
    }
    public boolean allMatch(Predicate<? super T> condition) {
        Objects.requireNonNull(condition);
        $use();
        while ($advance()) if (!condition.test($value)) return false;
        return true;
    }
    public boolean noneMatch(Predicate<? super T> condition) { return !anyMatch(condition); }
    // All elements that are left.
    Object[] $rest() {
        long count = $count();
        if (count > Integer.MAX_VALUE - 8) throw new IllegalArgumentException("Stream size exceeds max array size");
        Object[] rest = new Object[count < 0 ? 10 : (int) count];
        int size = 0;
        while ($advance()) {
            if (size == rest.length) rest = Arrays.copyOf(rest, size + (size >> 1) + 8);
            rest[size++] = $value;
        }
        return size == rest.length ? rest : Arrays.copyOf(rest, size);
    }

    public <R> Stream<R> map(Function<? super T, ? extends R> change) {
        Objects.requireNonNull(change);
        return new Stream<R>(this, false) {
            boolean $advance() {
                if (!Stream.this.$advance()) return false;
                $value = change.apply(Stream.this.$value);
                return true;
            }
            long $count() { return Stream.this.$count(); }
        };
    }
    public IntStream mapToInt(ToIntFunction<? super T> change) {
        Objects.requireNonNull(change);
        return new IntStream(this, false) {
            boolean $advance() {
                if (!Stream.this.$advance()) return false;
                $value = change.applyAsInt(Stream.this.$value);
                return true;
            }
            long $count() { return Stream.this.$count(); }
        };
    }
    public LongStream mapToLong(ToLongFunction<? super T> change) {
        Objects.requireNonNull(change);
        return new LongStream(this, false) {
            boolean $advance() {
                if (!Stream.this.$advance()) return false;
                $value = change.applyAsLong(Stream.this.$value);
                return true;
            }
            long $count() { return Stream.this.$count(); }
        };
    }
    public DoubleStream mapToDouble(ToDoubleFunction<? super T> change) {
        Objects.requireNonNull(change);
        return new DoubleStream(this, false) {
            boolean $advance() {
                if (!Stream.this.$advance()) return false;
                $value = change.applyAsDouble(Stream.this.$value);
                return true;
            }
            long $count() { return Stream.this.$count(); }
        };
    }
    public <R> Stream<R> flatMap(Function<? super T, ? extends Stream<? extends R>> change) {
        Objects.requireNonNull(change);
        return new Stream<R>(this, false) {
            private Stream<? extends R> inner;
            boolean $advance() {
                while (true) {
                    if (inner != null) {
                        if (inner.$advance()) {
                            $value = inner.$value;
                            return true;
                        }
                        inner.close();
                        inner = null;
                    }
                    if (!Stream.this.$advance()) return false;
                    inner = change.apply(Stream.this.$value);
                    if (inner != null) inner.$use();
                }
            }
        };
    }
    public IntStream flatMapToInt(Function<? super T, ? extends IntStream> change) {
        Objects.requireNonNull(change);
        return new IntStream(this, false) {
            private IntStream inner;
            boolean $advance() {
                while (true) {
                    if (inner != null) {
                        if (inner.$advance()) {
                            $value = inner.$value;
                            return true;
                        }
                        inner.close();
                        inner = null;
                    }
                    if (!Stream.this.$advance()) return false;
                    inner = change.apply(Stream.this.$value);
                    if (inner != null) inner.$use();
                }
            }
        };
    }
    public LongStream flatMapToLong(Function<? super T, ? extends LongStream> change) {
        Objects.requireNonNull(change);
        return new LongStream(this, false) {
            private LongStream inner;
            boolean $advance() {
                while (true) {
                    if (inner != null) {
                        if (inner.$advance()) {
                            $value = inner.$value;
                            return true;
                        }
                        inner.close();
                        inner = null;
                    }
                    if (!Stream.this.$advance()) return false;
                    inner = change.apply(Stream.this.$value);
                    if (inner != null) inner.$use();
                }
            }
        };
    }
    public DoubleStream flatMapToDouble(Function<? super T, ? extends DoubleStream> change) {
        Objects.requireNonNull(change);
        return new DoubleStream(this, false) {
            private DoubleStream inner;
            boolean $advance() {
                while (true) {
                    if (inner != null) {
                        if (inner.$advance()) {
                            $value = inner.$value;
                            return true;
                        }
                        inner.close();
                        inner = null;
                    }
                    if (!Stream.this.$advance()) return false;
                    inner = change.apply(Stream.this.$value);
                    if (inner != null) inner.$use();
                }
            }
        };
    }
    public Stream<T> distinct() {
        return new Stream<T>(this, $isSorted) {
            private final HashSet<T> seen = new HashSet<>();
            boolean $advance() {
                while (Stream.this.$advance()) {
                    $value = Stream.this.$value;
                    if (seen.add($value)) return true;
                }
                return false;
            }
        };
    }
    public Stream<T> sorted(Comparator<? super T> order) {
        return new Stream<T>(this, false) {
            private Object[] sorted;
            private int next;
            boolean $advance() {
                if (sorted == null) {
                    sorted = Stream.this.$rest();
                    Arrays.sort((T[]) sorted, order);
                }
                if (next == sorted.length) return false;
                $value = (T) sorted[next++];
                return true;
            }
            long $count() { return Stream.this.$count(); }
        };
    }

    public Object[] toArray() {
        $use();
        return $rest();
    }
    @SuppressWarnings("unchecked")
    public <A> A[] toArray(IntFunction<A[]> create) {
        $use();
        Object[] rest = $rest();
        A[] array = create.apply(rest.length);
        for (int i = 0; i < rest.length; i++) array[i] = (A) rest[i];
        return array;
    }
    public List<T> toList() {
        $use();
        return new $FixedListView<T>(new $FixedList<T>($rest(), true));
    }
    public T reduce(T first, BinaryOperator<T> join) {
        Objects.requireNonNull(join);
        $use();
        T all = first;
        while ($advance()) all = join.apply(all, $value);
        return all;
    }
    public Optional<T> reduce(BinaryOperator<T> join) {
        Objects.requireNonNull(join);
        $use();
        if (!$advance()) return Optional.<T>empty();
        T all = $value;
        while ($advance()) all = join.apply(all, $value);
        return Optional.<T>of(all);
    }
    public <U> U reduce(U first, BiFunction<U, ? super T, U> add, BinaryOperator<U> join) {
        Objects.requireNonNull(add);
        Objects.requireNonNull(join);
        $use();
        U all = first;
        while ($advance()) all = add.apply(all, $value);
        return all;
    }
    public <R> R collect(Supplier<R> create, BiConsumer<R, ? super T> add, BiConsumer<R, R> join) {
        Objects.requireNonNull(join);
        $use();
        R all = create.get();
        while ($advance()) add.accept(all, $value);
        return all;
    }
    @SuppressWarnings("unchecked")
    public <R, A> R collect(Collector<? super T, A, R> collector) {
        $use();
        A all = collector.supplier().get();
        BiConsumer<A, ? super T> add = collector.accumulator();
        while ($advance()) add.accept(all, $value);
        return Collectors.<A, R>$finish(collector, all);
    }
    public Optional<T> min(Comparator<? super T> order) { return reduce(BinaryOperator.<T>minBy(order)); }
    public Optional<T> max(Comparator<? super T> order) { return reduce(BinaryOperator.<T>maxBy(order)); }
    public Optional<T> findFirst() {
        $use();
        return $advance() ? Optional.<T>of($value) : Optional.<T>empty();
    }
    public Optional<T> findAny() { return findFirst(); }
    public Iterator<T> iterator() {
        $use();
        return new Iterator<T>() {
            private boolean isReady, isDone;
            public boolean hasNext() {
                if (!isReady && !isDone) {
                    isReady = $advance();
                    isDone = !isReady;
                }
                return isReady;
            }
            public T next() {
                if (!hasNext()) throw new NoSuchElementException();
                isReady = false;
                return $value;
            }
        };
    }

    static <T> Stream<T> empty() { return Stream.<T>$of(new Object[0], 0, 0); }
    static <T> Stream<T> of(T value) {
        return new Stream<T>(null, false) {
            private boolean isDone;
            boolean $advance() {
                if (isDone) return false;
                isDone = true;
                $value = value;
                return true;
            }
            long $count() { return 1; }
        };
    }
    static <T> Stream<T> of(T... values) { return Stream.<T>$of(values, 0, values.length); }
    // The elements of an array from one position up to another.
    static <T> Stream<T> $of(Object[] values, int start, int end) {
        return new Stream<T>(null, false) {
            private int next = start;
            boolean $advance() {
                if (next == end) return false;
                $value = (T) values[next++];
                return true;
            }
            long $count() { return end - start; }
        };
    }
    static <T> Stream<T> iterate(T first, UnaryOperator<T> next) {
        Objects.requireNonNull(next);
        return new Stream<T>(null, false) {
            private boolean isStarted;
            boolean $advance() {
                $value = isStarted ? next.apply($value) : first;
                return isStarted = true;
            }
        };
    }
    static <T> Stream<T> iterate(T first, Predicate<? super T> hasNext, UnaryOperator<T> next) {
        Objects.requireNonNull(next);
        Objects.requireNonNull(hasNext);
        return new Stream<T>(null, false) {
            private boolean isStarted, isDone;
            boolean $advance() {
                if (isDone) return false;
                $value = isStarted ? next.apply($value) : first;
                isStarted = true;
                isDone = !hasNext.test($value);
                return !isDone;
            }
        };
    }
    static <T> Stream<T> generate(Supplier<? extends T> create) {
        Objects.requireNonNull(create);
        return new Stream<T>(null, false) {
            boolean $advance() {
                $value = create.get();
                return true;
            }
        };
    }
    static <T> Stream<T> concat(Stream<? extends T> first, Stream<? extends T> second) {
        first.$use();
        second.$use();
        Stream<T> both = new Stream<T>(null, false) {
            private boolean isSecond;
            boolean $advance() {
                if (!isSecond) {
                    if (first.$advance()) {
                        $value = first.$value;
                        return true;
                    }
                    isSecond = true;
                }
                if (!second.$advance()) return false;
                $value = second.$value;
                return true;
            }
            long $count() {
                long a = first.$count(), b = second.$count();
                return a < 0 || b < 0 ? -1 : a + b;
            }
        };
        return both.onClose(first::close).onClose(second::close);
    }

    static <T> Stream<T> ofNullable(T value) { return value == null ? Stream.<T>empty() : Stream.<T>of(value); }
    static <T> Stream<T> $of(Collection<T> source, boolean isSorted) {
        return new Stream<T>(null, isSorted) {
            private Iterator<T> iterator;
            boolean $advance() {
                if (iterator == null) iterator = source.iterator();
                if (!iterator.hasNext()) return false;
                $value = iterator.next();
                return true;
            }
            long $count() { return source.size(); }
        };
    }
    static <T> Stream.Builder<T> builder() { return new Stream.Builder<T>(); }

    static class Builder<T> implements Consumer<T> {
        private ArrayList<T> elements = new ArrayList<>();
        private Builder() { }
        public void accept(T element) {
            if (elements == null) throw new IllegalStateException();
            elements.add(element);
        }
        public Builder<T> add(T element) {
            accept(element);
            return this;
        }
        public Stream<T> build() {
            if (elements == null) throw new IllegalStateException();
            Stream<T> stream = elements.stream();
            elements = null;
            return stream;
        }
    }
}

abstract class IntStream extends BaseStream<Integer, IntStream> {
    int $value;

    IntStream(BaseStream<?, ?> from, boolean isSorted) { super(from, isSorted); }

    public IntStream filter(IntPredicate condition) {
        Objects.requireNonNull(condition);
        return new IntStream(this, $isSorted) {
            boolean $advance() {
                while (IntStream.this.$advance()) {
                    int value = IntStream.this.$value;
                    if (condition.test(value)) {
                        $value = value;
                        return true;
                    }
                }
                return false;
            }
        };
    }
    public IntStream sorted() {
        if ($isSorted) return skip(0);
        return new IntStream(this, true) {
            private int[] sorted;
            private int next;
            boolean $advance() {
                if (sorted == null) {
                    sorted = IntStream.this.$rest();
                    Arrays.sort(sorted);
                }
                if (next == sorted.length) return false;
                $value = sorted[next++];
                return true;
            }
            long $count() { return IntStream.this.$count(); }
        };
    }
    public IntStream peek(IntConsumer action) {
        Objects.requireNonNull(action);
        return new IntStream(this, $isSorted) {
            boolean $advance() {
                if (!IntStream.this.$advance()) return false;
                $value = IntStream.this.$value;
                action.accept($value);
                return true;
            }
            long $count() { return IntStream.this.$count(); }
        };
    }
    public IntStream limit(long size) {
        if (size < 0) throw new IllegalArgumentException(Long.toString(size));
        return new IntStream(this, $isSorted) {
            private long left = size;
            boolean $advance() {
                if (left == 0 || !IntStream.this.$advance()) return false;
                left--;
                $value = IntStream.this.$value;
                return true;
            }
            long $count() { return Math.min(size, IntStream.this.$count()); }
        };
    }
    public IntStream skip(long size) {
        if (size < 0) throw new IllegalArgumentException(Long.toString(size));
        return new IntStream(this, $isSorted) {
            private long left = size;
            boolean $advance() {
                for (; left > 0; left--) if (!IntStream.this.$advance()) return false;
                if (!IntStream.this.$advance()) return false;
                $value = IntStream.this.$value;
                return true;
            }
            long $count() {
                long count = IntStream.this.$count();
                return count < 0 ? count : Math.max(0, count - size);
            }
        };
    }
    public IntStream takeWhile(IntPredicate condition) {
        Objects.requireNonNull(condition);
        return new IntStream(this, $isSorted) {
            private boolean isDone;
            boolean $advance() {
                if (isDone || !IntStream.this.$advance()) return false;
                $value = IntStream.this.$value;
                isDone = !condition.test($value);
                return !isDone;
            }
        };
    }
    public IntStream dropWhile(IntPredicate condition) {
        Objects.requireNonNull(condition);
        return new IntStream(this, $isSorted) {
            private boolean isTaking;
            boolean $advance() {
                while (IntStream.this.$advance()) {
                    $value = IntStream.this.$value;
                    if (isTaking || !condition.test($value)) {
                        isTaking = true;
                        return true;
                    }
                }
                return false;
            }
        };
    }
    public void forEach(IntConsumer action) {
        Objects.requireNonNull(action);
        $use();
        while ($advance()) action.accept($value);
    }
    public void forEachOrdered(IntConsumer action) { forEach(action); }
    public long count() {
        $use();
        long count = $count();
        if (count < 0) for (count = 0; $advance(); ) count++;
        return count;
    }
    public boolean anyMatch(IntPredicate condition) {
        Objects.requireNonNull(condition);
        $use();
        while ($advance()) if (condition.test($value)) return true;
        return false;
    }
    public boolean allMatch(IntPredicate condition) {
        Objects.requireNonNull(condition);
        $use();
        while ($advance()) if (!condition.test($value)) return false;
        return true;
    }
    public boolean noneMatch(IntPredicate condition) { return !anyMatch(condition); }
    // All elements that are left.
    int[] $rest() {
        long count = $count();
        if (count > Integer.MAX_VALUE - 8) throw new IllegalArgumentException("Stream size exceeds max array size");
        int[] rest = new int[count < 0 ? 10 : (int) count];
        int size = 0;
        while ($advance()) {
            if (size == rest.length) rest = Arrays.copyOf(rest, size + (size >> 1) + 8);
            rest[size++] = $value;
        }
        return size == rest.length ? rest : Arrays.copyOf(rest, size);
    }

    public IntStream map(IntUnaryOperator change) {
        Objects.requireNonNull(change);
        return new IntStream(this, false) {
            boolean $advance() {
                if (!IntStream.this.$advance()) return false;
                $value = change.applyAsInt(IntStream.this.$value);
                return true;
            }
            long $count() { return IntStream.this.$count(); }
        };
    }
    public <R> Stream<R> mapToObj(IntFunction<? extends R> change) {
        Objects.requireNonNull(change);
        return new Stream<R>(this, false) {
            boolean $advance() {
                if (!IntStream.this.$advance()) return false;
                $value = change.apply(IntStream.this.$value);
                return true;
            }
            long $count() { return IntStream.this.$count(); }
        };
    }
    public LongStream mapToLong(IntToLongFunction change) {
        Objects.requireNonNull(change);
        return new LongStream(this, false) {
            boolean $advance() {
                if (!IntStream.this.$advance()) return false;
                $value = change.applyAsLong(IntStream.this.$value);
                return true;
            }
            long $count() { return IntStream.this.$count(); }
        };
    }
    public DoubleStream mapToDouble(IntToDoubleFunction change) {
        Objects.requireNonNull(change);
        return new DoubleStream(this, false) {
            boolean $advance() {
                if (!IntStream.this.$advance()) return false;
                $value = change.applyAsDouble(IntStream.this.$value);
                return true;
            }
            long $count() { return IntStream.this.$count(); }
        };
    }
    public LongStream asLongStream() {
        return new LongStream(this, $isSorted) {
            boolean $advance() {
                if (!IntStream.this.$advance()) return false;
                $value = IntStream.this.$value;
                return true;
            }
            long $count() { return IntStream.this.$count(); }
        };
    }
    public DoubleStream asDoubleStream() {
        return new DoubleStream(this, $isSorted) {
            boolean $advance() {
                if (!IntStream.this.$advance()) return false;
                $value = IntStream.this.$value;
                return true;
            }
            long $count() { return IntStream.this.$count(); }
        };
    }
    public Stream<Integer> boxed() {
        return new Stream<Integer>(this, $isSorted) {
            boolean $advance() {
                if (!IntStream.this.$advance()) return false;
                $value = IntStream.this.$value;
                return true;
            }
            long $count() { return IntStream.this.$count(); }
        };
    }
    public IntStream flatMap(IntFunction<? extends IntStream> change) {
        Objects.requireNonNull(change);
        return new IntStream(this, false) {
            private IntStream inner;
            boolean $advance() {
                while (true) {
                    if (inner != null) {
                        if (inner.$advance()) {
                            $value = inner.$value;
                            return true;
                        }
                        inner.close();
                        inner = null;
                    }
                    if (!IntStream.this.$advance()) return false;
                    inner = change.apply(IntStream.this.$value);
                    if (inner != null) inner.$use();
                }
            }
        };
    }
    public IntStream distinct() {
        return new IntStream(this, $isSorted) {
            private final HashSet<Integer> seen = new HashSet<>();
            boolean $advance() {
                while (IntStream.this.$advance()) {
                    $value = IntStream.this.$value;
                    if (seen.add($value)) return true;
                }
                return false;
            }
        };
    }

    public int[] toArray() {
        $use();
        return $rest();
    }
    public int reduce(int first, IntBinaryOperator join) {
        Objects.requireNonNull(join);
        $use();
        int all = first;
        while ($advance()) all = join.applyAsInt(all, $value);
        return all;
    }
    public OptionalInt reduce(IntBinaryOperator join) {
        Objects.requireNonNull(join);
        $use();
        if (!$advance()) return OptionalInt.empty();
        int all = $value;
        while ($advance()) all = join.applyAsInt(all, $value);
        return OptionalInt.of(all);
    }
    public <R> R collect(Supplier<R> create, ObjIntConsumer<R> add, BiConsumer<R, R> join) {
        Objects.requireNonNull(join);
        $use();
        R all = create.get();
        while ($advance()) add.accept(all, $value);
        return all;
    }
    public OptionalInt min() {
        $use();
        if (!$advance()) return OptionalInt.empty();
        int min = $value;
        while ($advance()) min = Math.min(min, $value);
        return OptionalInt.of(min);
    }
    public OptionalInt max() {
        $use();
        if (!$advance()) return OptionalInt.empty();
        int max = $value;
        while ($advance()) max = Math.max(max, $value);
        return OptionalInt.of(max);
    }
    public IntSummaryStatistics summaryStatistics() {
        $use();
        IntSummaryStatistics all = new IntSummaryStatistics();
        while ($advance()) all.accept($value);
        return all;
    }
    public OptionalInt findFirst() {
        $use();
        return $advance() ? OptionalInt.of($value) : OptionalInt.empty();
    }
    public OptionalInt findAny() { return findFirst(); }
    public PrimitiveIterator.OfInt iterator() {
        $use();
        return new PrimitiveIterator.OfInt() {
            private boolean isReady, isDone;
            public boolean hasNext() {
                if (!isReady && !isDone) {
                    isReady = $advance();
                    isDone = !isReady;
                }
                return isReady;
            }
            public int nextInt() {
                if (!hasNext()) throw new NoSuchElementException();
                isReady = false;
                return $value;
            }
        };
    }
    public int sum() {
        $use();
        int sum = 0;
        while ($advance()) sum += $value;
        return sum;
    }
    public OptionalDouble average() {
        $use();
        long sum = 0, count = 0;
        for (; $advance(); count++) sum += $value;
        return count > 0 ? OptionalDouble.of((double) sum / count) : OptionalDouble.empty();
    }

    static IntStream empty() { return IntStream.$of(new int[0], 0, 0); }
    static IntStream of(int value) {
        return new IntStream(null, false) {
            private boolean isDone;
            boolean $advance() {
                if (isDone) return false;
                isDone = true;
                $value = value;
                return true;
            }
            long $count() { return 1; }
        };
    }
    static IntStream of(int... values) { return IntStream.$of(values, 0, values.length); }
    // The elements of an array from one position up to another.
    static IntStream $of(int[] values, int start, int end) {
        return new IntStream(null, false) {
            private int next = start;
            boolean $advance() {
                if (next == end) return false;
                $value = values[next++];
                return true;
            }
            long $count() { return end - start; }
        };
    }
    static IntStream iterate(int first, IntUnaryOperator next) {
        Objects.requireNonNull(next);
        return new IntStream(null, false) {
            private boolean isStarted;
            boolean $advance() {
                $value = isStarted ? next.applyAsInt($value) : first;
                return isStarted = true;
            }
        };
    }
    static IntStream iterate(int first, IntPredicate hasNext, IntUnaryOperator next) {
        Objects.requireNonNull(next);
        Objects.requireNonNull(hasNext);
        return new IntStream(null, false) {
            private boolean isStarted, isDone;
            boolean $advance() {
                if (isDone) return false;
                $value = isStarted ? next.applyAsInt($value) : first;
                isStarted = true;
                isDone = !hasNext.test($value);
                return !isDone;
            }
        };
    }
    static IntStream generate(IntSupplier create) {
        Objects.requireNonNull(create);
        return new IntStream(null, false) {
            boolean $advance() {
                $value = create.getAsInt();
                return true;
            }
        };
    }
    static IntStream concat(IntStream first, IntStream second) {
        first.$use();
        second.$use();
        IntStream both = new IntStream(null, false) {
            private boolean isSecond;
            boolean $advance() {
                if (!isSecond) {
                    if (first.$advance()) {
                        $value = first.$value;
                        return true;
                    }
                    isSecond = true;
                }
                if (!second.$advance()) return false;
                $value = second.$value;
                return true;
            }
            long $count() {
                long a = first.$count(), b = second.$count();
                return a < 0 || b < 0 ? -1 : a + b;
            }
        };
        return both.onClose(first::close).onClose(second::close);
    }

    static IntStream range(int start, int end) {
        return new IntStream(null, true) {
            private int next = start;
            boolean $advance() {
                if (next >= end) return false;
                $value = next++;
                return true;
            }
            long $count() { return start < end ? (long) end - start : 0; }
        };
    }
    static IntStream rangeClosed(int start, int last) {
        return new IntStream(null, true) {
            private int next = start;
            private boolean isDone = start > last;
            boolean $advance() {
                if (isDone) return false;
                $value = next;
                if (next == last) isDone = true; else next++;
                return true;
            }
            long $count() { return start <= last ? (long) last - start + 1 : 0; }
        };
    }
}

abstract class LongStream extends BaseStream<Long, LongStream> {
    long $value;

    LongStream(BaseStream<?, ?> from, boolean isSorted) { super(from, isSorted); }

    public LongStream filter(LongPredicate condition) {
        Objects.requireNonNull(condition);
        return new LongStream(this, $isSorted) {
            boolean $advance() {
                while (LongStream.this.$advance()) {
                    long value = LongStream.this.$value;
                    if (condition.test(value)) {
                        $value = value;
                        return true;
                    }
                }
                return false;
            }
        };
    }
    public LongStream sorted() {
        if ($isSorted) return skip(0);
        return new LongStream(this, true) {
            private long[] sorted;
            private int next;
            boolean $advance() {
                if (sorted == null) {
                    sorted = LongStream.this.$rest();
                    Arrays.sort(sorted);
                }
                if (next == sorted.length) return false;
                $value = sorted[next++];
                return true;
            }
            long $count() { return LongStream.this.$count(); }
        };
    }
    public LongStream peek(LongConsumer action) {
        Objects.requireNonNull(action);
        return new LongStream(this, $isSorted) {
            boolean $advance() {
                if (!LongStream.this.$advance()) return false;
                $value = LongStream.this.$value;
                action.accept($value);
                return true;
            }
            long $count() { return LongStream.this.$count(); }
        };
    }
    public LongStream limit(long size) {
        if (size < 0) throw new IllegalArgumentException(Long.toString(size));
        return new LongStream(this, $isSorted) {
            private long left = size;
            boolean $advance() {
                if (left == 0 || !LongStream.this.$advance()) return false;
                left--;
                $value = LongStream.this.$value;
                return true;
            }
            long $count() { return Math.min(size, LongStream.this.$count()); }
        };
    }
    public LongStream skip(long size) {
        if (size < 0) throw new IllegalArgumentException(Long.toString(size));
        return new LongStream(this, $isSorted) {
            private long left = size;
            boolean $advance() {
                for (; left > 0; left--) if (!LongStream.this.$advance()) return false;
                if (!LongStream.this.$advance()) return false;
                $value = LongStream.this.$value;
                return true;
            }
            long $count() {
                long count = LongStream.this.$count();
                return count < 0 ? count : Math.max(0, count - size);
            }
        };
    }
    public LongStream takeWhile(LongPredicate condition) {
        Objects.requireNonNull(condition);
        return new LongStream(this, $isSorted) {
            private boolean isDone;
            boolean $advance() {
                if (isDone || !LongStream.this.$advance()) return false;
                $value = LongStream.this.$value;
                isDone = !condition.test($value);
                return !isDone;
            }
        };
    }
    public LongStream dropWhile(LongPredicate condition) {
        Objects.requireNonNull(condition);
        return new LongStream(this, $isSorted) {
            private boolean isTaking;
            boolean $advance() {
                while (LongStream.this.$advance()) {
                    $value = LongStream.this.$value;
                    if (isTaking || !condition.test($value)) {
                        isTaking = true;
                        return true;
                    }
                }
                return false;
            }
        };
    }
    public void forEach(LongConsumer action) {
        Objects.requireNonNull(action);
        $use();
        while ($advance()) action.accept($value);
    }
    public void forEachOrdered(LongConsumer action) { forEach(action); }
    public long count() {
        $use();
        long count = $count();
        if (count < 0) for (count = 0; $advance(); ) count++;
        return count;
    }
    public boolean anyMatch(LongPredicate condition) {
        Objects.requireNonNull(condition);
        $use();
        while ($advance()) if (condition.test($value)) return true;
        return false;
    }
    public boolean allMatch(LongPredicate condition) {
        Objects.requireNonNull(condition);
        $use();
        while ($advance()) if (!condition.test($value)) return false;
        return true;
    }
    public boolean noneMatch(LongPredicate condition) { return !anyMatch(condition); }
    // All elements that are left.
    long[] $rest() {
        long count = $count();
        if (count > Integer.MAX_VALUE - 8) throw new IllegalArgumentException("Stream size exceeds max array size");
        long[] rest = new long[count < 0 ? 10 : (int) count];
        int size = 0;
        while ($advance()) {
            if (size == rest.length) rest = Arrays.copyOf(rest, size + (size >> 1) + 8);
            rest[size++] = $value;
        }
        return size == rest.length ? rest : Arrays.copyOf(rest, size);
    }

    public LongStream map(LongUnaryOperator change) {
        Objects.requireNonNull(change);
        return new LongStream(this, false) {
            boolean $advance() {
                if (!LongStream.this.$advance()) return false;
                $value = change.applyAsLong(LongStream.this.$value);
                return true;
            }
            long $count() { return LongStream.this.$count(); }
        };
    }
    public <R> Stream<R> mapToObj(LongFunction<? extends R> change) {
        Objects.requireNonNull(change);
        return new Stream<R>(this, false) {
            boolean $advance() {
                if (!LongStream.this.$advance()) return false;
                $value = change.apply(LongStream.this.$value);
                return true;
            }
            long $count() { return LongStream.this.$count(); }
        };
    }
    public IntStream mapToInt(LongToIntFunction change) {
        Objects.requireNonNull(change);
        return new IntStream(this, false) {
            boolean $advance() {
                if (!LongStream.this.$advance()) return false;
                $value = change.applyAsInt(LongStream.this.$value);
                return true;
            }
            long $count() { return LongStream.this.$count(); }
        };
    }
    public DoubleStream mapToDouble(LongToDoubleFunction change) {
        Objects.requireNonNull(change);
        return new DoubleStream(this, false) {
            boolean $advance() {
                if (!LongStream.this.$advance()) return false;
                $value = change.applyAsDouble(LongStream.this.$value);
                return true;
            }
            long $count() { return LongStream.this.$count(); }
        };
    }
    public DoubleStream asDoubleStream() {
        return new DoubleStream(this, $isSorted) {
            boolean $advance() {
                if (!LongStream.this.$advance()) return false;
                $value = LongStream.this.$value;
                return true;
            }
            long $count() { return LongStream.this.$count(); }
        };
    }
    public Stream<Long> boxed() {
        return new Stream<Long>(this, $isSorted) {
            boolean $advance() {
                if (!LongStream.this.$advance()) return false;
                $value = LongStream.this.$value;
                return true;
            }
            long $count() { return LongStream.this.$count(); }
        };
    }
    public LongStream flatMap(LongFunction<? extends LongStream> change) {
        Objects.requireNonNull(change);
        return new LongStream(this, false) {
            private LongStream inner;
            boolean $advance() {
                while (true) {
                    if (inner != null) {
                        if (inner.$advance()) {
                            $value = inner.$value;
                            return true;
                        }
                        inner.close();
                        inner = null;
                    }
                    if (!LongStream.this.$advance()) return false;
                    inner = change.apply(LongStream.this.$value);
                    if (inner != null) inner.$use();
                }
            }
        };
    }
    public LongStream distinct() {
        return new LongStream(this, $isSorted) {
            private final HashSet<Long> seen = new HashSet<>();
            boolean $advance() {
                while (LongStream.this.$advance()) {
                    $value = LongStream.this.$value;
                    if (seen.add($value)) return true;
                }
                return false;
            }
        };
    }

    public long[] toArray() {
        $use();
        return $rest();
    }
    public long reduce(long first, LongBinaryOperator join) {
        Objects.requireNonNull(join);
        $use();
        long all = first;
        while ($advance()) all = join.applyAsLong(all, $value);
        return all;
    }
    public OptionalLong reduce(LongBinaryOperator join) {
        Objects.requireNonNull(join);
        $use();
        if (!$advance()) return OptionalLong.empty();
        long all = $value;
        while ($advance()) all = join.applyAsLong(all, $value);
        return OptionalLong.of(all);
    }
    public <R> R collect(Supplier<R> create, ObjLongConsumer<R> add, BiConsumer<R, R> join) {
        Objects.requireNonNull(join);
        $use();
        R all = create.get();
        while ($advance()) add.accept(all, $value);
        return all;
    }
    public OptionalLong min() {
        $use();
        if (!$advance()) return OptionalLong.empty();
        long min = $value;
        while ($advance()) min = Math.min(min, $value);
        return OptionalLong.of(min);
    }
    public OptionalLong max() {
        $use();
        if (!$advance()) return OptionalLong.empty();
        long max = $value;
        while ($advance()) max = Math.max(max, $value);
        return OptionalLong.of(max);
    }
    public LongSummaryStatistics summaryStatistics() {
        $use();
        LongSummaryStatistics all = new LongSummaryStatistics();
        while ($advance()) all.accept($value);
        return all;
    }
    public OptionalLong findFirst() {
        $use();
        return $advance() ? OptionalLong.of($value) : OptionalLong.empty();
    }
    public OptionalLong findAny() { return findFirst(); }
    public PrimitiveIterator.OfLong iterator() {
        $use();
        return new PrimitiveIterator.OfLong() {
            private boolean isReady, isDone;
            public boolean hasNext() {
                if (!isReady && !isDone) {
                    isReady = $advance();
                    isDone = !isReady;
                }
                return isReady;
            }
            public long nextLong() {
                if (!hasNext()) throw new NoSuchElementException();
                isReady = false;
                return $value;
            }
        };
    }
    public long sum() {
        $use();
        long sum = 0;
        while ($advance()) sum += $value;
        return sum;
    }
    public OptionalDouble average() {
        $use();
        long sum = 0, count = 0;
        for (; $advance(); count++) sum += $value;
        return count > 0 ? OptionalDouble.of((double) sum / count) : OptionalDouble.empty();
    }

    static LongStream empty() { return LongStream.$of(new long[0], 0, 0); }
    static LongStream of(long value) {
        return new LongStream(null, false) {
            private boolean isDone;
            boolean $advance() {
                if (isDone) return false;
                isDone = true;
                $value = value;
                return true;
            }
            long $count() { return 1; }
        };
    }
    static LongStream of(long... values) { return LongStream.$of(values, 0, values.length); }
    // The elements of an array from one position up to another.
    static LongStream $of(long[] values, int start, int end) {
        return new LongStream(null, false) {
            private int next = start;
            boolean $advance() {
                if (next == end) return false;
                $value = values[next++];
                return true;
            }
            long $count() { return end - start; }
        };
    }
    static LongStream iterate(long first, LongUnaryOperator next) {
        Objects.requireNonNull(next);
        return new LongStream(null, false) {
            private boolean isStarted;
            boolean $advance() {
                $value = isStarted ? next.applyAsLong($value) : first;
                return isStarted = true;
            }
        };
    }
    static LongStream iterate(long first, LongPredicate hasNext, LongUnaryOperator next) {
        Objects.requireNonNull(next);
        Objects.requireNonNull(hasNext);
        return new LongStream(null, false) {
            private boolean isStarted, isDone;
            boolean $advance() {
                if (isDone) return false;
                $value = isStarted ? next.applyAsLong($value) : first;
                isStarted = true;
                isDone = !hasNext.test($value);
                return !isDone;
            }
        };
    }
    static LongStream generate(LongSupplier create) {
        Objects.requireNonNull(create);
        return new LongStream(null, false) {
            boolean $advance() {
                $value = create.getAsLong();
                return true;
            }
        };
    }
    static LongStream concat(LongStream first, LongStream second) {
        first.$use();
        second.$use();
        LongStream both = new LongStream(null, false) {
            private boolean isSecond;
            boolean $advance() {
                if (!isSecond) {
                    if (first.$advance()) {
                        $value = first.$value;
                        return true;
                    }
                    isSecond = true;
                }
                if (!second.$advance()) return false;
                $value = second.$value;
                return true;
            }
            long $count() {
                long a = first.$count(), b = second.$count();
                return a < 0 || b < 0 ? -1 : a + b;
            }
        };
        return both.onClose(first::close).onClose(second::close);
    }

    static LongStream range(long start, long end) {
        return new LongStream(null, true) {
            private long next = start;
            boolean $advance() {
                if (next >= end) return false;
                $value = next++;
                return true;
            }
            long $count() { return start < end ? (long) end - start : 0; }
        };
    }
    static LongStream rangeClosed(long start, long last) {
        return new LongStream(null, true) {
            private long next = start;
            private boolean isDone = start > last;
            boolean $advance() {
                if (isDone) return false;
                $value = next;
                if (next == last) isDone = true; else next++;
                return true;
            }
            long $count() { return start <= last ? (long) last - start + 1 : 0; }
        };
    }
}

abstract class DoubleStream extends BaseStream<Double, DoubleStream> {
    double $value;

    DoubleStream(BaseStream<?, ?> from, boolean isSorted) { super(from, isSorted); }

    public DoubleStream filter(DoublePredicate condition) {
        Objects.requireNonNull(condition);
        return new DoubleStream(this, $isSorted) {
            boolean $advance() {
                while (DoubleStream.this.$advance()) {
                    double value = DoubleStream.this.$value;
                    if (condition.test(value)) {
                        $value = value;
                        return true;
                    }
                }
                return false;
            }
        };
    }
    public DoubleStream sorted() {
        if ($isSorted) return skip(0);
        return new DoubleStream(this, true) {
            private double[] sorted;
            private int next;
            boolean $advance() {
                if (sorted == null) {
                    sorted = DoubleStream.this.$rest();
                    Arrays.sort(sorted);
                }
                if (next == sorted.length) return false;
                $value = sorted[next++];
                return true;
            }
            long $count() { return DoubleStream.this.$count(); }
        };
    }
    public DoubleStream peek(DoubleConsumer action) {
        Objects.requireNonNull(action);
        return new DoubleStream(this, $isSorted) {
            boolean $advance() {
                if (!DoubleStream.this.$advance()) return false;
                $value = DoubleStream.this.$value;
                action.accept($value);
                return true;
            }
            long $count() { return DoubleStream.this.$count(); }
        };
    }
    public DoubleStream limit(long size) {
        if (size < 0) throw new IllegalArgumentException(Long.toString(size));
        return new DoubleStream(this, $isSorted) {
            private long left = size;
            boolean $advance() {
                if (left == 0 || !DoubleStream.this.$advance()) return false;
                left--;
                $value = DoubleStream.this.$value;
                return true;
            }
            long $count() { return Math.min(size, DoubleStream.this.$count()); }
        };
    }
    public DoubleStream skip(long size) {
        if (size < 0) throw new IllegalArgumentException(Long.toString(size));
        return new DoubleStream(this, $isSorted) {
            private long left = size;
            boolean $advance() {
                for (; left > 0; left--) if (!DoubleStream.this.$advance()) return false;
                if (!DoubleStream.this.$advance()) return false;
                $value = DoubleStream.this.$value;
                return true;
            }
            long $count() {
                long count = DoubleStream.this.$count();
                return count < 0 ? count : Math.max(0, count - size);
            }
        };
    }
    public DoubleStream takeWhile(DoublePredicate condition) {
        Objects.requireNonNull(condition);
        return new DoubleStream(this, $isSorted) {
            private boolean isDone;
            boolean $advance() {
                if (isDone || !DoubleStream.this.$advance()) return false;
                $value = DoubleStream.this.$value;
                isDone = !condition.test($value);
                return !isDone;
            }
        };
    }
    public DoubleStream dropWhile(DoublePredicate condition) {
        Objects.requireNonNull(condition);
        return new DoubleStream(this, $isSorted) {
            private boolean isTaking;
            boolean $advance() {
                while (DoubleStream.this.$advance()) {
                    $value = DoubleStream.this.$value;
                    if (isTaking || !condition.test($value)) {
                        isTaking = true;
                        return true;
                    }
                }
                return false;
            }
        };
    }
    public void forEach(DoubleConsumer action) {
        Objects.requireNonNull(action);
        $use();
        while ($advance()) action.accept($value);
    }
    public void forEachOrdered(DoubleConsumer action) { forEach(action); }
    public long count() {
        $use();
        long count = $count();
        if (count < 0) for (count = 0; $advance(); ) count++;
        return count;
    }
    public boolean anyMatch(DoublePredicate condition) {
        Objects.requireNonNull(condition);
        $use();
        while ($advance()) if (condition.test($value)) return true;
        return false;
    }
    public boolean allMatch(DoublePredicate condition) {
        Objects.requireNonNull(condition);
        $use();
        while ($advance()) if (!condition.test($value)) return false;
        return true;
    }
    public boolean noneMatch(DoublePredicate condition) { return !anyMatch(condition); }
    // All elements that are left.
    double[] $rest() {
        long count = $count();
        if (count > Integer.MAX_VALUE - 8) throw new IllegalArgumentException("Stream size exceeds max array size");
        double[] rest = new double[count < 0 ? 10 : (int) count];
        int size = 0;
        while ($advance()) {
            if (size == rest.length) rest = Arrays.copyOf(rest, size + (size >> 1) + 8);
            rest[size++] = $value;
        }
        return size == rest.length ? rest : Arrays.copyOf(rest, size);
    }

    public DoubleStream map(DoubleUnaryOperator change) {
        Objects.requireNonNull(change);
        return new DoubleStream(this, false) {
            boolean $advance() {
                if (!DoubleStream.this.$advance()) return false;
                $value = change.applyAsDouble(DoubleStream.this.$value);
                return true;
            }
            long $count() { return DoubleStream.this.$count(); }
        };
    }
    public <R> Stream<R> mapToObj(DoubleFunction<? extends R> change) {
        Objects.requireNonNull(change);
        return new Stream<R>(this, false) {
            boolean $advance() {
                if (!DoubleStream.this.$advance()) return false;
                $value = change.apply(DoubleStream.this.$value);
                return true;
            }
            long $count() { return DoubleStream.this.$count(); }
        };
    }
    public IntStream mapToInt(DoubleToIntFunction change) {
        Objects.requireNonNull(change);
        return new IntStream(this, false) {
            boolean $advance() {
                if (!DoubleStream.this.$advance()) return false;
                $value = change.applyAsInt(DoubleStream.this.$value);
                return true;
            }
            long $count() { return DoubleStream.this.$count(); }
        };
    }
    public LongStream mapToLong(DoubleToLongFunction change) {
        Objects.requireNonNull(change);
        return new LongStream(this, false) {
            boolean $advance() {
                if (!DoubleStream.this.$advance()) return false;
                $value = change.applyAsLong(DoubleStream.this.$value);
                return true;
            }
            long $count() { return DoubleStream.this.$count(); }
        };
    }
    public Stream<Double> boxed() {
        return new Stream<Double>(this, $isSorted) {
            boolean $advance() {
                if (!DoubleStream.this.$advance()) return false;
                $value = DoubleStream.this.$value;
                return true;
            }
            long $count() { return DoubleStream.this.$count(); }
        };
    }
    public DoubleStream flatMap(DoubleFunction<? extends DoubleStream> change) {
        Objects.requireNonNull(change);
        return new DoubleStream(this, false) {
            private DoubleStream inner;
            boolean $advance() {
                while (true) {
                    if (inner != null) {
                        if (inner.$advance()) {
                            $value = inner.$value;
                            return true;
                        }
                        inner.close();
                        inner = null;
                    }
                    if (!DoubleStream.this.$advance()) return false;
                    inner = change.apply(DoubleStream.this.$value);
                    if (inner != null) inner.$use();
                }
            }
        };
    }
    public DoubleStream distinct() {
        return new DoubleStream(this, $isSorted) {
            private final HashSet<Double> seen = new HashSet<>();
            boolean $advance() {
                while (DoubleStream.this.$advance()) {
                    $value = DoubleStream.this.$value;
                    if (seen.add($value)) return true;
                }
                return false;
            }
        };
    }

    public double[] toArray() {
        $use();
        return $rest();
    }
    public double reduce(double first, DoubleBinaryOperator join) {
        Objects.requireNonNull(join);
        $use();
        double all = first;
        while ($advance()) all = join.applyAsDouble(all, $value);
        return all;
    }
    public OptionalDouble reduce(DoubleBinaryOperator join) {
        Objects.requireNonNull(join);
        $use();
        if (!$advance()) return OptionalDouble.empty();
        double all = $value;
        while ($advance()) all = join.applyAsDouble(all, $value);
        return OptionalDouble.of(all);
    }
    public <R> R collect(Supplier<R> create, ObjDoubleConsumer<R> add, BiConsumer<R, R> join) {
        Objects.requireNonNull(join);
        $use();
        R all = create.get();
        while ($advance()) add.accept(all, $value);
        return all;
    }
    public OptionalDouble min() {
        $use();
        if (!$advance()) return OptionalDouble.empty();
        double min = $value;
        while ($advance()) min = Math.min(min, $value);
        return OptionalDouble.of(min);
    }
    public OptionalDouble max() {
        $use();
        if (!$advance()) return OptionalDouble.empty();
        double max = $value;
        while ($advance()) max = Math.max(max, $value);
        return OptionalDouble.of(max);
    }
    public DoubleSummaryStatistics summaryStatistics() {
        $use();
        DoubleSummaryStatistics all = new DoubleSummaryStatistics();
        while ($advance()) all.accept($value);
        return all;
    }
    public OptionalDouble findFirst() {
        $use();
        return $advance() ? OptionalDouble.of($value) : OptionalDouble.empty();
    }
    public OptionalDouble findAny() { return findFirst(); }
    public PrimitiveIterator.OfDouble iterator() {
        $use();
        return new PrimitiveIterator.OfDouble() {
            private boolean isReady, isDone;
            public boolean hasNext() {
                if (!isReady && !isDone) {
                    isReady = $advance();
                    isDone = !isReady;
                }
                return isReady;
            }
            public double nextDouble() {
                if (!hasNext()) throw new NoSuchElementException();
                isReady = false;
                return $value;
            }
        };
    }
    public double sum() {
        $use();
        double[] all = new double[3];
        while ($advance()) Collectors.$add(all, $value);
        return Collectors.$sum(all);
    }
    public OptionalDouble average() {
        $use();
        double[] all = new double[3];
        long count = 0;
        for (; $advance(); count++) Collectors.$add(all, $value);
        return count > 0 ? OptionalDouble.of(Collectors.$sum(all) / count) : OptionalDouble.empty();
    }

    static DoubleStream empty() { return DoubleStream.$of(new double[0], 0, 0); }
    static DoubleStream of(double value) {
        return new DoubleStream(null, false) {
            private boolean isDone;
            boolean $advance() {
                if (isDone) return false;
                isDone = true;
                $value = value;
                return true;
            }
            long $count() { return 1; }
        };
    }
    static DoubleStream of(double... values) { return DoubleStream.$of(values, 0, values.length); }
    // The elements of an array from one position up to another.
    static DoubleStream $of(double[] values, int start, int end) {
        return new DoubleStream(null, false) {
            private int next = start;
            boolean $advance() {
                if (next == end) return false;
                $value = values[next++];
                return true;
            }
            long $count() { return end - start; }
        };
    }
    static DoubleStream iterate(double first, DoubleUnaryOperator next) {
        Objects.requireNonNull(next);
        return new DoubleStream(null, false) {
            private boolean isStarted;
            boolean $advance() {
                $value = isStarted ? next.applyAsDouble($value) : first;
                return isStarted = true;
            }
        };
    }
    static DoubleStream iterate(double first, DoublePredicate hasNext, DoubleUnaryOperator next) {
        Objects.requireNonNull(next);
        Objects.requireNonNull(hasNext);
        return new DoubleStream(null, false) {
            private boolean isStarted, isDone;
            boolean $advance() {
                if (isDone) return false;
                $value = isStarted ? next.applyAsDouble($value) : first;
                isStarted = true;
                isDone = !hasNext.test($value);
                return !isDone;
            }
        };
    }
    static DoubleStream generate(DoubleSupplier create) {
        Objects.requireNonNull(create);
        return new DoubleStream(null, false) {
            boolean $advance() {
                $value = create.getAsDouble();
                return true;
            }
        };
    }
    static DoubleStream concat(DoubleStream first, DoubleStream second) {
        first.$use();
        second.$use();
        DoubleStream both = new DoubleStream(null, false) {
            private boolean isSecond;
            boolean $advance() {
                if (!isSecond) {
                    if (first.$advance()) {
                        $value = first.$value;
                        return true;
                    }
                    isSecond = true;
                }
                if (!second.$advance()) return false;
                $value = second.$value;
                return true;
            }
            long $count() {
                long a = first.$count(), b = second.$count();
                return a < 0 || b < 0 ? -1 : a + b;
            }
        };
        return both.onClose(first::close).onClose(second::close);
    }
}

interface Collector<T, A, R> {
    Supplier<A> supplier();
    BiConsumer<A, T> accumulator();
    BinaryOperator<A> combiner();
    Function<A, R> finisher();
    Set<Collector.Characteristics> characteristics();
    enum Characteristics { CONCURRENT, UNORDERED, IDENTITY_FINISH }

    static <T, R> Collector<T, R, R> of(Supplier<R> create, BiConsumer<R, T> add, BinaryOperator<R> join, Collector.Characteristics... characteristics) {
        return new $Collector<T, R, R>(create, add, join, null);
    }
    static <T, A, R> Collector<T, A, R> of(Supplier<A> create, BiConsumer<A, T> add, BinaryOperator<A> join, Function<A, R> finish, Collector.Characteristics... characteristics) {
        return new $Collector<T, A, R>(create, add, join, Objects.requireNonNull(finish));
    }
}

class $Collector<T, A, R> implements Collector<T, A, R> {
    private final Supplier<A> create;
    private final BiConsumer<A, T> add;
    private final BinaryOperator<A> join;
    // Absent if the result is the object that the elements were added to.
    final Function<A, R> $finish;

    $Collector(Supplier<A> create, BiConsumer<A, T> add, BinaryOperator<A> join, Function<A, R> finish) {
        this.create = Objects.requireNonNull(create);
        this.add = Objects.requireNonNull(add);
        this.join = join;
        $finish = finish;
    }
    public Supplier<A> supplier() { return create; }
    public BiConsumer<A, T> accumulator() { return add; }
    public BinaryOperator<A> combiner() { return join; }
    @SuppressWarnings("unchecked")
    public Function<A, R> finisher() { return $finish != null ? $finish : a -> (R) a; }
    public Set<Collector.Characteristics> characteristics() {
        return $finish != null ? Set.<Collector.Characteristics>of() : Set.<Collector.Characteristics>of(Collector.Characteristics.IDENTITY_FINISH);
    }
}

final class Collectors {
    private Collectors() { }

    @SuppressWarnings("unchecked")
    static <A, R> R $finish(Collector<?, A, R> collector, A all) {
        if (collector instanceof $Collector) {
            Function<A, R> finish = (($Collector<?, A, R>) collector).$finish;
            return finish == null ? (R) all : finish.apply(all);
        }
        boolean isDone = collector.characteristics().contains(Collector.Characteristics.IDENTITY_FINISH);
        return isDone ? (R) all : collector.finisher().apply(all);
    }
    // Streams never run in parallel here, so parts of results are only joined if a program does.
    private static <T, A, R> Collector<T, A, R> $new(Supplier<A> create, BiConsumer<A, T> add, Function<A, R> finish) {
        return new $Collector<T, A, R>(create, add, (a, b) -> {
            throw new UnsupportedOperationException("combiner");
        }, finish);
    }

    // Adds a number and what earlier additions lost to rounding, in the same way as Java.
    static void $add(double[] all, double value) {
        double exact = value - all[1], sum = all[0], next = sum + exact;
        all[1] = next - sum - exact;
        all[0] = next;
        all[2] += value;
    }
    static double $sum(double[] all) {
        double sum = all[0] - all[1];
        return Double.isNaN(sum) && Double.isInfinite(all[2]) ? all[2] : sum;
    }

    static <T, C extends Collection<T>> Collector<T, ?, C> toCollection(Supplier<C> create) {
        return Collectors.<T, C, C>$new(create, (all, t) -> all.add(t), null);
    }
    static <T> Collector<T, ?, List<T>> toList() {
        return Collectors.<T, List<T>, List<T>>$new(() -> new ArrayList<T>(), (all, t) -> all.add(t), null);
    }
    @SuppressWarnings("unchecked")
    static <T> Collector<T, ?, List<T>> toUnmodifiableList() {
        return Collectors.<T, List<T>, List<T>>$new(() -> new ArrayList<T>(), (all, t) -> all.add(t), all -> (List<T>) List.of(all.toArray()));
    }
    static <T> Collector<T, ?, Set<T>> toSet() {
        return Collectors.<T, Set<T>, Set<T>>$new(() -> new HashSet<T>(), (all, t) -> all.add(t), null);
    }
    @SuppressWarnings("unchecked")
    static <T> Collector<T, ?, Set<T>> toUnmodifiableSet() {
        return Collectors.<T, Set<T>, Set<T>>$new(() -> new HashSet<T>(), (all, t) -> all.add(t), all -> (Set<T>) Set.of(all.toArray()));
    }
    static Collector<CharSequence, ?, String> joining() {
        return Collectors.<CharSequence, StringBuilder, String>$new(() -> new StringBuilder(), (all, t) -> all.append(t), all -> all.toString());
    }
    static Collector<CharSequence, ?, String> joining(CharSequence separator) { return joining(separator, "", ""); }
    static Collector<CharSequence, ?, String> joining(CharSequence separator, CharSequence prefix, CharSequence suffix) {
        return Collectors.<CharSequence, StringJoiner, String>$new(() -> new StringJoiner(separator, prefix, suffix), (all, t) -> all.add(t), all -> all.toString());
    }

    static <T, K, U> Collector<T, ?, Map<K, U>> toMap(Function<? super T, ? extends K> key, Function<? super T, ? extends U> value) {
        Objects.requireNonNull(key);
        Objects.requireNonNull(value);
        return Collectors.<T, Map<K, U>, Map<K, U>>$new(() -> new HashMap<K, U>(), (all, t) -> {
            K k = key.apply(t);
            U u = Objects.requireNonNull(value.apply(t));
            U other = all.putIfAbsent(k, u);
            if (other != null) {
                throw new IllegalStateException("Duplicate key " + k + " (attempted merging values " + other + " and " + u + ")");
            }
        }, null);
    }
    static <T, K, U> Collector<T, ?, Map<K, U>> toMap(Function<? super T, ? extends K> key, Function<? super T, ? extends U> value, BinaryOperator<U> join) {
        return Collectors.<T, K, U, Map<K, U>>toMap(key, value, join, () -> new HashMap<K, U>());
    }
    static <T, K, U, M extends Map<K, U>> Collector<T, ?, M> toMap(Function<? super T, ? extends K> key, Function<? super T, ? extends U> value, BinaryOperator<U> join, Supplier<M> create) {
        return Collectors.<T, M, M>$new(create, (all, t) -> all.merge(key.apply(t), value.apply(t), join), null);
    }
    static <T, K, U> Collector<T, ?, Map<K, U>> toUnmodifiableMap(Function<? super T, ? extends K> key, Function<? super T, ? extends U> value) {
        return Collectors.<T, Object, Map<K, U>, Map<K, U>>collectingAndThen((Collector) Collectors.<T, K, U>toMap(key, value), all -> Map.<K, U>copyOf(all));
    }

    static <T, K> Collector<T, ?, Map<K, List<T>>> groupingBy(Function<? super T, ? extends K> key) {
        return Collectors.<T, K, Object, List<T>>groupingBy(key, (Collector) Collectors.<T>toList());
    }
    static <T, K, A, D> Collector<T, ?, Map<K, D>> groupingBy(Function<? super T, ? extends K> key, Collector<? super T, A, D> each) {
        return Collectors.<T, K, D, A, Map<K, D>>groupingBy(key, () -> new HashMap<K, D>(), each);
    }
    @SuppressWarnings("unchecked")
    static <T, K, D, A, M extends Map<K, D>> Collector<T, ?, M> groupingBy(Function<? super T, ? extends K> key, Supplier<M> create, Collector<? super T, A, D> each) {
        Objects.requireNonNull(key);
        Supplier<A> start = each.supplier();
        BiConsumer<A, ? super T> add = each.accumulator();
        // The map holds unfinished results until the end.
        return Collectors.<T, Map<K, A>, M>$new((Supplier) create, (all, t) -> {
            K k = Objects.requireNonNull(key.apply(t), "element cannot be mapped to a null key");
            add.accept(all.computeIfAbsent(k, other -> start.get()), t);
        }, all -> {
            ((Map<K, Object>) (Map) all).replaceAll((k, a) -> Collectors.<A, D>$finish(each, (A) a));
            return (M) (Map) all;
        });
    }
    static <T> Collector<T, ?, Map<Boolean, List<T>>> partitioningBy(Predicate<? super T> condition) {
        return Collectors.<T, List<T>, Object>partitioningBy(condition, (Collector) Collectors.<T>toList());
    }
    static <T, D, A> Collector<T, ?, Map<Boolean, D>> partitioningBy(Predicate<? super T> condition, Collector<? super T, A, D> each) {
        BiConsumer<A, ? super T> add = each.accumulator();
        return Collectors.<T, Object[], Map<Boolean, D>>$new(() -> new Object[] {each.supplier().get(), each.supplier().get()},
            (all, t) -> add.accept((A) all[condition.test(t) ? 1 : 0], t), all -> {
                Map<Boolean, D> map = new LinkedHashMap<>();
                map.put(false, Collectors.<A, D>$finish(each, (A) all[0]));
                map.put(true, Collectors.<A, D>$finish(each, (A) all[1]));
                return Collections.<Boolean, D>unmodifiableMap(map);
            });
    }

    static <T, A, R, Q> Collector<T, A, Q> collectingAndThen(Collector<T, A, R> each, Function<R, Q> finish) {
        Objects.requireNonNull(finish);
        return Collectors.<T, A, Q>$new(each.supplier(), each.accumulator(), all -> finish.apply(Collectors.<A, R>$finish(each, all)));
    }
    static <T, U, A, R> Collector<T, ?, R> mapping(Function<? super T, ? extends U> change, Collector<? super U, A, R> each) {
        BiConsumer<A, ? super U> add = each.accumulator();
        return Collectors.<T, A, R>$new(each.supplier(), (all, t) -> add.accept(all, change.apply(t)), all -> Collectors.<A, R>$finish(each, all));
    }
    static <T, A, R> Collector<T, ?, R> filtering(Predicate<? super T> condition, Collector<? super T, A, R> each) {
        BiConsumer<A, ? super T> add = each.accumulator();
        return Collectors.<T, A, R>$new(each.supplier(), (all, t) -> {
            if (condition.test(t)) add.accept(all, t);
        }, all -> Collectors.<A, R>$finish(each, all));
    }
    static <T, U, A, R> Collector<T, ?, R> flatMapping(Function<? super T, ? extends Stream<? extends U>> change, Collector<? super U, A, R> each) {
        BiConsumer<A, ? super U> add = each.accumulator();
        return Collectors.<T, A, R>$new(each.supplier(), (all, t) -> {
            Stream<? extends U> inner = change.apply(t);
            if (inner == null) return;
            inner.forEach(u -> add.accept(all, u));
            inner.close();
        }, all -> Collectors.<A, R>$finish(each, all));
    }
    @SuppressWarnings("unchecked")
    static <T, P, Q, R> Collector<T, ?, R> teeing(Collector<? super T, ?, P> first, Collector<? super T, ?, Q> second, BiFunction<? super P, ? super Q, R> join) {
        Collector<T, Object, P> a = (Collector) first;
        Collector<T, Object, Q> b = (Collector) second;
        BiConsumer<Object, T> addFirst = a.accumulator(), addSecond = b.accumulator();
        return Collectors.<T, Object[], R>$new(() -> new Object[] {a.supplier().get(), b.supplier().get()}, (all, t) -> {
            addFirst.accept(all[0], t);
            addSecond.accept(all[1], t);
        }, all -> join.apply(Collectors.<Object, P>$finish(a, all[0]), Collectors.<Object, Q>$finish(b, all[1])));
    }

    static <T> Collector<T, ?, T> reducing(T first, BinaryOperator<T> join) {
        return Collectors.<T, Object[], T>$new(() -> new Object[] {first}, (all, t) -> all[0] = join.apply((T) all[0], t), all -> (T) all[0]);
    }
    static <T, U> Collector<T, ?, U> reducing(U first, Function<? super T, ? extends U> change, BinaryOperator<U> join) {
        return Collectors.<T, Object[], U>$new(() -> new Object[] {first}, (all, t) -> all[0] = join.apply((U) all[0], change.apply(t)), all -> (U) all[0]);
    }
    static <T> Collector<T, ?, Optional<T>> reducing(BinaryOperator<T> join) {
        // The second element tells whether there is a first one.
        return Collectors.<T, Object[], Optional<T>>$new(() -> new Object[2], (all, t) -> {
            all[0] = all[1] == null ? t : join.apply((T) all[0], t);
            all[1] = all;
        }, all -> Optional.<T>ofNullable((T) all[0]));
    }
    static <T> Collector<T, ?, Optional<T>> minBy(Comparator<? super T> order) { return Collectors.<T>reducing(BinaryOperator.<T>minBy(order)); }
    static <T> Collector<T, ?, Optional<T>> maxBy(Comparator<? super T> order) { return Collectors.<T>reducing(BinaryOperator.<T>maxBy(order)); }
    static <T> Collector<T, ?, Long> counting() {
        return Collectors.<T, long[], Long>$new(() -> new long[1], (all, t) -> { all[0]++; }, all -> all[0]);
    }
    static <T> Collector<T, ?, Integer> summingInt(ToIntFunction<? super T> number) {
        return Collectors.<T, int[], Integer>$new(() -> new int[1], (all, t) -> { all[0] += number.applyAsInt(t); }, all -> all[0]);
    }
    static <T> Collector<T, ?, Double> averagingInt(ToIntFunction<? super T> number) {
        return Collectors.<T, long[], Double>$new(() -> new long[2], (all, t) -> {
            all[0] += number.applyAsInt(t);
            all[1]++;
        }, all -> all[1] == 0 ? 0.0 : (double) all[0] / all[1]);
    }
    static <T> Collector<T, ?, Long> summingLong(ToLongFunction<? super T> number) {
        return Collectors.<T, long[], Long>$new(() -> new long[1], (all, t) -> { all[0] += number.applyAsLong(t); }, all -> all[0]);
    }
    static <T> Collector<T, ?, Double> averagingLong(ToLongFunction<? super T> number) {
        return Collectors.<T, long[], Double>$new(() -> new long[2], (all, t) -> {
            all[0] += number.applyAsLong(t);
            all[1]++;
        }, all -> all[1] == 0 ? 0.0 : (double) all[0] / all[1]);
    }
    static <T> Collector<T, ?, Double> summingDouble(ToDoubleFunction<? super T> number) {
        return Collectors.<T, double[], Double>$new(() -> new double[3], (all, t) -> $add(all, number.applyAsDouble(t)), all -> $sum(all));
    }
    static <T> Collector<T, ?, Double> averagingDouble(ToDoubleFunction<? super T> number) {
        return Collectors.<T, double[], Double>$new(() -> new double[4], (all, t) -> {
            $add(all, number.applyAsDouble(t));
            all[3]++;
        }, all -> all[3] == 0 ? 0.0 : $sum(all) / all[3]);
    }
    static <T> Collector<T, ?, IntSummaryStatistics> summarizingInt(ToIntFunction<? super T> number) {
        return Collectors.<T, IntSummaryStatistics, IntSummaryStatistics>$new(() -> new IntSummaryStatistics(), (all, t) -> all.accept(number.applyAsInt(t)), null);
    }
    static <T> Collector<T, ?, LongSummaryStatistics> summarizingLong(ToLongFunction<? super T> number) {
        return Collectors.<T, LongSummaryStatistics, LongSummaryStatistics>$new(() -> new LongSummaryStatistics(), (all, t) -> all.accept(number.applyAsLong(t)), null);
    }
    static <T> Collector<T, ?, DoubleSummaryStatistics> summarizingDouble(ToDoubleFunction<? super T> number) {
        return Collectors.<T, DoubleSummaryStatistics, DoubleSummaryStatistics>$new(() -> new DoubleSummaryStatistics(), (all, t) -> all.accept(number.applyAsDouble(t)), null);
    }
}

final class StringJoiner {
    private final String separator, prefix, suffix;
    private StringBuilder text;
    private String empty;

    public StringJoiner(CharSequence separator) { this(separator, "", ""); }
    public StringJoiner(CharSequence separator, CharSequence prefix, CharSequence suffix) {
        this.prefix = Objects.requireNonNull(prefix, "The prefix must not be null").toString();
        this.separator = Objects.requireNonNull(separator, "The delimiter must not be null").toString();
        this.suffix = Objects.requireNonNull(suffix, "The suffix must not be null").toString();
    }
    public StringJoiner setEmptyValue(CharSequence empty) {
        this.empty = Objects.requireNonNull(empty, "The empty value must not be null").toString();
        return this;
    }
    public StringJoiner add(CharSequence part) {
        if (text == null) text = new StringBuilder(prefix); else text.append(separator);
        text.append(String.valueOf(part));
        return this;
    }
    public int length() { return toString().length(); }
    public String toString() {
        if (text == null) return empty != null ? empty : prefix + suffix;
        return suffix.isEmpty() ? text.toString() : text + suffix;
    }
}

interface PrimitiveIterator<T, C> extends Iterator<T> {
    interface OfInt extends PrimitiveIterator<Integer, IntConsumer> {
        int nextInt();
        default Integer next() { return nextInt(); }
        default void forEachRemaining(IntConsumer action) { while (hasNext()) action.accept(nextInt()); }
    }
    interface OfLong extends PrimitiveIterator<Long, LongConsumer> {
        long nextLong();
        default Long next() { return nextLong(); }
        default void forEachRemaining(LongConsumer action) { while (hasNext()) action.accept(nextLong()); }
    }
    interface OfDouble extends PrimitiveIterator<Double, DoubleConsumer> {
        double nextDouble();
        default Double next() { return nextDouble(); }
        default void forEachRemaining(DoubleConsumer action) { while (hasNext()) action.accept(nextDouble()); }
    }
}

final class OptionalInt {
    private final boolean isPresent;
    private final int value;
    private OptionalInt(boolean isPresent, int value) {
        this.isPresent = isPresent;
        this.value = value;
    }

    static OptionalInt empty() { return new OptionalInt(false, 0); }
    static OptionalInt of(int value) { return new OptionalInt(true, value); }
    public boolean isPresent() { return isPresent; }
    public boolean isEmpty() { return !isPresent; }
    public int getAsInt() {
        if (!isPresent) throw new NoSuchElementException("No value present");
        return value;
    }
    public int orElseThrow() { return getAsInt(); }
    public <X extends Throwable> int orElseThrow(Supplier<? extends X> create) throws X {
        if (!isPresent) throw create.get();
        return value;
    }
    public int orElse(int other) { return isPresent ? value : other; }
    public int orElseGet(IntSupplier other) { return isPresent ? value : other.getAsInt(); }
    public void ifPresent(IntConsumer action) { if (isPresent) action.accept(value); }
    public void ifPresentOrElse(IntConsumer action, Runnable other) {
        if (isPresent) action.accept(value); else other.run();
    }
    public IntStream stream() { return isPresent ? IntStream.of(value) : IntStream.empty(); }
    public boolean equals(Object other) {
        return other instanceof OptionalInt that && isPresent == that.isPresent && value == that.value;
    }
    public int hashCode() { return isPresent ? Integer.hashCode(value) : 0; }
    public String toString() { return isPresent ? "OptionalInt[" + value + "]" : "OptionalInt.empty"; }
}

class IntSummaryStatistics implements IntConsumer {
    private long count;
    private long sum;
    private int min = Integer.MAX_VALUE, max = Integer.MIN_VALUE;

    public IntSummaryStatistics() { }
    public void accept(int value) {
        count++;
        sum += value;
        min = Math.min(min, value);
        max = Math.max(max, value);
    }
    public void combine(IntSummaryStatistics other) {
        count += other.count;
        sum += other.sum;
        min = Math.min(min, other.min);
        max = Math.max(max, other.max);
    }
    public long getCount() { return count; }
    public long getSum() { return sum; }
    public int getMin() { return min; }
    public int getMax() { return max; }
    public double getAverage() { return count > 0 ? (double) sum / count : 0.0; }
    public String toString() {
        return String.format("IntSummaryStatistics{count=%d, sum=%d, min=%d, average=%f, max=%d}", getCount(), getSum(), getMin(), getAverage(), getMax());
    }
}

final class OptionalLong {
    private final boolean isPresent;
    private final long value;
    private OptionalLong(boolean isPresent, long value) {
        this.isPresent = isPresent;
        this.value = value;
    }

    static OptionalLong empty() { return new OptionalLong(false, 0); }
    static OptionalLong of(long value) { return new OptionalLong(true, value); }
    public boolean isPresent() { return isPresent; }
    public boolean isEmpty() { return !isPresent; }
    public long getAsLong() {
        if (!isPresent) throw new NoSuchElementException("No value present");
        return value;
    }
    public long orElseThrow() { return getAsLong(); }
    public <X extends Throwable> long orElseThrow(Supplier<? extends X> create) throws X {
        if (!isPresent) throw create.get();
        return value;
    }
    public long orElse(long other) { return isPresent ? value : other; }
    public long orElseGet(LongSupplier other) { return isPresent ? value : other.getAsLong(); }
    public void ifPresent(LongConsumer action) { if (isPresent) action.accept(value); }
    public void ifPresentOrElse(LongConsumer action, Runnable other) {
        if (isPresent) action.accept(value); else other.run();
    }
    public LongStream stream() { return isPresent ? LongStream.of(value) : LongStream.empty(); }
    public boolean equals(Object other) {
        return other instanceof OptionalLong that && isPresent == that.isPresent && value == that.value;
    }
    public int hashCode() { return isPresent ? Long.hashCode(value) : 0; }
    public String toString() { return isPresent ? "OptionalLong[" + value + "]" : "OptionalLong.empty"; }
}

class LongSummaryStatistics implements LongConsumer {
    private long count;
    private long sum;
    private long min = Long.MAX_VALUE, max = Long.MIN_VALUE;

    public LongSummaryStatistics() { }
    public void accept(long value) {
        count++;
        sum += value;
        min = Math.min(min, value);
        max = Math.max(max, value);
    }
    public void combine(LongSummaryStatistics other) {
        count += other.count;
        sum += other.sum;
        min = Math.min(min, other.min);
        max = Math.max(max, other.max);
    }
    public long getCount() { return count; }
    public long getSum() { return sum; }
    public long getMin() { return min; }
    public long getMax() { return max; }
    public double getAverage() { return count > 0 ? (double) sum / count : 0.0; }
    public String toString() {
        return String.format("LongSummaryStatistics{count=%d, sum=%d, min=%d, average=%f, max=%d}", getCount(), getSum(), getMin(), getAverage(), getMax());
    }
}

final class OptionalDouble {
    private final boolean isPresent;
    private final double value;
    private OptionalDouble(boolean isPresent, double value) {
        this.isPresent = isPresent;
        this.value = value;
    }

    static OptionalDouble empty() { return new OptionalDouble(false, 0); }
    static OptionalDouble of(double value) { return new OptionalDouble(true, value); }
    public boolean isPresent() { return isPresent; }
    public boolean isEmpty() { return !isPresent; }
    public double getAsDouble() {
        if (!isPresent) throw new NoSuchElementException("No value present");
        return value;
    }
    public double orElseThrow() { return getAsDouble(); }
    public <X extends Throwable> double orElseThrow(Supplier<? extends X> create) throws X {
        if (!isPresent) throw create.get();
        return value;
    }
    public double orElse(double other) { return isPresent ? value : other; }
    public double orElseGet(DoubleSupplier other) { return isPresent ? value : other.getAsDouble(); }
    public void ifPresent(DoubleConsumer action) { if (isPresent) action.accept(value); }
    public void ifPresentOrElse(DoubleConsumer action, Runnable other) {
        if (isPresent) action.accept(value); else other.run();
    }
    public DoubleStream stream() { return isPresent ? DoubleStream.of(value) : DoubleStream.empty(); }
    public boolean equals(Object other) {
        return other instanceof OptionalDouble that && isPresent == that.isPresent && Double.compare(value, that.value) == 0;
    }
    public int hashCode() { return isPresent ? Double.hashCode(value) : 0; }
    public String toString() { return isPresent ? "OptionalDouble[" + value + "]" : "OptionalDouble.empty"; }
}

class DoubleSummaryStatistics implements DoubleConsumer {
    private long count;
    private final double[] sum = new double[3];
    private double min = Double.POSITIVE_INFINITY, max = Double.NEGATIVE_INFINITY;

    public DoubleSummaryStatistics() { }
    public void accept(double value) {
        count++;
        Collectors.$add(sum, value);
        min = Math.min(min, value);
        max = Math.max(max, value);
    }
    public void combine(DoubleSummaryStatistics other) {
        count += other.count;
        double simple = sum[2] + other.sum[2];
        Collectors.$add(sum, other.sum[0]);
        Collectors.$add(sum, -other.sum[1]);
        sum[2] = simple;
        min = Math.min(min, other.min);
        max = Math.max(max, other.max);
    }
    public long getCount() { return count; }
    public double getSum() { return Collectors.$sum(sum); }
    public double getMin() { return min; }
    public double getMax() { return max; }
    public double getAverage() { return count > 0 ? getSum() / count : 0.0; }
    public String toString() {
        return String.format("DoubleSummaryStatistics{count=%d, sum=%f, min=%f, average=%f, max=%f}", getCount(), getSum(), getMin(), getAverage(), getMax());
    }
}
