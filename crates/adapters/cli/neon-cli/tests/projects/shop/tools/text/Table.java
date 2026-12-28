package tools.text;

import java.util.*;

public class Table {
    private final List<String[]> rows = new ArrayList<>();

    public Table(String... titles) { row(titles); }

    public void row(String... cells) { rows.add(cells); }

    @Override
    public String toString() {
        StringBuilder text = new StringBuilder();
        for (String[] row : rows) {
            for (String cell : row) text.append(String.format("%-6s|", cell));
            text.append('\n');
        }
        return text.toString();
    }
}
