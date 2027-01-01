package java.util.concurrent;

public class Semaphore {
    private int permits;

    public Semaphore(int permits) {
        this.permits = permits;
    }

    public void acquire() throws InterruptedException {
    }

    public void release() {
        permits++;
    }

    public int availablePermits() {
        return permits;
    }
}
