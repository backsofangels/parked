import com.sun.management.HotSpotDiagnosticMXBean;
import java.lang.management.ManagementFactory;
import java.util.concurrent.*;
import java.util.concurrent.locks.*;

/** Source of the dumpfile21 fixtures. Run: java VirtualDemo.java <absolute output dir> */
public class VirtualDemo {
    static final Object ORDERS = new Object(), STOCK = new Object(), MAILBOX = new Object();
    static final ReentrantLock CACHE = new ReentrantLock();
    static final CountDownLatch HELD = new CountDownLatch(2), NEVER = new CountDownLatch(1);

    static void nested(Object first, Object second) {
        synchronized (first) {
            HELD.countDown();
            try { HELD.await(); } catch (InterruptedException e) { throw new IllegalStateException(e); }
            synchronized (second) { System.out.println("unreachable"); }
        }
    }

    static void sleep() {
        try { Thread.sleep(600_000); } catch (InterruptedException e) { throw new IllegalStateException(e); }
    }

    static void start(String name, Runnable body) {
        Thread t = new Thread(body, name);
        t.setDaemon(true);
        t.start();
    }

    public static void main(String[] args) throws Exception {
        start("order-writer", () -> nested(ORDERS, STOCK));
        start("stock-writer", () -> nested(STOCK, ORDERS));
        HELD.await();
        Thread.sleep(300);
        start("order-reader", () -> { synchronized (ORDERS) { System.out.println("unreachable"); } });
        start("mailbox-consumer", () -> { synchronized (MAILBOX) { try { MAILBOX.wait(); } catch (InterruptedException e) { } } });
        start("cache-loader", () -> { CACHE.lock(); sleep(); });
        Thread.sleep(200);
        start("cache-reader", CACHE::lock);
        start("", VirtualDemo::sleep);
        start("evil \"<img src=x onerror=alert(1)>\"", VirtualDemo::sleep);
        Thread.ofVirtual().name("virtual-parked").start(() -> { try { NEVER.await(); } catch (InterruptedException e) { } });
        Thread.ofVirtual().name("virtual-sleeper").start(VirtualDemo::sleep);
        Thread.ofVirtual().start(VirtualDemo::sleep); // unnamed
        ExecutorService pool = Executors.newVirtualThreadPerTaskExecutor();
        pool.submit(CACHE::lock);
        pool.submit(VirtualDemo::sleep);
        Thread.sleep(1000);

        var mx = ManagementFactory.getPlatformMXBean(HotSpotDiagnosticMXBean.class);
        var text = HotSpotDiagnosticMXBean.ThreadDumpFormat.TEXT_PLAIN;
        var json = HotSpotDiagnosticMXBean.ThreadDumpFormat.JSON;
        mx.dumpThreads(args[0] + "/warmup.txt", text);
        mx.dumpThreads(args[0] + "/warmup.json", json);
        mx.dumpThreads(args[0] + "/dumpfile21.txt", text);
        mx.dumpThreads(args[0] + "/dumpfile21.json", json);
        Runtime.getRuntime().halt(0);
    }
}
