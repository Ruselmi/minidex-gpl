public class WaitNotifyDemo {
    private static final int N = 5;
    private static final Object lock = new Object();
    private static final int[] buf = new int[N];
    private static int count = 0;
    private static int head = 0;
    private static int tail = 0;

    private static class Producer extends Thread {
        public void run() {
            for (int i = 1; i <= N; i++) {
                synchronized (lock) {
                    while (count == N) {
                        try {
                            lock.wait();
                        } catch (InterruptedException e) {
                            return;
                        }
                    }
                    buf[tail] = i;
                    tail = (tail + 1) % N;
                    count++;
                    lock.notifyAll();
                }
            }
        }
    }

    private static class Consumer extends Thread {
        public void run() {
            for (int i = 0; i < N; i++) {
                synchronized (lock) {
                    while (count == 0) {
                        try {
                            lock.wait();
                        } catch (InterruptedException e) {
                            return;
                        }
                    }
                    int v = buf[head];
                    head = (head + 1) % N;
                    count--;
                    lock.notifyAll();
                    System.out.println("got " + v);
                }
            }
        }
    }

    public static void main(String[] args) throws Exception {
        Thread p = new Producer();
        Thread c = new Consumer();
        p.start();
        c.start();
        p.join();
        c.join();
        System.out.println("done");
    }
}
