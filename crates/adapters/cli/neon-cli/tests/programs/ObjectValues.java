/** Classes with fields, constructors and methods, without inheritance. */
public class ObjectValues {
    static int created;

    static class Point {
        static final Point ORIGIN = new Point();
        final int x;
        final int y;
        private String label = "p" + ++created;

        Point() { this(0, 0); }
        Point(int x, int y) {
            this.x = x;
            this.y = y;
            if (x < 0) return;
            label += "+";
        }
        Point plus(Point other) { return new Point(x + other.x, y + other.y); }
        static Point of(int both) { return new Point(both, both); }
        double length() { return Math.sqrt(x * x + y * y); }
        public String toString() { return label + "(" + x + ", " + y + ")"; }
    }

    static class Node {
        int value;
        Node next;
        Node(int value, Node next) { this.value = value; this.next = next; }
    }

    static class Stack {
        private Node top;
        private int size;

        Stack push(int value) {
            top = new Node(value, top);
            size++;
            return this;
        }
        int pop() {
            Node old = top;
            top = top.next;
            size--;
            return old.value;
        }
        boolean isEmpty() { return top == null; }
    }

    static class Tree {
        Tree left, right;
        String key;
        int count = 1;

        Tree(String key) { this.key = key; }

        void add(String k) {
            int order = k.compareTo(key);
            if (order == 0) {
                count++;
            } else if (order < 0) {
                if (left == null) left = new Tree(k); else left.add(k);
            } else {
                if (right == null) right = new Tree(k); else right.add(k);
            }
        }

        void print() {
            if (left != null) left.print();
            System.out.print(key + (count > 1 ? "*" + count : "") + " ");
            if (right != null) right.print();
        }
    }

    static class Order {
        int a = trace("a", 1);
        int b;
        int c = trace("c", a + 1);
        final int d;

        Order(int n) {
            System.out.print("[body " + a + b + c + "] ");
            final int twice;
            if (n > 0) twice = n * 2; else twice = 0;
            d = twice;
            b = trace("b", n);
        }
    }
    static int trace(String name, int value) {
        System.out.print(name + value + " ");
        return value;
    }

    private int secret = 7;
    private static ObjectValues shared = new ObjectValues();
    private int reveal() { return secret + this.secret; }

    static Point nothing() { return null; }

    public static void main(String[] args) {
        Point p = new Point(3, 4), q = Point.of(1);
        System.out.println(p + " " + q + " " + p.plus(q) + " " + p.length() + " " + Point.ORIGIN);
        System.out.println((p == p) + " " + (p == q) + " " + (nothing() == null) + " " + nothing());
        System.out.println(p.label.length() + p.x + new Point(-1, 5).label);

        Stack stack = new Stack().push(1).push(2).push(3);
        stack.push(stack.pop() * 10).push(5);
        while (!stack.isEmpty()) System.out.print(stack.pop() + (stack.isEmpty() ? "\n" : " "));

        Tree tree = new Tree("m");
        for (String s : new String[] {"d", "x", "a", "m", "f", "x", "x", "z"}) tree.add(s);
        tree.print();
        System.out.println();

        Order order = new Order(4);
        System.out.println(order.d);
        System.out.println(shared.reveal() + shared.secret++ + ++shared.secret);

        Node n = new Node(1, new Node(2, null));
        n.next.next = n;
        n.next.next.value += 5;
        n.next.value <<= n.value;
        n = n.next = new Node(n.value, n.next);
        System.out.println(n.value + " " + n.next.value + " " + n.next.next.value);

        Point[] points = new Point[3];
        Node[][] grid = {{new Node(8, null)}, null};
        points[1] = p;
        points[2] = new Point(points[1].y, grid[0][0].value++);
        for (Point each : points) System.out.print(each + " ");
        System.out.println(grid[0][0].value + points.length);

        long sum = 0;
        for (int i = 0; i < 1000000; i++) sum += Point.of(i).plus(p).x;
        System.out.println(sum + " " + created);
        System.out.println(new Helper(2).helped().times + Helper.total + new Helper(3).twice.times);
    }
}

class Helper {
    static int total = ObjectValues.trace("total", 100);
    int times;
    Helper twice;

    Helper(int times) {
        this.times = times;
        if (times < 10) twice = new Helper(times * 10);
        total += times;
    }
    Helper helped() { times++; return this; }
}
