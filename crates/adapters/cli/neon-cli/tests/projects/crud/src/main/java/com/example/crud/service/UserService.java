package com.example.crud.service;
import com.example.crud.exception.NotFoundException;
import com.example.crud.model.User;
import com.example.crud.repository.CrudRepository;
import java.util.List;
import java.util.stream.Collectors;
public class UserService {
    private final CrudRepository<User, Long> repository;
    public UserService(CrudRepository<User, Long> repository) { this.repository = repository; }
    public User create(String name, String email) { return repository.save(new User(null, name, email)); }
    public User get(Long id) { return repository.findById(id).orElseThrow(() -> new NotFoundException("No user " + id)); }
    public User update(Long id, String name) { User u = get(id); u.setName(name); return repository.save(u); }
    public void delete(Long id) { if (!repository.deleteById(id)) throw new NotFoundException("No user " + id); }
    public List<User> search(String part) {
        return repository.findAll().stream().filter(u -> u.getName().toLowerCase().contains(part)).collect(Collectors.toList());
    }
}
