package my.example;

public class ClassName {
    public static int count;
    public static final String label = "test";
    public final static int version = 2;
    public double my_field;
    public int type;
    public OtherClass other;

    public ClassName() {}

    public ClassName(int initialType) {
        this.type = initialType;
    }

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

    public int sumInts(int[] values) {
        int total = 0;
        for (int v : values) {
            total += v;
        }
        return total;
    }

    public int countOthers(OtherClass[] values) {
        return values == null ? -1 : values.length;
    }

    public int sumMatrix(int[][] matrix) {
        int total = 0;
        for (int[] row : matrix) {
            for (int v : row) {
                total += v;
            }
        }
        return total;
    }

    public static native int nativeDouble(int value);

    public static final class Inner {
        public final int value;

        public Inner(int value) {
            this.value = value;
        }

        public int getValue() {
            return value;
        }
    }
}

class ReentrantInit {
    public static final int value;

    static {
        value = nativeTrigger();
    }

    private static native int nativeTrigger();

    public static int read() {
        return value;
    }
}

class SubClassName extends ClassName {
    public double my_field = 9.5;

    @Override
    public int kind() { return 2; }
}

class OtherClass {
    String text = "hello";
}
