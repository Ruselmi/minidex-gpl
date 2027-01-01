package java.util.concurrent;

import java.util.ArrayList;
import java.util.Collection;
import java.util.List;

public class Executors {
    private Executors() {
    }

    public static ExecutorService newSingleThreadExecutor() {
        return new InlineExecutorService();
    }

    public static ExecutorService newSingleThreadExecutor(ThreadFactory threadFactory) {
        return new InlineExecutorService();
    }

    public static ExecutorService newFixedThreadPool(int nThreads) {
        return new InlineExecutorService();
    }

    public static ExecutorService newFixedThreadPool(int nThreads, ThreadFactory threadFactory) {
        return new InlineExecutorService();
    }

    public static ExecutorService newCachedThreadPool() {
        return new InlineExecutorService();
    }

    public static ExecutorService newCachedThreadPool(ThreadFactory threadFactory) {
        return new InlineExecutorService();
    }

    public static ExecutorService newWorkStealingPool() {
        return new InlineExecutorService();
    }

    public static ScheduledExecutorService newScheduledThreadPool(int corePoolSize) {
        return new InlineExecutorService();
    }

    public static ThreadFactory defaultThreadFactory() {
        return new ThreadFactory() {
            public Thread newThread(Runnable r) {
                return new Thread(r);
            }
        };
    }

    public static ThreadFactory privilegedThreadFactory() {
        return defaultThreadFactory();
    }

    public static <T> Callable<T> callable(Runnable task, T result) {
        return new CallableAdapter<T>(task, result);
    }

    static class CallableAdapter<T> implements Callable<T> {
        final Runnable task;
        final T result;

        CallableAdapter(Runnable task, T result) {
            this.task = task;
            this.result = result;
        }

        public T call() {
            if (task != null) {
                task.run();
            }
            return result;
        }
    }

    static class InlineExecutorService implements ScheduledExecutorService {
        private boolean shutdown;

        public void execute(Runnable command) {
            if (command != null) {
                command.run();
            }
        }

        public Future<?> submit(Runnable task) {
            if (task != null) {
                task.run();
            }
            return new DoneFuture<Object>(null);
        }

        public <T> Future<T> submit(Runnable task, T result) {
            if (task != null) {
                task.run();
            }
            return new DoneFuture<T>(result);
        }

        public <T> Future<T> submit(Callable<T> task) {
            try {
                return new DoneFuture<T>(task.call());
            } catch (Exception e) {
                return new DoneFuture<T>(null);
            }
        }

        public ScheduledFuture<?> schedule(Runnable command, long delay, TimeUnit unit) {
            if (command != null) {
                command.run();
            }
            return new DoneScheduledFuture<Object>(null);
        }

        public <V> ScheduledFuture<V> schedule(Callable<V> callable, long delay, TimeUnit unit) {
            return new DoneScheduledFuture<V>(null);
        }

        public ScheduledFuture<?> scheduleAtFixedRate(Runnable command, long initialDelay, long period, TimeUnit unit) {
            return new DoneScheduledFuture<Object>(null);
        }

        public ScheduledFuture<?> scheduleWithFixedDelay(Runnable command, long initialDelay, long delay, TimeUnit unit) {
            return new DoneScheduledFuture<Object>(null);
        }

        public void shutdown() {
            shutdown = true;
        }

        public List<Runnable> shutdownNow() {
            shutdown = true;
            return new ArrayList<Runnable>();
        }

        public boolean isShutdown() {
            return shutdown;
        }

        public boolean isTerminated() {
            return shutdown;
        }

        public boolean awaitTermination(long timeout, TimeUnit unit) {
            return true;
        }

        public <T> List<Future<T>> invokeAll(Collection<? extends Callable<T>> tasks) {
            List<Future<T>> out = new ArrayList<Future<T>>();
            for (Callable<T> task : tasks) {
                out.add(submit(task));
            }
            return out;
        }

        public <T> T invokeAny(Collection<? extends Callable<T>> tasks) {
            for (Callable<T> task : tasks) {
                try {
                    return task.call();
                } catch (Exception e) {
                    return null;
                }
            }
            return null;
        }
    }

    static class DoneFuture<V> implements Future<V> {
        final V value;

        DoneFuture(V value) {
            this.value = value;
        }

        public boolean cancel(boolean mayInterruptIfRunning) {
            return false;
        }

        public boolean isCancelled() {
            return false;
        }

        public boolean isDone() {
            return true;
        }

        public V get() {
            return value;
        }

        public V get(long timeout, TimeUnit unit) {
            return value;
        }
    }

    static class DoneScheduledFuture<V> extends DoneFuture<V> implements ScheduledFuture<V> {
        DoneScheduledFuture(V value) {
            super(value);
        }

        public long getDelay(TimeUnit unit) {
            return 0L;
        }

        public int compareTo(Delayed o) {
            return 0;
        }
    }

    public static java.util.concurrent.ScheduledExecutorService newScheduledThreadPool(int p0, java.util.concurrent.ThreadFactory p1) { return null; }
    public static java.util.concurrent.ScheduledExecutorService newSingleThreadScheduledExecutor() { return null; }
    public static java.util.concurrent.ScheduledExecutorService newSingleThreadScheduledExecutor(java.util.concurrent.ThreadFactory p0) { return null; }
    public static java.util.concurrent.ExecutorService unconfigurableExecutorService(java.util.concurrent.ExecutorService p0) { return null; }
    public static java.util.concurrent.ScheduledExecutorService unconfigurableScheduledExecutorService(java.util.concurrent.ScheduledExecutorService p0) { return null; }
}
