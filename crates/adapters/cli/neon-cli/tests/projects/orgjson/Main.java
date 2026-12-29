// Uses org.json, whose archive is in `libs` as its authors published it.
import java.io.*;
import java.math.BigDecimal;
import java.math.BigInteger;
import java.util.*;
import org.json.*;

public class Main {
    static final String TEXT = """
        {
          "name": "Café \\u4e16 \\"quoted\\" \\\\ \\/ </b> \\n",
          "numbers": [0, -1, 2.50, 1e3, -1.5E-2, 123456789012, 123456789012345678901234567890, -0, -0.0],
          "nested": {"empty": {}, "list": [], "deep": [[[1]]]},
          'loose': unquoted, "yes": true, "no": false, "nothing": null
        }
        """;

    record Point(int x, int y) implements JSONString {
        public String toJSONString() { return "{\"x\":" + x + ",\"y\":" + y + "}"; }
    }

    // Returns only one character at a time, and cannot be marked.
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

    interface Action { Object run() throws Exception; }

    static void show(Action action) {
        try {
            System.out.println(action.run());
        } catch (Exception problem) {
            System.out.println(problem.getClass().getName() + ": " + problem.getMessage());
        }
    }

    // The order of names is that of a `HashMap`, which is the same everywhere.
    static void objects() {
        JSONObject object = new JSONObject(TEXT);
        System.out.println(object);
        System.out.println(object.toString(2));
        System.out.println(object.keySet() + " " + object.length() + " " + object.names());
        JSONArray numbers = object.getJSONArray("numbers");
        for (Object number : numbers) System.out.println(number + " " + number.getClass().getSimpleName());
        System.out.println(numbers.getInt(1) + " " + numbers.getDouble(2) + " " + numbers.getLong(5) + " "
            + numbers.getBigInteger(6).add(BigInteger.ONE) + " " + numbers.getBigDecimal(4).scale() + " " + numbers.optInt(20, 7));
        System.out.println(object.getString("name") + object.optString("missing", "default") + object.isNull("nothing")
            + object.isNull("absent") + object.has("nothing") + object.getBoolean("yes") + object.opt("absent"));
        show(() -> object.getInt("name"));
        show(() -> object.get("absent"));
        show(() -> object.getJSONObject("numbers"));
        show(() -> object.getString("nothing"));
        show(() -> numbers.getString(0));
        show(() -> numbers.get(99));
        show(() -> object.query("/nested/deep/0/0/0"));
        show(() -> object.optQuery("/nested/none"));
        show(() -> object.query("nested"));
        show(() -> new JSONPointer("/a~1b/~0c").toURIFragment());
        show(() -> JSONPointer.builder().append("x/y").append(3).build());
        object.remove("nested");
        object.put("name", (Object) null).put("yes", 1).increment("yes").increment("count").append("list", "a").append("list", 2.0);
        object.accumulate("no", true).put("big", new BigDecimal("1.10")).putOpt("skipped", null).put("float", 1.5f);
        System.out.println(object);
        System.out.println(object.similar(new JSONObject(object.toString())) + " " + object.similar(numbers) + " "
            + new JSONObject("{a:1.0}").similar(new JSONObject("{a:1}")) + " " + new JSONObject("{a:[1]}").similar(new JSONObject("{a:[2]}")));
        show(() -> object.put("bad", Double.NaN));
        show(() -> object.put(null, 1));
        show(() -> object.putOnce("yes", 1));
        System.out.println(new JSONObject(object, "yes", "count", "none") + " " + JSONObject.quote("a\"\t</x>\u0001") + " "
            + JSONObject.numberToString(1.50) + " " + JSONObject.stringToValue("12") + " " + JSONObject.stringToValue("012") + " "
            + JSONObject.valueToString(List.of(1, "b")) + " " + JSONObject.wrap(null) + " " + new JSONObject(object, "big").toMap());
    }

    static void arrays() throws IOException {
        Map<String, Object> map = new LinkedHashMap<>();
        map.put("list", List.of(1, 2L, 'c', "text", new Point(1, 2)));
        map.put("map", Map.of("k", new int[] {1, 2}));
        map.put("array", new String[][] {{"a"}, {}});
        map.put("none", null);
        System.out.println(new JSONObject(map));
        JSONArray array = new JSONArray(new double[] {1, 2.5}).put(3).put("x").put(new Point(3, 4)).put(List.of(true)).put(7, 1).put(Map.of("a", 1));
        System.out.println(array + " " + array.length() + " " + array.isNull(6) + " " + array.join("; "));
        System.out.println(array.toString(4));
        System.out.println(array.remove(0) + " " + array.toList().size() + " " + array.optJSONArray(4) + " " + array.optJSONObject(7));
        array.putAll(new JSONArray("[1,,'two',]")).clear();
        System.out.println(array + " " + array.isEmpty() + " " + new JSONArray("[1,,'two',]"));
        System.out.println(new JSONArray("[1,2]").toJSONObject(new JSONArray("['a','b']")));

        StringWriter writer = new StringWriter();
        new JSONObject("{\"a\":[1,{\"b\":2}]}").write(writer, 1, 3);
        System.out.println(writer);
        System.out.println(new JSONStringer().object().key("a").value(1).key("b").array().value("x").value(null).value(2.0).endArray().endObject());
        StringBuilder built = new StringBuilder();
        new JSONWriter(built).array().value(new Point(5, 6)).object().endObject().endArray();
        System.out.println(built);
        show(() -> new JSONStringer().array().endObject());
        show(() -> new JSONStringer().object().value(1));

        StringBuilder large = new StringBuilder("[");
        for (int i = 0; i < 2000; i++) large.append(i == 0 ? "" : ",").append("\"item ").append(i).append("\"");
        JSONArray many = new JSONArray(new JSONTokener(new Slow(large.append(']').toString())));
        System.out.println(many.length() + " " + many.get(1999) + " " + many.toString().equals(large.toString()));
        System.out.println(new JSONObject(new JSONTokener(new Slow(TEXT))).similar(new JSONObject(TEXT)));
        JSONTokener tokener = new JSONTokener("one 'two' [3] {4:5} x");
        while (tokener.more()) System.out.print(tokener.nextValue() + tokener.toString() + "; ");
        System.out.println();
    }

    static void mistakes() {
        for (String bad : new String[] {"", "{", "{a}", "{a:1 b:2}", "{a:1,a:2}", "{a:'x\ny'}", "{'a':\"\\x\"}", "{a:\"\\u12\"}", "{:1}", "{a:1}}", "[1]"}) {
            show(() -> new JSONObject(bad));
        }
        for (String bad : new String[] {"", "[", "[1", "[1 2]", "{}", "[1,2", "[" + "[".repeat(600)}) show(() -> new JSONArray(bad));
    }

    static void formats() {
        JSONObject xml = XML.toJSONObject("""
            <?xml version="1.0"?><!-- none --><shop open="true"><item id="1">Tea &amp; milk</item><item id="2"><![CDATA[<raw>]]></item>
            <empty/><price>2.50</price><text>&#x41;&#66;</text></shop>""");
        System.out.println(xml.toString(1));
        System.out.println(XML.toString(xml));
        System.out.println(XML.toString(xml, "root", 2));
        System.out.println(XML.toJSONObject("<a>1</a><a>02</a>", true) + " " + XML.escape("<'\"&>") + " " + XML.unescape("&lt;&#65;"));
        show(() -> XML.toJSONObject("<a><b></a>"));
        show(() -> XML.toJSONObject("<a"));
        System.out.println(JSONML.toJSONArray("<a x='1'>t<b/></a>") + " " + JSONML.toJSONObject("<a x='1'>t<b/></a>"));
        System.out.println(JSONML.toString(new JSONArray("['a',{x:1},'t',['b']]")));
        JSONArray rows = CDL.toJSONArray("name,age\n\"A, B\",3\nC,\n");
        System.out.println(rows + "\n" + CDL.toString(rows));
        System.out.println(HTTP.toJSONObject("GET /x HTTP/1.1\nHost: here\n") + " " + HTTP.toString(new JSONObject("{Method:GET,'Request-URI':'/','HTTP-Version':'HTTP/1.1',Host:h}")).trim());
        System.out.println(Cookie.toJSONObject("a=b%20c; path=/; secure") + " " + Cookie.toString(new JSONObject("{name:'n x',value:'v;',secure:true}")));
        System.out.println(CookieList.toJSONObject("a=1;b=2") + " " + CookieList.toString(new JSONObject("{a:'1;'}")));
    }

    public static void main(String[] args) throws IOException {
        objects();
        arrays();
        mistakes();
        formats();
        new JSONObject("{\"a\":[1,2}");
    }
}
