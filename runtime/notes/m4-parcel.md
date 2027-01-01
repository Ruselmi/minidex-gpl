# In-memory Parcel / Binder IPC core

Session: 2027-01-01. Scope: `framework/src/android/os/{Parcel,Binder,Parcelable,RemoteException}.java`,
rebuilt `framework/android_stubs.{jar,dex}`, new fixture `tests/m4_parcel.rs`
(`tests/java_src/m4_parcel/M4Parcel.java`, `tests/fixtures/m4_parcel.dex`).

## Parcel

`android.os.Parcel` is now backed by a growable little-endian `byte[]` with a
`position` cursor and a `dataSize` high-water mark. Implemented (pure Java, no
ByteBuffer, no native calls beyond `Float.floatToIntBits`/`Double.doubleToLongBits`
which the VM already provides):

- header: `dataSize`, `dataPosition`, `setDataPosition`, `setDataSize`,
  `dataAvail`, `hasFileDescriptors`
- primitives: `writeInt`/`readInt`, `writeLong`/`readLong`,
  `writeFloat`/`readFloat`, `writeDouble`/`readDouble`, `writeBoolean`/
  `readBoolean`, `writeByte`/`readByte`
- strings: `writeString`/`readString` (length `-1` = null, UTF-16 code units,
  so unicode round-trips), `writeCharSequence`/`readCharSequence`
- arrays: byte/int/long/float/double/boolean/String (`write*`, `read*`,
  `create*`), `writeByteArray(b, off, len)`, `readByteArray(byte[])`
- lists: `writeStringList`/`readStringList`/`createStringArrayList`,
  `writeTypedList`/`readTypedList`/`createTypedArrayList`,
  `writeTypedArray`/`createTypedArray`/`readTypedArray`,
  `writeParcelableArray`/`readParcelableArray`,
  `writeTypedObject`/`readTypedObject`
- Parcelable: `writeParcelable` writes a presence int, the class name and
  `writeToParcel`; `readParcelable` resolves `CREATOR` via `Class.forName` +
  public static field reflection and calls `createFromParcel` (returns null on
  any failure). Nullable, tested round trip on both JVM and VM.
- `writeValue`/`readValue` for null/String/Integer/Long/Boolean/Float/Double/
  byte[]/Parcelable/IBinder/Bundle; `writeBundle`/`readBundle` iterate
  `BaseBundle.keySet()` and encode each value via `writeValue`;
  `writeList`/`readArrayList`, `writeMap`/`readHashMap`
- binders: `writeStrongBinder`/`readStrongBinder` keep an in-process identity
  table (`ArrayList<IBinder>`, `==` lookup), `writeStrongInterface`,
  `writeInterfaceToken`/`enforceInterface` (string token; mismatch throws
  `SecurityException`)
- marshalling: `appendFrom`, `unmarshall`, `marshall`
- exceptions: `writeNoException`/`readException` (non-zero code throws
  `RuntimeException`)
- pooling: `obtain()` pops from a static 8-slot pool after resetting
  `position`/`dataSize`; `recycle()` resets and pushes back
- `writeSerializable`/`readSerializable` go through `writeValue`/`readValue`

Boundary behavior: reads past `dataSize` are lenient and yield the old stub
defaults (`0`, `false`, `null`; `createTypedArrayList` returns an empty list)
without advancing past the end, which keeps pre-existing fixtures that read
after a write without rewinding (e.g. `framework_expand`,
`framework_expand6`) green. `enforceInterface` is a no-op when no token is
available at the cursor and throws `SecurityException` only for a non-null
mismatched token. `setDataPosition` clamps to `[0, dataSize]`.

## Binder

`android.os.Binder` keeps `mOwner`/`mDescriptor` from `attachInterface`.
`queryLocalInterface(descriptor)` returns the owner when the descriptor is null
or matches, else null. `getInterfaceDescriptor()` returns the stored
descriptor. `transact(code, data, reply, flags)` rewinds `data` to position 0
(so the callee reads arguments from the start, as with a driver-delivered
parcel) and dispatches to the overridable `onTransact` hook, which returns
false by default. `pingBinder`/`isBinderAlive` are true; `linkToDeath`/
`unlinkToDeath` maintain a recipient list. Static calling-identity helpers keep
their previous signatures (`clearCallingIdentity()` stays `void` for DEX
compatibility with already-built fixtures).

`Parcelable.ClassLoaderCreator` was fixed from an empty class into the real
`interface ClassLoaderCreator<T> extends Creator<T>`; `RemoteException` gained
a `(String, Throwable)` constructor. `IBinder`/`IInterface` unchanged.

## Keeping existing fixtures green

All pre-existing method descriptors on Parcel/Binder were preserved; only
behavior changed. `IBinder.transact` still declares `throws RemoteException`.

## Verification

`tests/m4_parcel.rs` runs `M4Parcel` against the bundled stub dex and compares
byte-for-byte with JVM output (captured via `javac --release 8` + `java` with
`framework/android_stubs.jar`). It covers primitives, unicode strings, null
strings, arrays, Parcelable/Parcelable[] via reflection, string lists, Bundle,
obtain/recycle pooling, marshall/unmarshall/appendFrom, `Binder` interface
attach/query, `transact` dispatch through an interface proxy, raw transact,
unknown-code false, strong-binder parcel round trip and liveness.

Rebuild commands:

```
cd framework
javac --release 8 -encoding UTF-8 -d out_stubs_new $(find src -name '*.java')
jar cf android_stubs.jar -C out_stubs_new .
java -Dcom.android.tools.r8.dexContainerExperiment=true \
  -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
  com.android.tools.r8.D8 --min-api 37 --output <outdir> android_stubs.jar
mv <outdir>/classes.dex android_stubs.dex
```

Full `cargo test --no-fail-fast -j 1` result is in the session report.
