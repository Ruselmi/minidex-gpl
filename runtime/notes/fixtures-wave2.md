# Fixtures wave 2 — lambda & wait/notify

Two Java fixtures for the next runtime milestones. Neither is wired into `cargo test` yet
(both hit unimplemented VM features); they exist so the M3/M4 work has fixed targets.

## 1. `tests/fixtures/lambda.dex`

- Source: `tests/java_src/lambda/Op.java`, `tests/java_src/lambda/LambdaDemo.java`
- Main class descriptor: `LLambdaDemo;` (`dexrun tests/fixtures/lambda.dex LambdaDemo`)
- Compiled with `javac --release 17` (class file major 61).
- What it exercises:
  - non-capturing lambda `(a, b) -> a + b` (`lambda$main$0`)
  - second non-capturing lambda `(a, b) -> a * b` (`lambda$main$1`)
  - capturing lambda `(a, b) -> a + b + k` with a captured local (`lambda$main$2`)
  - lambda reading a static field (`lambda$main$3`)
  - statically bound method reference `LambdaDemo::sub` (`lambda$main$4`)
  - all five go through invokestatic, invokedynamic bootstrap
    `java.lang.invoke.LambdaMetafactory.metafactory`, and the generated lambda object's
    `Op.apply(II)I` invoke-interface call.
- Expected stdout on a JVM (verified with OpenJDK 17.0.19):

```
sum=7
mul=12
capture=13
field=103
staticref=5
```

- Current minidex status (verified): `cargo run --bin dexrun -- tests/fixtures/lambda.dex LambdaDemo`
  parses the container and entry class, then exits 1 with `error: bad call site 0`.
  `invoke-custom` only handles `StringConcatFactory` today.

### Build quirk (important)

D8 **desugars lambdas into synthetic classes by default** for this toolchain, even with
`--min-api 37` (it prints `Warning: An API level of 37 is not supported by this compiler`,
internally falling back to API 36 semantics and desugaring them). That produces a
`lambda.dex` full of `LLambdaDemo$0;` classes with **no** `LambdaMetafactory` call site —
useless for testing invokedynamic. Pass `--no-desugaring` to keep the real bootstrap:

```sh
W=~/.capy/work/fixtures-wave2
D8="$(cygpath -w /c/Users/rusel/.capy/work/build-tools/android-37.0/lib/d8.jar)"
javac --release 17 -d "$W/lambda-classes" tests/java_src/lambda/Op.java tests/java_src/lambda/LambdaDemo.java
(cd "$W/lambda-classes" && jar cf ../lambda.jar .)   # D8 rejects a bare class directory
java -Dcom.android.tools.r8.dexContainerExperiment=true -cp "$D8" com.android.tools.r8.D8 \
  --no-desugaring --min-api 37 --output "$W/lambda-dex" "$W/lambda.jar"
cp "$W/lambda-dex/classes.dex" tests/fixtures/lambda.dex
```

`LambdaMetafactory` references are present in the output; the container header is `dex\n041`.

## 2. `tests/fixtures/waitnotify.dex`

- Source: `tests/java_src/waitnotify/WaitNotifyDemo.java`
- Main class descriptor: `LWaitNotifyDemo;` (`dexrun tests/fixtures/waitnotify.dex WaitNotifyDemo`)
- Compiled with `javac --release 8` (string concatenation uses `StringBuilder`, so the fixture
  isolates wait/notify from lambda/indy support).
- What it exercises: a bounded producer/consumer pair (`Producer`/`Consumer` `Thread`
  subclasses) sharing a static `Object lock`, ring buffer, and three static ints. Each side
  uses `synchronized (lock)` (monitorenter/monitorexit), `lock.wait()` inside a
  `while (count == ...)` guard, and `lock.notifyAll()` after every mutation, plus
  `Thread.start()` and `Thread.join()` in `main`.
- Expected stdout on a JVM (verified with OpenJDK 17.0.19, deterministic because the ring
  buffer is FIFO and consumer prints only values 1..5):

```
got 1
got 2
got 3
got 4
got 5
done
```

- Current minidex status (verified): `cargo run --bin dexrun -- tests/fixtures/waitnotify.dex WaitNotifyDemo`
  parses the container and exits 0 with **no output** — the `Object.wait`/`notifyAll`
  natives are not implemented yet, so the VM drains without producing the lines above.

### Build

```sh
javac --release 8 -d "$W/waitnotify-classes" tests/java_src/waitnotify/WaitNotifyDemo.java
(cd "$W/waitnotify-classes" && jar cf ../waitnotify.jar .)
java -Dcom.android.tools.r8.dexContainerExperiment=true -cp "$D8" com.android.tools.r8.D8 \
  --min-api 37 --output "$W/waitnotify-dex" "$W/waitnotify.jar"
cp "$W/waitnotify-dex/classes.dex" tests/fixtures/waitnotify.dex
```

D8 emits the same benign "API level 37 is not supported" warning; the output is a `dex\n041`
container. A class directory must be jarred before D8 will accept it.

## Verification run (2026-12-31)

- `javac`/`java` 17.0.19 (Microsoft OpenJDK); D8 from build-tools `android-37.0`.
- `cargo run --bin dexrun -- tests/fixtures/lambda.dex LambdaDemo` → exit 1, `error: bad call site 0`.
- `cargo run --bin dexrun -- tests/fixtures/waitnotify.dex WaitNotifyDemo` → exit 0, empty stdout.
- `cargo test` → all existing suites green (17 passed, 4 ignored).
