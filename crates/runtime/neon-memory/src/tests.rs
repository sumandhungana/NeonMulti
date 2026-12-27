use super::*;

fn bytes<'a>(object: NonNull<u8>, size: usize) -> &'a mut [u8] {
    // SAFETY: only used for objects that exist, after their header.
    unsafe { std::slice::from_raw_parts_mut(object.as_ptr().add(HEADER), size - HEADER) }
}

fn tag(object: NonNull<u8>) -> u32 {
    // SAFETY: every object has a header.
    unsafe { object.cast().read() }
}

/// Keeps the given objects and frees all others.
fn collect(heap: &mut Heap, needed: &[NonNull<u8>]) {
    heap.clear_marks();
    for &object in needed {
        // SAFETY: the tests only pass objects that were kept so far.
        assert!(unsafe { Heap::mark(object) });
        // SAFETY: as above.
        assert!(!unsafe { Heap::mark(object) });
    }
    // SAFETY: the tests do not use other objects afterwards.
    unsafe { heap.free_unmarked() };
}

#[test]
fn classes_cover_all_small_sizes() {
    assert_eq!(CLASS_SIZES[..3], [8, 16, 24]);
    assert_eq!(CLASS_SIZES[15..21], [128, 160, 192, 224, 256, 320]);
    assert_eq!(CLASS_SIZES[CLASS_COUNT - 1], LARGEST_SMALL);
    for size in 1..=LARGEST_SMALL {
        let class = usize::from(CLASSES[size.div_ceil(ALIGNMENT)]);
        assert!(CLASS_SIZES[class] >= size);
        assert!(class == 0 || CLASS_SIZES[class - 1] < size);
    }
}

#[test]
fn objects_are_zeroed_aligned_and_separate() {
    let mut heap = Heap::new(usize::MAX);
    let sizes = [
        8,
        9,
        24,
        100,
        1000,
        8192,
        8193,
        BLOCK_SIZE,
        CHUNK_SIZE,
        3 * CHUNK_SIZE,
    ];
    // The second time, the memory was used before.
    for _ in 0..2 {
        let mut addresses = Vec::new();
        for (index, size) in sizes.repeat(100).into_iter().enumerate() {
            if size > BLOCK_SIZE && index > 50 {
                continue;
            }
            let object = heap.allocate(size, 7).unwrap();
            assert_eq!(object.as_ptr().addr() % ALIGNMENT, 0);
            assert_eq!(tag(object), 7);
            assert!(bytes(object, size).iter().all(|&byte| byte == 0));
            bytes(object, size).fill(0xff);
            addresses.push((object.as_ptr().addr(), size));
        }
        addresses.sort_unstable();
        for pair in addresses.windows(2) {
            assert!(pair[0].0 + pair[0].1 <= pair[1].0);
        }
        collect(&mut heap, &[]);
    }
}

#[test]
fn marked_objects_stay_and_others_make_room() {
    let mut heap = Heap::new(usize::MAX);
    let mut kept: Vec<(NonNull<u8>, usize, u32)> = Vec::new();
    // A simple generator of numbers that look random.
    let mut state = 12345_u64;
    let mut random = |limit: u64| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        usize::try_from((state >> 33) % limit).unwrap()
    };
    let mut largest = 0;
    for round in 0..60 {
        for number in 0..3000 {
            let size = [16, 40, 200, 5000, 20_000][random(5)] + random(9);
            let number = round * 3000 + number;
            let object = heap.allocate(size, number).unwrap();
            assert!(bytes(object, size).iter().all(|&byte| byte == 0));
            bytes(object, size).fill(number.to_le_bytes()[0]);
            if random(10) == 0 {
                kept.push((object, size, number));
            }
        }
        while kept.len() > 500 {
            kept.swap_remove(random(kept.len() as u64));
        }
        let needed: Vec<_> = kept.iter().map(|&(object, ..)| object).collect();
        collect(&mut heap, &needed);
        for &(object, size, number) in &kept {
            assert_eq!(tag(object), number);
            let expected = number.to_le_bytes()[0];
            assert!(bytes(object, size).iter().all(|&byte| byte == expected));
        }
        let remaining: usize = kept.iter().map(|&(_, size, _)| size).sum();
        assert!(heap.remaining() >= remaining && heap.remaining() < remaining * 5 / 4 + 1);
        largest = largest.max(heap.reserved());
    }
    // More than 900 MB were created in total.
    assert!(largest < 64 << 20, "{largest}");
}

#[test]
fn empty_blocks_are_used_for_other_sizes() {
    let mut heap = Heap::new(usize::MAX);
    for size in [16, 64, 640, 6400] {
        for _ in 0..CHUNK_SIZE / size * 3 / 4 {
            heap.allocate(size, 0).unwrap();
        }
        collect(&mut heap, &[]);
        assert_eq!(heap.reserved(), CHUNK_SIZE);
    }
}

#[test]
fn asks_for_a_collection_at_the_limit() {
    let mut heap = Heap::new(1 << 20);
    for size in [100, 100_000] {
        let mut count = 0;
        let problem = loop {
            match heap.allocate(size, 0) {
                Ok(_) => count += size,
                Err(problem) => break problem,
            }
        };
        assert_eq!(problem, Unavailable::LimitReached);
        assert!((900_000..1_200_000).contains(&count), "{count}");
        collect(&mut heap, &[]);
        assert!(heap.allocate(size, 0).is_ok());
        collect(&mut heap, &[]);
    }
}

#[test]
fn impossible_sizes_are_refused() {
    let mut heap = Heap::new(usize::MAX);
    for size in [usize::MAX, usize::MAX / 2] {
        assert_eq!(heap.allocate(size, 0), Err(Unavailable::OutOfMemory));
    }
}
