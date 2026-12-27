package my.example;

public class ClassName {
    public static int count;
    public static final String label = "test";
    public final static int version = 2;
    public double my_field;
    public int type;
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
    public int match(int type) { return type + 10; }
    public int kind() { return 1; }
    public boolean flip(boolean b) { return !b; }
    public void fail() { throw new IllegalStateException("boom"); }
}

class SubClassName extends ClassName {
    public double my_field = 9.5;

    @Override
    public int kind() { return 2; }
}

class OtherClass {
    String text = "hello";
}
