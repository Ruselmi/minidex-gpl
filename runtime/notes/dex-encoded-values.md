# DEX encoded_value index sign-extension fix

`Dex::encoded_value` in `src/dex.rs` read every encoded value payload with a
single sign-extending helper. DEX stores string/type/field/method/method-type/
method-handle/enum indices as unsigned values; sign extension turned an index
with the top bit set into a negative `i64`, and the subsequent cast to `u32`
produced a huge index that panicked in `Dex::string`/`type_name` bounds
lookups (for example a static final `String` whose string index was >= 128
when encoded in one byte, or any two-byte index >= 0x8000).

## Fix

- Split the reader into `read_unsigned` (zero-extends) and `read_signed`
  (sign-extends based on the byte count).
- Switched to unsigned reads: `VALUE_CHAR` (0x03), `VALUE_FLOAT` (0x10),
  `VALUE_DOUBLE` (0x11), `VALUE_METHOD_TYPE` (0x15), `VALUE_METHOD_HANDLE`
  (0x16), `VALUE_STRING` (0x17), `VALUE_TYPE` (0x18), `VALUE_FIELD` (0x19),
  `VALUE_METHOD` (0x1a), `VALUE_ENUM` (0x1b), `VALUE_ARRAY` (0x1c),
  `VALUE_ANNOTATION` (0x1d), `VALUE_BOOLEAN` (0x1f).
- Kept signed reads for `VALUE_BYTE` (0x00), `VALUE_SHORT` (0x02),
  `VALUE_INT` (0x04), `VALUE_LONG` (0x06), per the DEX spec.

## Test

`tests/dex_encoded_values.rs` builds a synthetic v35 DEX with 32,769 string
entries and one class whose static values contain:

- `VALUE_STRING` index 128 encoded in one byte (the old reader sign-extended
  it to -128 and panicked).
- `VALUE_STRING` index 0x8000 encoded in two bytes with the sign bit set.
- `VALUE_TYPE` type index 128 in one byte.
- Signed `byte`/`short`/`int`/`long` literals, unsigned `char`, a field index
  that must still advance the parser by its encoded width, and a boolean.

All values round-trip through `Dex::static_values`.
