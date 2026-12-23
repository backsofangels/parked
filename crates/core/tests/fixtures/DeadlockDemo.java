import java.util.concurrent.*;
import java.util.concurrent.locks.*;

/** Source of the fixtures in this folder: every thread ends in a known state. */
public class DeadlockDemo {
    static final Object ORDERS = new Object(), STOCK = new Object(), MAILBOX = new Object();
    static final ReentrantLock J1 = new ReentrantLock(), J2 = new ReentrantLock(), CACHE = new ReentrantLock();
    static final CountDownLatch HELD = new CountDownLatch(4);

    static void nested(Object first, Object second) {
        synchronized (first) {
            ready();
            synchronized (second) { System.out.println("unreachable"); }
        }
    }

    static void nestedJuc(ReentrantLock first, ReentrantLock second) {
        first.lock();
        ready();
        second.lock();
    }

    static void ready() {
        HELD.countDown();
        try { HELD.await(); } catch (InterruptedException e) { throw new IllegalStateException(e); }
    }

    static void sleep(long ms) {
        try { Thread.sleep(ms); } catch (InterruptedException e) { throw new IllegalStateException(e); }
    }

    static void start(String name, Runnable body) {
        Thread t = new Thread(body, name);
        t.setDaemon(true);
        t.start();
    }

    public static void main(String[] args) throws Exception {
        start("order-writer", () -> nested(ORDERS, STOCK));
        start("stock-writer", () -> nested(STOCK, ORDERS));
        start("juc-a", () -> nestedJuc(J1, J2));
        start("juc-b", () -> nestedJuc(J2, J1));
        HELD.await();
        sleep(300);
        for (int i = 1; i <= 3; i++) start("order-reader-" + i, () -> { synchronized (ORDERS) { System.out.println("unreachable"); } });
        start("mailbox-consumer", () -> { synchronized (MAILBOX) { try { MAILBOX.wait(); } catch (InterruptedException e) { } } });
        start("cache-loader", () -> { CACHE.lock(); sleep(600000); });
        sleep(200);
        start("cache-reader", CACHE::lock);
        start("spinner", () -> { double x = 0; while (true) x += Math.sin(x); });
        start("evil \"<img src=x onerror=alert(1)>\"", () -> sleep(600000));
        ExecutorService pool = Executors.newFixedThreadPool(4, r -> { Thread t = new Thread(r); t.setDaemon(true); return t; });
        for (int i = 0; i < 4; i++) pool.submit(() -> { });
        if (args.length > 0) { // OpenJ9: dump from inside, twice, with a thread that ends in between
            start("short-lived", () -> sleep(1500));
            sleep(1000);
            for (int i = 0; i < 2; i++) {
                System.gc();
                Class.forName("com.ibm.jvm.Dump").getMethod("JavaDump").invoke(null);
                sleep(3000);
            }
            Runtime.getRuntime().halt(0);
        }
        System.out.println("READY");
        sleep(600000);
    }
}
