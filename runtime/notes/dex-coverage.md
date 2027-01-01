# DEX opcode / platform-reference coverage

Tool: `scripts/dex_coverage.py` (pure Python, no deps). It parses the header,
string/type/proto/field/method IDs, class data and `code_item` instructions of
every `classes*.dex` in an APK (also accepts a `.dex`, a directory of `.dex`,
and DEX v41 multi-DEX containers), counts every executed opcode, and lists
top referenced platform classes/methods/fields (anything not defined in the
APK). The `HANDLED_OPCODES` set in the script mirrors the match arms in
`runtime/src/vm.rs` (error arms such as switch/cmp/fill-array-data and
float/double 2addr excluded).

Run:

```sh
cd runtime
python scripts/dex_coverage.py tests/fixtures/demo.apk
python scripts/dex_coverage.py C:/Users/rusel/.capy/work/di_test.apk --top 30
```

## demo.apk (fixture)

- 1 DEX, 2 classes, 9 code items, 89 instructions, 11 strings.
- 18 distinct opcodes; **0 not handled** by `vm.rs`.
- Platform refs: `StringBuilder` 10, `TextView` 5, `Button` 5, `Activity` 5,
  `LinearLayout` 4, `Log` 4, `Object` 2, `Toast` 2, `View$OnClickListener` 1.
- Top invoked platform methods: `Log.i` (4); `StringBuilder.<init>` (2),
  `append(String)` (2), `append(I)` (2), `toString` (2);
  `TextView.setText` (2); `LinearLayout.addView` (2).

## di_test.apk (DeviceInfo)

24,838,123 bytes; 1 DEX (`classes.dex`), 6,759 class defs, 33,323 code items,
856,677 instructions, 28,819 string loads, 0 call sites.
Payloads: packed-switch 1,442, fill-array-data 510, sparse-switch 107.

### Top opcodes present but NOT handled by `runtime/src/vm.rs`

| opcode | mnemonic | count | % instr | vm.rs status |
| --- | --- | ---: | ---: | --- |
| 0x31 | cmp-long | 1,706 | 0.20% | `cmp not implemented` |
| 0x2b | packed-switch | 1,442 | 0.17% | `switch not implemented` |
| 0xc8 | mul-float/2addr | 718 | 0.08% | `float/double 2addr not implemented` |
| 0x2d | cmpl-float | 572 | 0.07% | `cmp not implemented` |
| 0xc6 | add-float/2addr | 568 | 0.07% | `float/double 2addr not implemented` |
| 0x26 | fill-array-data | 510 | 0.06% | `fill-array-data not implemented` |
| 0xc9 | div-float/2addr | 452 | 0.05% | `float/double 2addr not implemented` |
| 0xcd | mul-double/2addr | 328 | 0.04% | `float/double 2addr not implemented` |
| 0xc7 | sub-float/2addr | 283 | 0.03% | `float/double 2addr not implemented` |
| 0x2e | cmpg-float | 216 | 0.03% | `cmp not implemented` |
| 0xce | div-double/2addr | 192 | 0.02% | `float/double 2addr not implemented` |
| 0xcb | add-double/2addr | 157 | 0.02% | `float/double 2addr not implemented` |
| 0x2f | cmpl-double | 130 | 0.02% | `cmp not implemented` |
| 0x2c | sparse-switch | 107 | 0.01% | `switch not implemented` |
| 0x30 | cmpg-double | 101 | 0.01% | `cmp not implemented` |
| 0xcc | sub-double/2addr | 87 | 0.01% | `float/double 2addr not implemented` |
| 0xca | rem-float/2addr | 11 | 0.00% | `float/double 2addr not implemented` |
| 0xcf | rem-double/2addr | 6 | 0.00% | `float/double 2addr not implemented` |

Total unhandled: 7,586 instructions (0.89% of 856,677). Everything else in
this APK falls in the handled set (`0x00..0x25`, `0x27`, `0x28..0x2a`,
`0x32..0x3d`, `0x44..0x72`, `0x74..0x78`, `0x7b..0x8f`, `0x90..0xc5`,
`0xd0..0xe2`, `0xfc/0xfd`).

### Top opcodes overall (for context)

`invoke-virtual` 100,656 (11.75%), `iget-object` 58,691 (6.85%),
`move-result-object` 56,028 (6.54%), `invoke-static` 41,908 (4.89%),
`const/4` 39,699 (4.63%), `move-result` 36,850 (4.30%),
`invoke-direct` 31,165 (3.64%), `if-eqz` 31,002 (3.62%),
`goto` 30,095 (3.51%), `const-string` 28,819 (3.36%),
`check-cast` 27,551 (3.22%), `new-instance` 25,831 (3.02%),
`return-void` 23,098 (2.70%), `iput-object` 19,014 (2.22%),
`iget` 18,307 (2.14%), `invoke-interface` 15,856 (1.85%).

### Top referenced platform classes (not in APK)

`Ljava/lang/StringBuilder;` 14,147, `Ljava/lang/Object;` 12,723,
`Ljava/lang/String;` 7,261, `Landroid/view/View;` 6,159,
`Ljava/util/ArrayList;` 5,549, `Ljava/util/List;` 3,990,
`Ljava/lang/Integer;` 3,154, `Landroid/content/Context;` 2,879,
`Landroid/os/Parcel;` 2,741, `Ljava/lang/Boolean;` 2,634,
`Ljava/util/Iterator;` 2,618, `Ljava/util/HashMap;` 2,312,
`Ljava/lang/Math;` 1,800, `Ljava/lang/Long;` 1,535,
`Ljava/lang/IllegalStateException;` 1,499, `Landroid/view/ViewGroup;` 1,459,
`Lorg/json/JSONObject;` 1,370, `Landroid/content/res/TypedArray;` 1,356,
`Landroid/util/Log;` 1,324, `Landroid/graphics/Rect;` 1,293.

### Top invoked platform methods

`StringBuilder.append(String)` 5,146; `Object.<init>` 4,025;
`Object.getClass` 3,152; `String.equals(Object)` 2,238;
`StringBuilder.toString` 2,193; `StringBuilder.<init>(String)` 1,428;
`Integer.valueOf(I)` 1,339; `Iterator.hasNext` 1,279; `Iterator.next` 1,273;
`ArrayList.add(Object)` 1,118; `Boolean.booleanValue` 1,080;
`Context.getString(I)` 884; `StringBuilder.append(Object)` 842;
`StringBuilder.append(I)` 838; `HashMap.put` 796; `ArrayList.get(I)` 761;
`StringBuilder.<init>()` 727; `ArrayList.<init>()` 703; `ArrayList.size` 669;
`Integer.intValue` 651; `List.add(Object)` 644;
`IllegalStateException.<init>(String)` 636;
`TextUtils.isEmpty(CharSequence)` 621; `List.size` 589;
`String.concat(String)` 576.

### Top accessed platform fields

`Build$VERSION.SDK_INT` 454; `Rect.left` 194; `Rect.top` 182;
`Rect.right` 180; `Rect.bottom` 157; `Boolean.TRUE` 99; `Boolean.FALSE` 98;
`Pair.first` 77; `AbstractList.modCount` 76; `TimeUnit.MILLISECONDS` 75;
`Locale.US` 72; `RectF.left` 66; `Pair.second` 66.

## Takeaways

1. Bridge the switch/cmp/fill-array-data gaps first: `cmp-long`,
   `packed-switch` (+payload), `cmpl-float`, `fill-array-data` (+payload),
   `cmpg-float`, `cmpl-double`, `sparse-switch` (+payload), `cmpg-double`.
2. Float/double 2addr ops (`add/sub/mul/div/rem` for float and double) are the
   other missing group; the binary op helper already exists for the 23x form.
3. Pure interpreter gaps are only 0.89% of static instructions in DeviceInfo,
   but the platform bridge is the dominant work: `StringBuilder`, collections
   (`ArrayList`, `HashMap`, `Iterator`), `Integer/Boolean/Long`, `Object`,
   `String`, `Math`, plus Android UI classes (`View`, `Context`, `Parcel`,
   `TypedArray`, `Log`, `Rect`, `Bundle`, `Intent`, `JSONObject`).
