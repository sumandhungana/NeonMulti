// Uses minimal-json, which is in `libs` as its authors published it.
import com.eclipsesource.json.*;
import com.eclipsesource.json.JsonObject.Member;
import java.io.*;
import java.util.*;

public class Main {
    static final String TEXT = """
        {
          "name": "Café \\u4e16 \\"quoted\\" \\\\ \\/ \\n",
          "numbers": [0, -1, 2.50, 1e3, -1.5E-2, 123456789012],
          "nested": {"empty": {}, "list": [], "deep": [[[1]]]},
          "yes": true, "no": false, "nothing": null
        }
        """;

    record Point(int x, int y) {
        JsonObject toJson() { return Json.object().add("x", x).add("y", y); }
        static Point of(JsonValue value) {
            JsonObject object = value.asObject();
            return new Point(object.getInt("x", 0), object.getInt("y", -1));
        }
    }

    static class Counter extends JsonHandler<List<Object>, Map<String, Object>> {
        int objects, arrays;
        Object last;
        @Override public Map<String, Object> startObject() { objects++; return new TreeMap<>(); }
        @Override public List<Object> startArray() { arrays++; return new ArrayList<>(); }
        @Override public void endNull() { last = null; }
        @Override public void endBoolean(boolean value) { last = value; }
        @Override public void endString(String string) { last = string; }
        @Override public void endNumber(String string) { last = Double.valueOf(string); }
        @Override public void endArrayValue(List<Object> array) { array.add(last); }
        @Override public void endArray(List<Object> array) { last = array; }
        @Override public void endObjectValue(Map<String, Object> object, String name) { object.put(name, last); }
        @Override public void endObject(Map<String, Object> object) { last = object; }
    }

    // Returns only one character at a time.
    static class Slow extends Reader {
        private final String text;
        private int next;
        Slow(String text) { this.text = text; }
        @Override public int read(char[] target, int start, int count) {
            if (next == text.length()) return -1;
            target[start] = text.charAt(next++);
            return 1;
        }
        @Override public void close() { }
    }

    static void fails(String text) {
        try {
            System.out.println("parsed " + Json.parse(text));
        } catch (ParseException problem) {
            Location at = problem.getLocation();
            System.out.println(problem.getMessage() + " | " + at.line + ":" + at.column + " " + at.offset);
        }
    }

    public static void main(String[] args) throws IOException {
        JsonObject object = Json.parse(TEXT).asObject();
        System.out.println(object);
        System.out.println(object.names() + " " + object.size());
        System.out.println(object.getString("name", "?") + object.getString("missing", "default"));
        JsonArray numbers = object.get("numbers").asArray();
        double sum = 0;
        for (JsonValue number : numbers) sum += number.asDouble();
        System.out.println(sum + " " + numbers.get(3).asFloat() + " " + numbers.get(5).asLong());
        for (Member member : object) {
            JsonValue value = member.getValue();
            System.out.println(member.getName() + " " + value.isObject() + value.isArray() + value.isString()
                + value.isNumber() + value.isBoolean() + value.isTrue() + value.isNull());
        }
        System.out.println(object.toString(WriterConfig.PRETTY_PRINT));
        System.out.println(object.get("nested").toString(PrettyPrint.singleLine()));
        System.out.println(object.get("numbers").toString(PrettyPrint.indentWithTabs()));

        JsonArray points = Json.array();
        for (int i = 0; i < 3; i++) points.add(new Point(i, i * i).toJson());
        points.add(Json.value("text")).add(Json.value(1.0)).add(Json.value(0.1f)).add(Json.NULL).add(7L);
        System.out.println(points + " " + points.size() + " " + points.values().get(4));
        System.out.println(Point.of(points.get(2)) + " " + Point.of(Json.parse("{}")));
        points.set(0, false).remove(1);
        JsonObject changed = new JsonObject(object).set("yes", 1).remove("numbers").add("a", points).merge(new Point(5, 6).toJson());
        System.out.println(changed);
        System.out.println(changed.equals(Json.parse(changed.toString())) + " " + changed.equals(object) + " "
            + (changed.hashCode() == Json.parse(changed.toString()).hashCode()));

        StringWriter writer = new StringWriter();
        object.writeTo(writer);
        System.out.println(writer.toString().length() + " " + Json.parse(new StringReader(writer.toString())).equals(object)
            + " " + Json.parse(new Slow(writer.toString())).equals(object));
        StringBuilder large = new StringBuilder("[");
        for (int i = 0; i < 3000; i++) large.append(i == 0 ? "" : ",").append("\"item ").append(i).append("\"");
        JsonArray many = Json.parse(new BufferedReader(new StringReader(large.append(']').toString()))).asArray();
        System.out.println(many.size() + " " + many.get(2999) + " " + many.toString().equals(large.toString()));

        Counter counter = new Counter();
        new JsonParser(counter).parse(TEXT);
        System.out.println(counter.objects + " " + counter.arrays + " " + counter.last);

        for (String bad : new String[] {"", "{", "[1,]", "{\"a\" 1}", "tru", "\"\\x\"", "01", "[1]\n  x", "\"\t\"", "1.", "-"}) fails(bad);
        fails("[".repeat(1001));
        try {
            Json.value(Double.NaN);
        } catch (IllegalArgumentException problem) {
            System.out.println(problem.getMessage());
        }
        try {
            object.get("yes").asString();
        } catch (UnsupportedOperationException problem) {
            System.out.println(problem.getMessage());
        }
        System.out.println(object.get("name").getClass().getName());
        try {
            JsonArray.unmodifiableArray(numbers).add(1);
        } catch (UnsupportedOperationException problem) {
            System.out.println(numbers.size());
        }
        object.add(null, 1);
    }
}
