package my.example;

public class ClassName {
    public static int count;
    public static final String label = "test";
    public double my_field;
    public OtherClass other;

    public static void funcA(String a, int b) {
        count = a.length() + b;
    }

    public String funcC(OtherClass c) {
        return c == null ? null : c.text;
    }

    public int add(int x) { return x + 1; }
    public int add(int x, int y) { return x + y; }
    public int subtract(int left, int right) { return left - right; }
    public boolean flip(boolean b) { return !b; }
}

class OtherClass {
    String text = "hello";
}
