public class NestTrace {
    int n;
    class In { int f(int d) { return new Object() { int g() { class Lo { final int v; { v = d / n; } } return new Lo().v; } }.g(); } }
    public static void main(String[] args) {
        class Start { Start() { Runnable r = () -> System.out.println(new NestTrace().new In().f(3)); r.run(); } }
        new Start();
    }
}
