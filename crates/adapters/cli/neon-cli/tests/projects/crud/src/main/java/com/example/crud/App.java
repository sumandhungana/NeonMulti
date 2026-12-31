package com.example.crud;
import com.example.crud.exception.NotFoundException;
import com.example.crud.repository.UserRepository;
import com.example.crud.service.UserService;
import java.util.Scanner;
public class App {
    public static void main(String[] args) {
        UserService service = new UserService(new UserRepository());
        Scanner in = new Scanner(System.in);
        while (in.hasNextLine()) {
            String[] p = in.nextLine().trim().split("\\s+");
            try {
                switch (p[0]) {
                    case "add": System.out.println("Created " + service.create(p[1], p[2])); break;
                    case "get": System.out.println(service.get(Long.parseLong(p[1]))); break;
                    case "set": System.out.println("Updated " + service.update(Long.valueOf(p[1]), p[2])); break;
                    case "del": service.delete(Long.parseLong(p[1])); System.out.println("Deleted " + p[1]); break;
                    case "find": service.search(p[1]).forEach(System.out::println); break;
                    default: System.out.println("Unknown command " + p[0]);
                }
            } catch (NotFoundException e) { System.out.println("Error: " + e.getMessage()); }
        }
    }
}
