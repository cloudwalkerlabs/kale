import java.io.IOException;
import java.io.InputStream;
import java.lang.ref.WeakReference;

public class Fixture extends ClassLoader {
    public Fixture() {
        super(null);
    }

    @Override
    protected Class<?> findClass(String name) throws ClassNotFoundException {
        String path = "/" + name.replace('.', '/') + ".class";
        try (InputStream stream = Fixture.class.getResourceAsStream(path)) {
            if (stream == null) throw new ClassNotFoundException(name);
            byte[] bytes = stream.readAllBytes();
            return defineClass(name, bytes, 0, bytes.length);
        } catch (IOException error) {
            throw new ClassNotFoundException(name, error);
        }
    }

    private static WeakReference<ClassLoader> loader;
    private static WeakReference<Class<?>> type;

    public static void watch(Class<?> target) {
        loader = new WeakReference<>(target.getClassLoader());
        type = new WeakReference<>(target);
    }

    public static boolean collected() throws InterruptedException {
        for (int i = 0; i < 100; i++) {
            if (loader.get() == null && type.get() == null) return true;
            System.gc();
            Thread.sleep(10);
        }
        return false;
    }
}
