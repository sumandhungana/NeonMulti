package com.example.crud.repository;
import com.example.crud.model.User;
import java.util.*;
import java.util.concurrent.atomic.AtomicLong;
public class UserRepository implements CrudRepository<User, Long> {
    private final Map<Long, User> store = new LinkedHashMap<>();
    private final AtomicLong sequence = new AtomicLong();
    @Override public User save(User u) {
        if (u.getId() == null) u.setId(sequence.incrementAndGet());
        store.put(u.getId(), u); return u;
    }
    @Override public Optional<User> findById(Long id) { return Optional.ofNullable(store.get(id)); }
    @Override public List<User> findAll() { return new ArrayList<>(store.values()); }
    @Override public boolean deleteById(Long id) { return store.remove(id) != null; }
}
