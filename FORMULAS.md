# Formula rulebook

The behavior contract for formula functions: accepted values, conversion,
result shape, and errors. Read this before designing, implementing, or testing
a formula function.

The engine's value model, references, execution, and byte protocol are
governed by [SPEC.md](engine/SPEC.md). This rulebook specifies what
functions do with those values.

## F1 Transforms operate one level deep

Transforms apply their scalar operation to the immediate elements of an
accepted List or Array. They do not support nested container values.

- A flat List has scalar or Error items. An Array has scalar or Error elements;
  its rows and columns are dimensions, not additional nesting levels.
- A container-valued item or element is unsupported: a List, Array, Object,
  or Table inside the input List or Array. A Transform does not descend into
  it or flatten it automatically.
- For accepted inputs, preserve the outer container kind and shape: a List
  stays a List; an Array keeps its rows and columns, including a 1 x 1 Array.
  Each function specifies its scalar conversion rules separately.
- Nested function calls are allowed. Applying a Transform to another
  Transform's flat result does not create nested values.

`NOT` is a Transform. These examples describe values, not formula-literal
syntax:

| Input                                              | Result or rule                                                        |
| -------------------------------------------------- | --------------------------------------------------------------------- |
| `NOT(TRUE)`                                        | `FALSE`                                                               |
| `NOT` of a List containing `TRUE`, `FALSE`, `0`    | List containing `FALSE`, `TRUE`, `#VALUE!`                            |
| `NOT` of a 2 x 2 Array of booleans                 | 2 x 2 Array with each boolean inverted                                |
| `NOT` of a List containing `TRUE` and another List | List containing `FALSE` and `#VALUE!`; no recursive conversion        |
| `NOT` of an Array containing an Object             | `#VALUE!` at that element; other elements transform normally          |
| `NOT(NOT(...))` over a flat boolean List           | Both calls operate on flat values; the original booleans are restored |

This is a function restriction. The document may still store nested values
under SPEC.md R22 and R23. This rule does not decide how functions in other
classes, such as aggregations or explicit traversal functions, handle nesting.

## F2 Nested items produce errors at their own positions

A nested container produces `#VALUE!` at its item or element position. Other
items continue transforming normally. Preserve the outer List's length or
Array's dimensions and keep each item's position.

For example, a List containing `TRUE`, a nested List, and `FALSE` becomes a List
containing `FALSE`, `#VALUE!`, and `TRUE`. Even an empty nested container is
unsupported; the Transform does not inspect or descend into it.

An error is a result value, not a request to abort recalculation. When passing
an existing error through, preserve it and its source. A function may explicitly
inspect or handle an error instead, as `ERROR.TYPE` does below.

Use an error by default rather than silently substituting TRUE, FALSE, or
Empty. A person may explicitly choose a fallback through an error-handling
function once that function's behavior is specified and implemented.
## F3 Iterable inputs preserve the size of item-by-item results

Lists and Arrays are iterable values. Grids, Objects and whole Tables are
non-iterable values: functions do not automatically traverse their contents.
Select a Table column or range explicitly before processing its items.

`IF` given an iterable condition returns the same size as that condition,
consistent with R145 (R173 lets IF and CHOOSE grow with their selected
answers; see IF): a List of the same length, or an Array with the same
rows and columns. Functions with the same item-by-item role should follow
this rule. Existing one-level and nested-item rules F1/F2 still apply.

This classification does not itself decide whether a function accepts a
whole non-iterable value as an argument or which error it returns otherwise.
Whole Objects, Tables and Grids used as Boolean conditions give `#VALUE!`
under R164; their contents are not inspected. `IFERROR` and `IFNA` have no
growth exception: they preserve the original iterable's kind and
size, consistently with IF, IFS and SWITCH (R163). Functions that reduce
items to one result, such as AND and OR, have their own result contracts.
## F4 Function support respects strong typing

Do not implement functions whose behavior goes against Grid's strong typing.
An Excel function name or capture does not authorize implicit conversion in
Grid. Numeric calculations must not silently treat Text or Boolean as Number.
Existing Empty rules and explicitly approved function contracts still apply;
this rule does not change N's behavior.

Do not reject every function that accepts several types or returns a different type. Counting, inspecting and extracting values can have useful typed contracts without converting inputs for arithmetic. If a candidate has other usefulness, explain concrete examples, the behavior that conflicts with strong typing, and a typed alternative or deliberately requested conversion.

Explicit conversion is compatible with strong typing. Numeric-Text parsing is approved in principle; new parsers' accepted inputs, separators and failures still need a contract. Typed counting, inspection and extraction remain useful. The seven A variants remain excluded.

Examples and their scope:

| Candidate or use case | Useful behavior and status |
| --- | --- |
| AVERAGEA over Boolean checkboxes | A completion rate is useful. Prefer an explicit expression such as `AVERAGE(N([TRUE,FALSE,TRUE]))`, which would give 2/3 once AVERAGE is implemented. N is already approved; AVERAGEA remains excluded. Text is not a checkbox value; N maps Text to zero rather than parsing it. |
| VALUE / NUMBERVALUE | Parsing imported numeric Text is approved in principle: a future explicitly requested conversion of `"12.50"` could produce Number 12.5 before arithmetic. Its parsing still needs accepted syntax, separator and failure contracts; Excel's full conversion behavior is not approved. |
| COUNT / COUNTA / COUNTBLANK | Counting values by their kinds or presence does not turn their contents into Numbers for arithmetic. Keep these with the statistics functions; their detailed blank/error contracts still need specification. |
| YEAR over a Date | Extracting the year as a Number is a useful typed operation, distinct from exposing a Date's stored numeric representation. The date functions have their own contract. |
## NOT

`NOT(value)` follows SPEC.md R136: invert a Boolean, treat Empty as FALSE
(and return TRUE), and propagate an existing Error with its metadata. Numbers,
all Text (including logical-looking Text), temporal values and whole Objects,
Tables or Grids return `#VALUE!`. Scalar conditions use the engine shared
condition reader; no parsing or numeric truthiness occurs.

Lists and Arrays transform one level under F1/F2, retaining shape and positions.
Nested containers produce per-item `#VALUE!`; valid neighbors still transform.
Only an outermost `SPILL` places results into neighboring cells (R84).

Excel accepts numeric truthiness and logical Text. The three saved captures
`not-number`, `not-zero` and `not-logical-text` retain Excel results and record
Grid-specific `#VALUE!` expectations under R136. No Excel captures are replaced.

## TRUE

`TRUE()` takes no arguments and returns the scalar Boolean TRUE. Function names
are case-insensitive under SPEC.md R87. Calls compose with other functions,
so `NOT(TRUE())` returns FALSE. The saved Excel case is `true-constant`.

Argument-count validation follows SPEC.md R55 and the registered function
shape: an argument supplied to `TRUE` is an invalid formula.

## FALSE

`FALSE()` takes no arguments and returns the scalar Boolean FALSE. Function
names are case-insensitive under SPEC.md R87. Calls compose with other
functions, so `NOT(FALSE())` returns TRUE. The saved Excel case is
`false-constant`.

Argument-count validation follows SPEC.md R55 and the registered function
shape: an argument supplied to `FALSE` is an invalid formula.

## ERROR.TYPE

`ERROR.TYPE(value)` inspects an error and returns its public numeric code. It
does not propagate that input error or change the source value. Codes are
explicit mappings, independent of enum order or byte protocol tags.

| Error     | Code |
| --------- | ---: |
| `#NULL!`  |    1 |
| `#DIV/0!` |    2 |
| `#VALUE!` |    3 |
| `#REF!`   |    4 |
| `#NAME?`  |    5 |
| `#NUM!`   |    6 |
| `#N/A`    |    7 |
| `#SPILL!` |    9 |
| `#CALC!`  |   14 |
| `#CYCLE!` |  101 |

Shared errors use Excel's codes; 8 belongs to Excel's `#GETTING_DATA`, which is not currently an engine error kind. Codes 1–7 follow [Microsoft's ERROR.TYPE documentation](https://support.microsoft.com/en-us/excel/functions/error-type-function). The saved COM cases verify 9 using a blocked `SEQUENCE` spill and 14 using an empty `FILTER` result; their `engineFormula` inspects the equivalent error literal because those producer functions remain stubs.

Every non-error scalar returns `#N/A`, including Empty, empty text, text that
looks like an error, booleans, numbers and temporal literals. No conversion is
performed. A whole Object, Table or Grid also returns `#N/A`; its contents are
not inspected.

`ERROR.TYPE` is a Transform for a List or Array: apply inspection to its
immediate scalar/Error items and preserve its shape, including empty and
singleton containers. Nested containers produce `#VALUE!` at their own
positions under F1/F2. These generated errors can themselves be inspected by
an outer `ERROR.TYPE` call.

A formula outside a dependency cycle can inspect the cycle's `#CYCLE!` value
and receive 101. A formula inside the cycle is still part of that cycle;
`ERROR.TYPE` does not break dependency loops. Result placement follows R84,
with no automatic spill. Argument-count validation uses R55 and the existing
one-argument shape.

## ISBLANK

`ISBLANK(value)` returns TRUE only for Empty. It performs no conversion:
zero, FALSE, text (including `""` and spaces), and temporal literals all return
FALSE. A formula returning empty text is not blank; a formula returning an
actual Empty value is blank. Errors also return FALSE, leaving the source
error unchanged rather than propagating it.

For example, if A1 is `=A2` and A2 is Empty, Grid keeps the formula result as
Empty and `ISBLANK(A1)` returns TRUE. Excel stores zero for that formula result
and returns FALSE. The saved `isblank-formula-empty-reference` capture records
this intentional difference; its Excel result is retained.

A whole Object, Table or Grid is a present value and returns FALSE, even when
it has no contents. A List or Array transforms one level under F1/F2: immediate
Empty items return TRUE, other scalar/Error items return FALSE, and nested
containers produce `#VALUE!` at their own positions. Keep the outer kind and
shape, including zero-length Lists and empty or singleton Arrays.

The function tests the evaluated value, not whether the source slot contains
a formula. A formula outside a dependency cycle sees its `#CYCLE!` value and
returns FALSE; a formula inside the cycle remains part of that cycle. Result
placement follows R84, with no automatic spill. Argument-count validation uses
R55 and the existing one-argument shape.

## ISERR

`ISERR(value)` returns TRUE for an Error other than `#N/A`, including
`#SPILL!`, `#CALC!` and Grid's `#CYCLE!`. `#N/A` and all non-error scalar values
return FALSE. It performs no conversion: text such as `"#DIV/0!"` is not an
Error. Empty and temporal literals also return FALSE. The source error remains
unchanged; inspection does not propagate it.

A whole Object, Table or Grid is a non-error value and returns FALSE, even
when its contents include an error. The function does not search its contents.

Preserve outer kind and shape, including empty containers and singleton Arrays. Nested List, Array, Object or Table items produce `#VALUE!` at their positions; neighboring scalar/Error items still transform normally.

`ISERR(A1#)` inspects the actual spill's contents, keeping its shape. If A1
does not spill, `A1#` is `#REF!`, so the result is TRUE. A contained List/Array
is inspected directly with `ISERR(A1)`. Returning the result does not spill
automatically: use an outermost `SPILL` under R84 to place it over cells.
The Excel spill-reference capture uses `ISERR(A1)` as its `engineFormula`
because its input Array spills automatically in Excel and stays contained in
Grid; native tests also exercise an actual explicit spill and its `A1#` read.

An outside formula can inspect a dependency cycle's error and return TRUE;
`ISERR` does not break a cycle it belongs to. Argument-count validation follows
R55 and the existing one-argument shape.

## ISERROR

`ISERROR(value)` returns TRUE for every Error, including `#N/A`, `#SPILL!`,
`#CALC!` and Grid's `#CYCLE!`. All non-error scalar values return FALSE,
including Empty, empty/error-looking text, and temporal literals. A whole
Object, Table or Grid returns FALSE; its contents are not searched. Inspection
leaves the source error unchanged.

Lists and Arrays transform one level under F1/F2, preserving outer kind and
shape. Nested containers produce per-item `#VALUE!`; immediate scalar/Error
neighbors still transform normally. Empty and singleton containers keep their
shape. `ISERROR(A1#)` inspects a real spill; a missing spill gives `#REF!`,
which is recognized as an error. Return placement follows R84: only an
outermost `SPILL` spreads a result over neighboring cells.

Real Excel COM probes were run before implementation. Multi-cell spill
references retain their shape. A valid one-cell spill reference is consumed
as a scalar in Excel, while Grid preserves its 1 x 1 Array under F1. The
`iserror-spill-singleton-number` and `iserror-spill-singleton-na` captures keep
Excel's scalar result plus a documented Grid Array expectation. An Array
literal such as `ISERROR({#N/A})` remains an Array in both engines.

As with `ISERR`, spill-reference captures use `engineFormula` to inspect the
same Array contained in A1; native cases separately use a real explicit
`SPILL` and `A1#`, including a singleton and a blocked spill. A cycle can be
inspected from outside but is not broken by the function. Argument-count
validation follows R55 and the existing one-argument shape.

## ISEVEN

`ISEVEN(value)` checks a Number's integer part and returns a Boolean. Positive
and negative values use the same parity: 2.9 and -2.9 return TRUE; 3.9 and
-3.9 return FALSE. Empty counts as zero and returns TRUE. Boolean values,
all Text (including numeric, currency, percent and date-looking text),
temporal literals, and whole Objects, Tables or Grids return `#VALUE!`.
An existing Error passes through with its origin and related addresses.

Numeric edge behavior follows the Excel COM probes taken before implementation.
Excel treats values very close below an integer differently from ordinary
truncation: 1.99999999995 returns TRUE, while 1.9999999998 returns FALSE.
The compatibility calculation `trunc(abs(number) + 1e-10) modulo 2` matches
the saved positive/negative cutoff probes at magnitudes 1 through 1,000,000.
This is an empirical model of the tested Excel build, not a Microsoft-specified
algorithm. Keep floating-point arithmetic throughout so large finite Numbers
do not overflow or saturate an integer conversion. Beyond the exact-integer
range, parity is that of the Number actually stored, not digits lost earlier.

Lists and Arrays transform one level under F1/F2, preserving kind, shape and
positions, including empty and singleton containers. Nested containers and
invalid scalar types produce per-item `#VALUE!`; valid neighbors still
transform. Results remain contained unless an outermost `SPILL` places them.
Argument-count validation follows R55 and the existing one-argument shape.

The saved Excel captures retain these intentional differences:

- Excel parses numeric Text, including some currency, percent, date/time and
  exponent forms. Grid rejects Text without parsing, whether passed literally,
  referenced, computed by a formula, or held inside an Array.
- Excel returns scalar `#VALUE!` for multi-cell range and spill references to
  ISEVEN, while array literals and computed arrays transform. Grid consistently
  transforms List/Array values, including ranges and spill references.
- Excel scalarizes one-cell spill references; Grid preserves their 1 x 1 Array.

Spill-reference captures inspect the same Array contained in A1 through an
`engineFormula` under R84. Native tests separately exercise explicit spills,
blocked/missing spills, Grid-only types, nested containers, formula-valued
items, recalculation, and propagation of `#CYCLE!` from outside a dependency
cycle. This function does not break cycles it belongs to.

Operator conversion now follows SPEC.md R136: Text and Booleans do not turn into Numbers during arithmetic. Empty retains its zero behavior.

## ISLOGICAL

`ISLOGICAL(value)` returns TRUE for either Boolean TRUE or Boolean FALSE.
All other scalar values, including Empty, Numbers, Text, temporal literals
and Errors, return FALSE without conversion. Whole Objects, Tables and Grids
also return FALSE; the function does not search inside them. Text such as
`"TRUE"` is not a Boolean. The source value and any error metadata are unchanged.

Lists and Arrays transform one level under F1/F2, preserving kind, dimensions
and positions, including empty and singleton containers. Nested containers
produce per-item `#VALUE!`; immediate scalar/Error neighbors still transform.
Only an outermost `SPILL` places the result into neighboring cells under R84.
Argument-count validation follows R55 and the existing one-argument shape.

Real Excel COM probes ran before implementation. Mixed ranges and spills
transform item by item: TRUE, FALSE, 1, `"TRUE"` and `#N/A` become TRUE, TRUE,
FALSE, FALSE and FALSE. A missing or blocked spill is an Error and returns
FALSE. Excel scalarizes one-cell spill references; Grid preserves their 1 x 1
Array under F1. Singleton array literals remain Arrays in both engines.
Four saved captures retain Excel's scalar result plus the Grid Array expectation.

Spill-reference captures use `engineFormula` to inspect the same Array contained
in A1; native cases separately use real explicit spills and `A1#`. A cycle
is classified as FALSE from outside the cycle, without breaking the cycle.

## ISNA

`ISNA(value)` returns TRUE only for the `#N/A` Error. Other Errors, including
`#SPILL!`, `#CALC!` and Grid's `#CYCLE!`, return FALSE. All non-error scalar
values return FALSE, including Empty, Booleans, Numbers, Text and temporal
literals. No conversion is performed: text `"#N/A"` and numbers such as 7
or 2042 are not Errors. A whole Object, Table or Grid also returns FALSE,
even when its contents include `#N/A`; the function does not search inside it.
Inspection leaves the source value and its error metadata unchanged.

Lists and Arrays transform one level under F1/F2, preserving kind, dimensions
and item positions, including empty and singleton containers. Nested containers
produce per-item `#VALUE!`; immediate scalar/Error neighbors still transform
normally. Results stay contained unless an outermost `SPILL` places them
into neighboring cells under R84. Argument-count validation follows R55 and
the existing one-argument shape.

Real Excel COM probes ran before implementation, including all classic errors,
error-looking Text, numeric error codes, mixed ranges, row/column/matrix
spills, singleton references and blocked/empty-result producers. Excel
scalarizes singleton spill references; Grid preserves their 1 x 1 Array.
The three saved singleton captures retain both expectations. Singleton array
literals remain Arrays in both engines.

A fourth saved difference follows the existing reference rule R84. With
A1 holding the scalar formula `=#N/A`, Excel's `ISNA(A1#)` returns TRUE.
Grid requires an explicit spill: `A1#` reads `#REF!`, so `ISNA(A1#)` returns
FALSE, while `ISNA(A1)` returns TRUE. A blocked Grid spill also makes `A1#`
read `#REF!`; its anchor reads `#SPILL!`. Both yield FALSE. This is reference
evaluation before ISNA runs, not a function-specific conversion or exception.

Other spill-reference captures inspect the equivalent contained Array through
`engineFormula`; native tests separately exercise real explicit spills, blocked
and missing spills, and edits between those states. A formula outside a
dependency cycle classifies `#CYCLE!` as FALSE; ISNA does not break a cycle
it belongs to.

## ISNONTEXT

`ISNONTEXT(value)` returns FALSE for Text and TRUE for other scalar values.
Empty Text, spaces, invisible Unicode text, numeric text and error-looking
text are all Text. Empty, Numbers, Booleans, temporal literals and all Errors
return TRUE, including `#N/A`, `#SPILL!`, `#CALC!` and Grid's `#CYCLE!`.
There is no conversion. Inspection leaves the source value and error metadata
unchanged. Whole Objects, Tables and Grids return TRUE even if they contain
Text; their contents are not searched.

Empty and empty Text are distinct: `ISNONTEXT(A1)` is TRUE when A1 is Empty,
while `ISNONTEXT("")` is FALSE. Stored empty Text and a formula returning
empty Text also return FALSE. A formula returning an actual Empty value
returns TRUE; Excel's zero for an empty-cell formula reference is also nontext.

Lists and Arrays transform one level under F1/F2, preserving outer kind,
dimensions and positions, including empty and singleton containers. Nested
containers produce per-item `#VALUE!`; immediate scalar/Error neighbors still
transform normally. Results stay contained unless an outermost `SPILL` places
them under R84. Argument-count validation follows R55 and the existing shape.

Real Excel COM probes ran before implementation, including empty versus
empty Text, stored and computed Text, invisible characters, errors, ranges,
mixed row/column/matrix spills and singleton references. Four saved singleton
spill captures retain Excel's scalar result and Grid's 1 x 1 Array expectation.
Singleton array literals remain Arrays in both engines.

Two more saved differences follow the existing R84 reference rule. With
A1 holding `="word"` or `=""`, Excel reads Text through `A1#` and returns
FALSE. Grid requires an explicit spill: `A1#` reads `#REF!`, so ISNONTEXT
returns TRUE. A direct `ISNONTEXT(A1)` returns FALSE in both engines. A blocked
Grid spill's anchor reads `#SPILL!` and its `A1#` reads `#REF!`; both are nontext.
These differences arise before ISNONTEXT runs and do not change its scalar rule.

Other spill captures inspect the equivalent contained Array through
`engineFormula`; native tests separately exercise real explicit spills,
blocked/missing spills, and edits between those states. Outside a dependency
cycle, ISNONTEXT classifies `#CYCLE!` as TRUE without breaking the cycle.

## ISNUMBER

`ISNUMBER(value)` returns TRUE only for a Number. Text, including numeric,
currency or exponent-looking Text, Booleans, Empty and all Errors return
FALSE without conversion. Dates, times, datetimes and durations are distinct
types and return FALSE. Whole Objects, Tables and Grids return FALSE without
searching their contents. Inspection preserves the source and error metadata.

Lists and Arrays transform one level under F1/F2. Preserve kind, dimensions
and positions, including empty and singleton containers; nested containers
produce per-item `#VALUE!`. Results stay contained unless an outermost `SPILL`
places them (R84). Argument-count validation follows R55 and the existing shape.

Excel COM probes ran before implementation. The 49 saved cases include mixed
ranges and spills, stored and computed Text, errors and singleton Arrays.
Five intentional differences retain Excel's captures: three singleton spill
references scalarize in Excel, a formula referencing Empty becomes numeric zero
in Excel, and a scalar numeric formula is readable through Excel's `A1#` while
Grid requires an explicit spill under R84. Native tests exercise actual
Grid spills, missing/blocked spills, temporal types, nested containers,
formula-valued items, edits and inspection of a cycle from outside the cycle.

## ISODD

`ISODD(value)` recognizes odd integer parts of Numbers. Positive and negative
values use the same parity: 3.9 and -3.9 return TRUE, 2.9 and -2.9 return FALSE.
Empty counts as zero and returns FALSE. Text, Booleans, temporal values and
whole Objects, Tables and Grids return `#VALUE!`. Existing Errors pass through
with their origin and related addresses.

The 202 Excel COM captures were taken before implementation. The 120 stored
numeric probes confirm the same empirical near-integer adjustment as ISEVEN:
`trunc(abs(number) + 1e-10) modulo 2 != 0`. Keep floating-point arithmetic
without integer casts, including for very large finite Numbers.

Lists and Arrays transform one level under F1/F2, preserving kind, dimensions
and item positions. Nested containers and invalid scalar types produce per-item
`#VALUE!`; valid neighbors still transform. Only an outermost `SPILL` places
results into neighboring cells (R84). Argument counts follow R55 and the
registered one-argument shape.

The saved captures retain Excel's Text parsing and rejection of multi-cell
range/spill references as documented differences, plus its scalarization of
singleton spill references. Grid rejects Text and consistently transforms
List/Array values. Native tests cover Grid-only values, actual spills,
formula-valued items, errors and recalculation, including external cycle reads.

## ISTEXT

`ISTEXT(value)` returns TRUE only for Text, including empty Text, spaces,
invisible characters, numeric-looking Text and error-looking Text. Empty,
Numbers, Booleans, temporal values and all Errors return FALSE. Whole Objects,
Tables and Grids return FALSE without searching their contents. There is no
conversion; the source value and any error metadata remain unchanged.

Lists and Arrays transform one level under F1/F2, preserving kind, dimensions
and positions, including empty and singleton containers. Nested containers
produce per-item `#VALUE!`; immediate scalar/Error neighbors still transform.
Only an outermost `SPILL` places results into neighboring cells (R84).
Argument counts follow R55 and the registered one-argument shape.

The 61 Excel COM captures ran before implementation. Six documented differences
retain both expectations: four singleton spill shapes and two scalar Text
formulas read through `A1#`. Excel reads those formulas as Text; Grid requires
an explicit spill, reads `#REF!`, and ISTEXT returns FALSE under R84.
Stored empty Text and a formula returning empty Text are Text in both engines;
a formula returning an actual Empty value is not Text in Grid. Excel's numeric
zero for an empty-reference formula is also not Text. Native tests cover
Grid-only types, nested values, formula items, real spills, edits and cycles.

## NA

`NA()` takes no arguments and returns the scalar `#N/A` Error (R89). Its
origin is the slot in which the call runs. Other formulas preserve that
origin when propagating the error. `ISNA(NA())` returns TRUE and
`ERROR.TYPE(NA())` returns 7. Argument counts follow the zero-argument
shape under R55. The saved Excel case is `na-value`.

## IF

`IF(test, if_true, if_false)` uses R136 conditions. TRUE selects the first
branch, FALSE or Empty selects the second, and an Error passes through with
its source. Numbers, Text, temporal values and whole Objects, Tables and
Grids used as conditions give `#VALUE!`.

A scalar condition evaluates only the selected expression and returns its
value whole, including Empty, a List, an Array, an Object or a Table. A
selected whole Grid answers `grid_not_allowed` under R21. A branch position
left empty by commas evaluates to Empty (R55). A branch absent from the
end of the call defaults to its Boolean, so `IF(FALSE,7)` returns FALSE and
Grid's one-argument `IF(TRUE)` returns TRUE.

A List or Array condition selects at its immediate positions. Evaluate each
branch at most once, and only if a condition item selects it. If no item
selects a branch, its expression and dimensions are unused. In contrast,
Excel can use the width of an unused branch to expand an array result.
R173 (replacing R145's and R163's size for IF) lets the result grow as
Excel's does, but only from selected branches: answers line up with the
condition as maths lines up items. A side of one row or one column
repeats across the other, and past the end of a shorter side an item is
`#N/A`. `IF({TRUE;FALSE},{1,2},{3,4})` gives `{1,2;3,4}`. Lists and scalars
alone give a List; anything with an Array gives an Array, so a List condition
with an Array answer gives an Array. Nested conditions or selected nested
items give `#VALUE!` at their own positions under F1/F2.

Only an outermost `SPILL` places the result into neighboring cells (R84). Both branch expressions still contribute dependencies under R80. An edit to an inactive branch can schedule IF for recalculation, and an inactive reference can form a cycle.

## IFS

`IFS(test1, result1, test2, result2,...)` requires complete pairs. An
unpaired condition gives `#VALUE!`. An explicitly empty argument is Empty.
Conditions follow IF's R136 rules. Read them in order and return the result
for the first TRUE. A reached condition error passes through with its source.
If no condition matches, return `#N/A`. A final TRUE supplies a default.

For scalar conditions, return the selected value whole, including Empty and
Grid's other value types subject to R21. Once an evaluated condition is a
List or Array, select separately at its immediate positions. A later condition
is read only while positions remain unresolved, and its result is read only
if it matches at least one of those positions. Each needed expression is
evaluated once. The first reached iterable condition fixes the result's
kind and dimensions under R163; later conditions and results cannot grow
or promote it. Singleton axes repeat within that shape. Positions outside a shorter condition or selected
result give `#N/A`. A selected nested item gives `#VALUE!` under F2. The
result stays a List when the first iterable condition is a List.

Excel can use an unused branch's dimensions when forming an array. Grid
uses only evaluated arguments. Only an outermost `SPILL` places the result
in neighboring cells (R84). All references still count for dependencies under
R80.

## SWITCH

`SWITCH(expression, case1, result1, case2, result2,..., default)` checks
cases in order and returns the first matching result. A final argument
without a paired result is the optional default. With no match and no
default, return `#N/A`. An explicitly empty argument is Empty (R55).

Match with Grid's `=` rules (R136, R87). Text compares without case and
wildcards are literal. Number, Text, Boolean and temporal kinds stay distinct.
Empty compares as the other kind's zero value, which allows it to match
`FALSE` or empty Text as well as zero. Excel SWITCH matches an empty cell
with zero and distinguishes it from FALSE and empty Text. Expression and
reached case errors pass through with their source. Whole Objects, Tables
and Grids used for matching give `#VALUE!`.

For a scalar match, return the result whole subject to R21. A List or Array
expression or reached case selects at its immediate positions using 
alignment. The expression fixes the result shape when iterable; otherwise
the first reached iterable case fixes it. Later cases, results and defaults
cannot grow or promote that shape (R163). Stop when every position is resolved.
Evaluate each case, result and default only if needed.
Singleton axes repeat, missing positions give `#N/A`, and nested items at
matched positions give `#VALUE!` under F2. The output keeps the original
iterable's kind. Only an outermost `SPILL` places the result over
neighboring cells (R84). References still count for dependencies under R80.

## AND

`AND(condition1, condition2,...)` returns one Boolean. It returns TRUE
when every condition is TRUE and FALSE when at least one is FALSE. It uses
the strict R136 rules for scalar arguments and the immediate items of Lists
and Arrays. Empty counts as FALSE, including omitted arguments and blank
positions. Number, Text and temporal values give `#VALUE!`. Whole Objects,
Tables, Grids and nested containers also give `#VALUE!`. An empty List or
Array contributes zero conditions. If no conditions are present, return
`#VALUE!`.

Evaluate arguments eagerly. A FALSE never hides a condition error. Return the
first condition error in argument order and then in row order within an
Array or item order within a List. Preserve the source of an existing error.
Excel also returns the error in `AND(FALSE,1/0)`. Excel accepts certain
numbers and text as conditions and skips blanks in references. Grid follows
R136 in all these cases.

## OR

`OR(condition1, condition2,...)` returns one Boolean. It returns TRUE
when any condition is TRUE and FALSE when all conditions are FALSE. Apply
the same strict R136 condition, Empty, and collection rules as AND.

Evaluate arguments eagerly and return the first condition error in argument
order and then in row or item order. Preserve the source of an existing
error. Excel and Grid both return `#DIV/0!` for `OR(TRUE,1/0)`. Excel also
accepts certain numbers and text as conditions and skips blanks in
references. Grid follows R136 in these cases.

## IFERROR and IFNA

`IFERROR(value, fallback)` replaces every Error kind. `IFNA(value, fallback)`
replaces only `#N/A`. An unhandled value or selected fallback keeps its type
and any error metadata. Empty stays Empty, including an omitted argument
(R55). Both functions take exactly two argument positions. A whole Object,
Table or temporal value passes through without conversion. A selected whole
Grid answers `grid_not_allowed` under R21.

For a single value, evaluate the fallback only when the first argument is an
error the function handles. Return the selected fallback whole. For a List
or Array, preserve the input kind and dimensions (R163, replacing
). Read the fallback only if an immediate item has an error the function
handles; a clean collection never needs the fallback.

Use item-by-item alignment for the two inputs. A List is one column and a single
value repeats across the collection. A fallback axis of length one repeats
within the input shape. A missing position beyond a shorter axis reads as `#N/A`.
Keep each good input item and take the aligned fallback where an error is
handled. A missing fallback produces `#N/A` at the call's slot. The result
keeps the first argument's List or Array kind even when the fallback has
the other kind. Extra fallback positions are unused.

Inspect only immediate items. A selected nested container produces
`#VALUE!` at its position under F2. An unsupported input item produces the
same error and the current call does not replace it. Only an outermost
`SPILL` places the result into neighboring cells (R84).

The handlers catch formula Error values. Engine command failures are separate.
Both arguments still count as dependencies under R80. IFERROR can handle a
cycle's error from outside it, and R83 still governs any cycle containing the
handler itself.

The Excel captures retain differences for Empty and for singleton, missing
or blocked spill references under the existing Grid spill rules. Native
tests exercise actual explicit spills and Grid-only types.

## XOR

`XOR` uses the same strict, eager, one-level condition reduction as AND and
OR. It returns TRUE for an odd number of TRUE conditions. Empty contributes
FALSE. Numbers and Text are not converted (R136); the first condition error
wins, and errors retain their source. An empty collection supplies no
conditions and gives `#VALUE!`, as AND and OR do.

## ISREF and ISFORMULA

Both functions use R148 inspection without reading a stored target's value.
`ISREF` returns one Boolean for the whole argument. Existing cells and ranges,
properties, blocks, Names, List items, Array elements and Table positions count
as references, including Empty and errors. Deleted or missing targets do not.
Values and calculations are not references. R209 now preserves
reference results from INDEX, TRIMRANGE, scalar IF, LET and LAMBDA until their
consumer decides whether to inspect or read them.

`ISFORMULA` returns one Boolean saying whether the stored slot holds a formula;
for a range it checks the first slot, as R148 specifies. A formula that returns
an error still counts. A missing authored target gives `#REF!`. A non-reference
value gives `#VALUE!`; an error supplied as a value passes through unchanged.
The result is scalar, unlike the array results in the saved Excel captures.
Excel rejects literal Number, Boolean, Text and Array arguments to ISFORMULA
at entry time; Grid's generic function shapes accept them and report an error.

Neither inspection alone makes a self-cycle. Actual value reads still follow
R83. Stored edits and undo continue to invalidate the inspection metadata.

## N

`N(value)` preserves Numbers, converts TRUE/FALSE to 1/0 and Empty or Text
to 0, and passes existing errors through with their metadata. Date, Time,
DateTime and Duration give `#VALUE!`, without exposing their numeric storage. Whole Objects, Tables and Grids also give `#VALUE!`. Lists and Arrays
transform one level under F1/F2, preserving shape and rejecting nested
containers at their own positions. Only an outermost SPILL requests placement
in neighboring cells.

## TYPE

`TYPE(value)` returns one Number identifying the whole evaluated value.
It does not transform or search collection contents. Public codes are separate
from internal storage tags: Number and Empty 1, Text 2, Boolean 4, Error 16,
Array 64, Date 101, Time 102, DateTime 103, Duration 104, List 105, Object 106,
Table 107 and Grid 108. Errors are classified as 16 rather than propagated.

## Result placement

Returning a List or Array and displaying it over neighboring cells are
separate operations. Follow SPEC.md R84: the complete value stays in the
formula's slot; only an outermost `SPILL(...)` in a Grid cell requests a spill.
Transform functions do not spill automatically.

## Excel evidence and Grid rules

Use Excel's answers to verify behavior shared with Excel. Grid's value types and approved function rules
determine which comparisons apply. Record intentional differences explicitly;
an Excel mismatch alone does not authorize changing Grid semantics.

Add Grid-native cases for values Excel cannot represent. Transform coverage
includes flat containers, scalar conversion, blanks versus empty text, errors,
container shape, and rejection of nested values. A passing scalar capture
suite does not establish behavior for every Grid value kind.

## Error explanations

Keep error kinds and diagnostic details as machine data; the app writes
the explanation the person reads. Preserve the details and source when passing
an existing error through a function.

## Open questions

The following are not settled by F1 and F2:

- The structured diagnostic reason and context for an unsupported nested value
  once the engine diagnostic API is available. The error kind is `#VALUE!`.
- Each function's acceptance and conversion of date, time, datetime, and
  duration values, and whole Objects or Tables supplied as arguments, except
  for the classifications specified above for `ERROR.TYPE`, `ISBLANK`,
  `ISERR`, `ISERROR`, `ISEVEN`, `ISLOGICAL`, `ISNA`, `ISNONTEXT`, `ISNUMBER`, `ISODD`, `ISTEXT`, `N`, and `TYPE`.
- Shape matching or broadcasting for Transforms taking multiple containers.
- Classification and nesting behavior for other function classes.

## Everyday math

These parameter and collection contracts apply to the everyday math functions. Secondary parameters are not iterable.

| Functions | Iterable parameters | Result |
| --- | --- | --- |
| SUM, PRODUCT, SUMSQ | Each repeated numeric input may be a List, Array or selected range | One Number across every immediate item of every input |
| ABS, SIGN, INT, EVEN, ODD, SQRT, EXP, LN, LOG10 | The number | Scalar, or the original List/Array kind and size under F1/F2 |
| ROUND, ROUNDDOWN, ROUNDUP, TRUNC | The number; precision is scalar | As above |
| MOD, QUOTIENT, POWER, LOG | The first number; divisor, exponent and base are scalar | As above |
| MROUND, CEILING, FLOOR and their MATH/PRECISE/ISO variants | The number; significance and mode are scalar | As above |
| PI | No parameters | One Number |

Numeric inputs are actual Numbers. Empty is zero in scalar math (R86);
Empty items are ignored by the three aggregates. Text, Booleans, temporal
values and whole Objects/Tables/Grids give `#VALUE!`, without conversion.
An aggregate's nested container also gives `#VALUE!`; it is not flattened.
An existing error keeps its source and details. Scalar control parameters
are validated once; a List or Array supplied as a control gives `#VALUE!`.
Valid controls apply unchanged at every position of the first input.

SUM combines all items, including when supplied several Lists. PRODUCT
multiplies all numeric items and SUMSQ adds their squares. Empty-only inputs
give zero for all three, following their saved Excel cases. They do not
combine matching positions. MAP/LAMBDA is the planned general facility for
that operation; this batch introduces no BYITEM, spread or function modes.

Numeric domains, rounding direction, omitted optional settings and argument
counts follow the saved Excel captures where Grid's strict typing and scalar
control rules do not intentionally differ. Decimal places truncate toward
zero. Non-finite numeric results give `#NUM!`; zero divisors give `#DIV/0!`.
Only explicit outermost SPILL requests placement in neighboring cells (R84).

Grid keeps its finite Number arithmetic. MOD has no Excel
quotient cutoff, and tiny nonzero Numbers stay nonzero divisors. A non-finite
intermediate or result still gives `#NUM!`; a genuine zero divisor gives
`#DIV/0!`. The independent Excel captures of these limits remain unchanged,
with separate Grid expectations. This changes no operator or storage code.

## Everyday statistics support scope

Grid excludes AVERAGEA, MAXA, MINA, STDEVA, STDEVPA, VARA and VARPA. Do not
implement their Excel text/Boolean conversion behavior or add redundant
strictly numeric aliases under those names. They have no shape, so a call
shows `#NAME?` (R245). Historical Excel captures do not override this support
decision.

The remaining 18 functions are AVERAGE, COUNT, COUNTA, COUNTBLANK, MAX, MIN,
MEDIAN, LARGE, SMALL, AVEDEV, DEVSQ, GEOMEAN, HARMEAN, TRIMMEAN, STDEV.S,
STDEV.P, VAR.S and VAR.P. This is a support-scope rule, not a complete
behavior contract for those functions. R86 does not authorize the A
variants' conversions (R136, R165).

Numeric statistics follow the strict numeric aggregate contract already used by SUM: combine the immediate Numbers of every data argument, ignore Empty, reject Text, Boolean, temporal and whole non-iterable values and nested containers with `#VALUE!`, and preserve the first existing error's metadata. LARGE, SMALL and TRIMMEAN accept one data input; rank and trimming fraction are scalar numeric controls, consistently with the everyday math functions' scalar-control design. All results are scalar Numbers or errors and do not spill automatically.

The counting functions: COUNT counts actual Numbers only;
COUNTA counts non-Empty scalars, including empty Text, all temporal values and
Errors; COUNTBLANK counts only Empty. Errors are classified as values rather
than propagated by these three functions. Apply the same rules to direct
arguments and immediate items of Lists, Arrays and selected ranges. Whole
Objects, Tables and Grids and nested containers give `#VALUE!`. Blanks inside
the original List/Array/range dimensions count for COUNTBLANK; empty Text does
not. COUNT and COUNTA reduce all supplied inputs; COUNTBLANK takes one input.

Three of them count dates. COUNT counts Dates as it counts Numbers
(`COUNT(Expenses[Date])` is the number of dated rows); times, datetimes and
durations are still counted only by COUNTA. MIN and MAX of Dates answer a
Date, the earliest or the latest. Dates and Numbers together have no least or
most, since they are different kinds (R136): `#VALUE!` with the reason
`mixed_kinds`. Times, datetimes and durations in MIN and MAX are `#VALUE!` as
before, and so is a Date in AVERAGE, SUM and every other function here. The
conditional forms (MINIFS, MAXIFS, COUNTIFS), SUBTOTAL, AGGREGATE and the
database functions are unchanged.

Empty numeric data returns zero for MIN and MAX, `#DIV/0!` for AVERAGE and
population/sample variance or standard deviation, `#N/A` for HARMEAN, and
`#NUM!` for MEDIAN, LARGE, SMALL, AVEDEV, DEVSQ, GEOMEAN and TRIMMEAN, matching
their independent captures. Sample variance/deviation also require two Numbers.
GEOMEAN and HARMEAN require positive Numbers. Population variance/deviation
and AVEDEV/DEVSQ return zero for one Number.

LARGE/SMALL require a rank from 1 through the numeric data count. Preserve
their captured fractional-rank behavior: LARGE rounds the valid rank upward,
SMALL truncates it. TRIMMEAN requires a fraction at least zero and below one;
discard the same integer count from each sorted end, rounding the total count
removed down to an even integer. Existing errors in data precede control
errors under R89. Non-finite numeric results give `#NUM!`.

AVERAGE and TRIMMEAN scale the arithmetic if a temporary sum overflows but
the mean is finite. Dispersion calculations shift and scale deviations to
preserve differences around large offsets and avoid spurious overflow.

COUNTBLANK uses the existing Array value-read limit of 1,048,576 positions
(R90), including a whole Grid column. The other statistics use sparse reads;
this batch adds no range-shape API or larger Array limit.

## Conditional aggregations

Every criterion is scalar; a List or Array criterion gives `#VALUE!`. Data inputs may be Lists, Arrays or selected ranges. Scalars are one position; a List is one column. R167 preserves the kind of a criterion's operand: bare Text "5" is Text, Number 5 is Number, and a Boolean or temporal criterion keeps its own kind. Empty matches only Empty, while empty Text matches only empty Text.

Comparison Text may start with `=`, `<>`, `<`, `<=`, `>` or `>=`. After an
explicit operator, a finite decimal/scientific numeric operand is a Number;
otherwise the operand stays Text. No dates, Booleans, currency or percentages
are parsed from Text. Ordinary Text without an operator stays Text, even if
it looks numeric. Text equality and ordering use R87 case folding. Text
equality supports Excel wildcards (`*`, `?`, `~` escapes); `?` consumes one
UTF-16 code unit, matching the independent captures. Different scalar kinds
are unequal; ordering predicates select only values of their operand's kind.
An empty operand after an operator is empty Text: `"="` tests empty Text and
`"<>"` tests inequality to empty Text, including genuine Empty values.

R168 requires identical rows and columns for all corresponding data
inputs. A List of n items matches an n-by-1 Array; orientations do not
broadcast, pad, truncate or resize. Unlike Excel's SUMIF, writing B1 for a
three-row criteria range gives `#VALUE!`: write B1:B3 explicitly. All read
positions remain within authored dependencies under R80.

Existing errors used as criteria propagate before item matching. A reached
error in criteria data propagates under R89; unsupported nested values give
`#VALUE!`. Numeric value inputs are used only at matching positions. Their
Empty values are ignored; selected non-number values give `#VALUE!`, and
selected errors retain their metadata. Unmatched value positions stay unused.
SUM/MAX/MIN return zero with no selected Numbers; AVERAGE gives `#DIV/0!`.
COUNT counts matching positions, including matching Empty positions.

All eight functions return one scalar Number or error. Corresponding inputs
use the existing bounded value reader (R90: at most 1,048,576 Array positions,
including one whole Grid column); sparse blank positions are handled by their
count, without a loop over every missing cell. No automatic spill, engine
dependency change or new range API is introduced.

## Arrays and explicit placement

SEQUENCE, TAKE, DROP, FILTER and TRANSPOSE work alongside the existing
SPILL and array operators. Only an outermost SPILL in a Grid cell requests
placement (R84); ordinary Array/List results remain contained. Existing blockers,
reading-order priority, Grid edges, empty spills and self-feeding cycles keep
R85/R142 behavior. This batch does not change the graph or spill mechanism.

`SEQUENCE(rows, [columns], [start], [step])` returns an Array, even for one
element, filled across each row before the next. Missing or explicitly omitted
arguments default to 1. Supplied Empty is zero under R86. Every
parameter is a scalar Number; other kinds and iterable controls give `#VALUE!`,
without conversion. Dimensions truncate toward zero: negative dimensions give
`#VALUE!` before truncation, zero dimensions give `#CALC!`. Non-finite generated
positions give `#NUM!` within the Array, preserving its other positions.
Existing Array/Grid size limits apply before generation (R90).

`TAKE(data, rows, [columns])` selects the first positive count or last negative
count of each supplied axis; oversized counts keep the whole axis.
`DROP` removes those positions instead, with zero removing nothing. Counts
truncate toward zero and stay scalar Numbers. Omitted axes stay
unchanged; an explicitly supplied Empty count is zero. TAKE with a supplied zero axis,
or either function with no positions remaining, gives `#CALC!`, matching the
saved Excel domains. No function changes or extends an authored input range.

`TRANSPOSE(data)` exchanges rows and columns., TAKE, DROP and
FILTER preserve Lists as Lists and Arrays as Arrays. A List is one column;
TRANSPOSE turns it into a horizontal Array. Scalar data is a 1-by-1 Array.
Whole Objects, Tables and Grids used as iterable data give `#VALUE!`; select
a Table field/range or an explicit List/Array first. Root data errors pass
through with their metadata. Nested values are allowed at selected positions:
these functions move values whole and never recursively process their contents.
Empty stays Empty; formulas return values without copying presentation records.

`FILTER(data, include, [if_empty])` selects rows using a one-column mask with
the data's row count, or columns using a one-row mask with its column count.
Other mask dimensions give `#VALUE!`; masks do not pad, truncate or broadcast.
A 1-by-1 mask can select the sole row or column of one-dimensional data.
Each mask position follows R136: Boolean as written, Empty FALSE, other
kinds `#VALUE!`, existing errors unchanged. All positions of a valid mask are
checked. Data values at unselected positions are unused; selected errors and
nested values stay in their result positions.

With no selected positions, FILTER returns the optional fallback whole,
including a List/Array or an Empty value; without it the result is `#CALC!`.
The fallback is evaluated only when needed, as the saved captures specify.
R80 still files every authored reference as a dependency. R21 still refuses a
whole Grid returned as the fallback. Existing Array bounds, including 16,384
columns and 1,048,576 total positions, also apply after a shape change.

## Lookup shapes

But also not create anything unintuitive that dowsnt work with our design."

The examples use this Grid. `keys` is A2:A3, `prices` B2:B3, `stock` C2:C3,
`both` B2:C3 and `data` A2:C3. The same values run across in E5:F7: `hkeys`
is E5:F5, `hboth` E6:F7 and `hdata` E5:F7.

|   | A   | B  | C   |
| - | --- | -- | --- |
| 2 | A   | 10 | 100 |
| 3 | B   | 20 | 200 |

### The rules in short

1. **Only the key iterates**. The key, and CHOOSE's index, may be a
   List or Array. Every other parameter is a scalar; a List or Array there
   gives `#VALUE!`.
2. **One key, one answer**. The answer is the matched value. When the
   return range is several columns wide (several rows tall for a search along
   a row), the answer is the matched row (column) as an Array.
3. **The result kind follows the key** (F3). A scalar key gives the
   answer itself, never a 1-by-1 Array. A List key gives a List of answers,
   one per item. An Array key gives an Array of its own dimensions.
4. **Rows stack along a one-column key**. When answers are rows, an
   Array key of one column gives one Array, key rows by return columns, and a
   List key gives a List of Array rows. When answers are columns, an Array key
   of one row puts them side by side. Any other Array key with row or column
   answers gives `#VALUE!` (a 1-by-1 Array key counts as one column and one
   row).
5. **Each key stands alone**. A key that is an error gives that error
   at its position; a missing key gives `#N/A` there, or the fallback,
   used whole. Neither fails the other keys. An empty key List gives an empty
   List; an Array key without positions gives an Array of the same dimensions.
6. **Shapes are checked, never guessed**. The searched range is one row
   or one column, and the return range has the same length along the search
   axis. Anything else gives `#VALUE!`; nothing is padded or cut.
7. **CHOOSE is IF with N branches**. Only branches some index item
   chooses are evaluated. A List or Array index goes item by item, and
   collection branches line up with it as maths lines up items (R86): a
   side of one row or one column repeats across the other, and past the end
   of a shorter side an item is `#N/A`. Lists and scalars alone give a List;
   anything with an Array gives an Array. IF does the same.

### Parameters

| Function | Key or index (may iterate) | Other parameters (scalar only) | One answer |
| --- | --- | --- | --- |
| `XLOOKUP(key, lookup, return, [if_not_found], [match_mode], [search_mode])` | `key` | `lookup` is one line; `return` has its length along the search axis; `if_not_found` is any value, used whole; `match_mode` 0 exact, -1 exact or smaller, 1 exact or larger, 2 wildcard; `search_mode` 1 forward, -1 reverse, 2 sorted ascending, -2 sorted descending | the matched value, or row (column) of `return` |
| `XMATCH(key, lookup, [match_mode], [search_mode])` | `key` | as XLOOKUP | the position, a Number from 1 |
| `MATCH(key, lookup, [match_type])` | `key` | `lookup` is one line; `match_type` 1 (default) exact or smaller over ascending data, 0 exact with wildcards, -1 exact or larger over descending data | the position, a Number from 1 |
| `VLOOKUP(key, data, column, [range_lookup])` | `key` | `column` a Number from 1, truncated; below 1 `#VALUE!`, past `data`'s columns `#REF!`; `range_lookup` TRUE sorted (the default) or FALSE exact with wildcards; a Number gives `#VALUE!`  | the value in `column` at the matched row |
| `HLOOKUP(key, data, row, [range_lookup])` | `key` | as VLOOKUP, across: searches `data`'s first row | the value in `row` at the matched column |
| `LOOKUP(key, lookup, [result])` | `key` | `lookup` and `result` are each one line of the same length (they may run different ways, as in Excel); sorted, exact or smaller | the value of `result` (or `lookup`) at the match |
| `LOOKUP(key, array)` | `key` | searches the first row when `array` is wider than tall, else the first column | the value in the last row (column) at the match |
| `CHOOSE(index, value1,..., value254)` | `index` | the values are any values, evaluated only when chosen | the chosen value (whole, for a scalar index) |

The index is a Number, truncated; outside 1 to the number of values it gives
`#VALUE!`. Strong typing holds (R136, F4): `CHOOSE(TRUE, "x")` and
`CHOOSE("2", "x", "y")` give `#VALUE!` where Excel reads 1 and 2.

### Results

| Formula | Result | Kind and size |
| --- | --- | --- |
| `XLOOKUP("B", keys, prices)` | `20` | Number |
| `XLOOKUP("B", keys, both)` | `{20,200}` | Array 1×2 |
| `XLOOKUP(["A","B"], keys, prices)` | `[10, 20]` | List of 2 |
| `XLOOKUP(["B"], keys, prices)` | `[20]` | List of 1 |
| `XLOOKUP({"B"}, keys, prices)` | `{20}` | Array 1×1 |
| `XLOOKUP({"A";"B"}, keys, prices)` | `{10;20}` | Array 2×1 |
| `XLOOKUP({"A","B"}, keys, prices)` | `{10,20}` | Array 1×2 |
| `XLOOKUP({"A","B";"B","A"}, keys, prices)` | `{10,20;20,10}` | Array 2×2 |
| `XLOOKUP({"A";"B"}, keys, both)` | `{10,100;20,200}` | Array 2×2 (Excel: `{10;20}`) |
| `XLOOKUP(["A","B"], keys, both)` | `[{10,100}, {20,200}]` | List of 2 Array rows |
| `XLOOKUP(["B"], keys, both)` | `[{20,200}]` | List of 1 Array row |
| `XLOOKUP({"B"}, keys, both)` | `{20,200}` | Array 1×2 |
| `XLOOKUP({"A","B"}, keys, both)` | `#VALUE!` | a row key with row answers |
| `XLOOKUP({"A","B";"B","A"}, keys, both)` | `#VALUE!` | one-column key only |
| `XLOOKUP("B", hkeys, hboth)` | `{20;200}` | Array 2×1 |
| `XLOOKUP({"A","B"}, hkeys, hboth)` | `{10,20;100,200}` | Array 2×2, columns side by side |
| `XLOOKUP(["A","Z"], keys, prices)` | `[10, #N/A]` | List of 2 |
| `XLOOKUP(["A","Z"], keys, prices, 0)` | `[10, 0]` | List of 2 |
| `XLOOKUP("Z", keys, prices, [0, 0])` | `[0, 0]` | the fallback, whole |
| `XLOOKUP(["A","Z"], keys, prices, [0, 0])` | `[10, [0, 0]]` | List; the fallback nested at its item |
| `XLOOKUP({"A";"Z"}, keys, both, 0)` | `{10,100;0,0}` | Array 2×2 |
| `XLOOKUP([], keys, prices)` | `[]` | empty List |
| `XLOOKUP("B", keys, B2:B4)` | `#VALUE!` | return length differs |
| `XLOOKUP("B", A2:B3, prices)` | `#VALUE!` | searched range is not one line |
| `XLOOKUP("B", keys, prices,, {0,2})` | `#VALUE!` | a mode that iterates |
| `XMATCH("B", keys)` | `2` | Number |
| `XMATCH(["B","Z"], keys)` | `[2, #N/A]` | List of 2 |
| `XMATCH({"A";"B"}, keys)` | `{1;2}` | Array 2×1 |
| `MATCH({"A","B"}, keys, 0)` | `{1,2}` | Array 1×2 |
| `VLOOKUP("B", data, 3, FALSE)` | `200` | Number |
| `VLOOKUP(["A","B"], data, 2, FALSE)` | `[10, 20]` | List of 2 |
| `VLOOKUP("B", data, {2,3}, FALSE)` | `#VALUE!` | Excel: `{20,200}`; use `XLOOKUP("B", keys, both)` |
| `VLOOKUP("B", data, 4, FALSE)` | `#REF!` | past the columns |
| `VLOOKUP("B", data, 2, 0)` | `#VALUE!` | a switch takes TRUE or FALSE  |
| `HLOOKUP("B", hdata, 3, FALSE)` | `200` | Number |
| `HLOOKUP({"A","B"}, hdata, 2, FALSE)` | `{10,20}` | Array 1×2 |
| `LOOKUP("B", keys, prices)` | `20` | Number |
| `LOOKUP(["A","B"], keys, prices)` | `[10, 20]` | List of 2 |
| `LOOKUP("B", keys, E6:F6)` | `20` | a result line running the other way |
| `LOOKUP("B", A2:B3)` | `20` | not wider than tall: first column searched, last column answers |
| `CHOOSE(2, "x", "y")` | `"y"` | Text |
| `CHOOSE(2, prices, stock)` | `{100;200}` | the chosen range's Array, whole |
| `CHOOSE([1,2], "x", "y")` | `["x", "y"]` | List of 2 |
| `CHOOSE([1,2], [10,11], [20,21])` | `[10, 21]` | List of 2, position by position |
| `CHOOSE({1;2}, {10,11}, {20,21})` | `{10,11;20,21}` | Array 2×2, as in Excel |
| `CHOOSE([1,1], 5, 1/0)` | `[5, 5]` | the second value is never evaluated |
| `CHOOSE(3, "x", "y")` | `#VALUE!` | index past the values |
| `IF({TRUE;FALSE}, {1,2}, {3,4})` | `{1,2;3,4}` | Array 2×2, as CHOOSE  |

### When the return range grows

Widening the return range from one column to several changes the answer's
kind: `XLOOKUP("B", keys, prices)` gives the Number 20, and
`XLOOKUP("B", keys, both)` gives the Array `{20,200}`. The same happens when a
column is inserted inside the return range. Whatever reads the result follows
its own rules for the new kind: `=X1*2` now doubles each item, `SUM`
adds both, and a Grid cell holds the Array without placing it (only `SPILL`
places). With a List key the result goes from a List of values to a List of
Array rows; a Transform over it then gives `#VALUE!` at each nested item
(F1/F2). For a flat table of answers, use a one-column Array key instead.

A value nested in the return range (a List or Array held in one position) is
selected whole, never opened (as nested values are selected): a scalar key gives it as the
result, and a collection key keeps it nested at its position.

### Differences from Excel, and import

- `XLOOKUP` with a one-column key and several return columns gives the whole
  rectangle; Excel gives only the first column. An imported formula therefore
  recalculates to a wider result than Excel's saved value. An importer that
  must keep Excel's answer can wrap it as `TAKE(XLOOKUP(...),, 1)`.
- `VLOOKUP` and `HLOOKUP` with a List or Array column or row number give
  `#VALUE!`; Excel returns several values. An importer can rewrite such a call
  as `XLOOKUP` over the wider return range.
- Strong typing (R136): Number 5 never finds Text "5", and CHOOSE's
  index must be a Number.
- `range_lookup` takes only TRUE or FALSE. An importer rewrites
  `VLOOKUP(x, A:B, 2, 0)` as `VLOOKUP(x, A:B, 2, FALSE)`, and 1 as TRUE.
- Lists have no Excel counterpart; nothing imports as one.
- File import is not built yet (the file format is postponed), so these are
  notes for the importer, not behavior today.

### What the rules imply

These follow from the rules above:

- An Array key of one row with row answers gives `#VALUE!`, as the rules reject
  any key the rows can't stack along; answers that are columns go side by
  side for a key of one row, the mirror of the one-column key.
- In a stacked Array, a missing key's fallback lines up with its row as maths
  lines up items: a single value repeats across the row, a one-row fallback
  fills it position by position with `#N/A` past its end, and a fallback of
  several rows gives `#VALUE!` across that row.
- `if_not_found` is evaluated only when some key is missing, as FILTER's
  fallback is.

Each error's reason code is R141's.

### Engine API

The R170 API covers all seven names, with no addition. A body reads its
search range and return range once with `Call::positions`, reads the key with
`Call::value`, and for a List or Array key walks its items (`dimensions` and
`item` in `formula_functions/alignment.rs`), calling `Positional::search` per
item and `get`, `row` or `column` for each answer. It builds the result with
`List` and `Array` as IF does. CHOOSE uses IF's own helpers (`alignment.rs`,
`conditional.rs`) and needs no positions at all. The run's R171 index serves
lookups across formulas; many keys in one formula each scan for now. That cost
is not measured, so no per-call index is built.

## Trigonometry and number theory

It extends the everyday math functions and the everyday statistics functions and adds no new concept.

| Functions | Iterable parameters | Scalar only | Result |
| --- | --- | --- | --- |
| SIN, COS, TAN, ASIN, ACOS, ATAN, SINH, COSH, TANH, ASINH, ACOSH, ATANH, COT, COTH, ACOT, ACOTH, CSC, CSCH, SEC, SECH, DEGREES, RADIANS, SQRTPI | The number | — | A Number, or the List/Array kind and size under F1–F3 |
| FACT, FACTDOUBLE | The number (truncated) | — | As above |
| ATAN2(x, y) | `x` | `y` | As above |
| COMBIN, COMBINA, PERMUT, PERMUTATIONA (number, chosen) | `number` (truncated) | `chosen` (truncated) | As above |
| GCD, LCM, MULTINOMIAL | Every argument may be a List, Array or selected range | — | One Number across every item of every argument, like SUM |
| ROMAN(number, [form]) | `number` (truncated) | `form`, a Number 0–4 | Text, or a List/Array of Text |
| BASE(number, radix, [min_length]) | `number` (truncated) | `radix`, `min_length` | As above |
| ARABIC(text) | `text` | — | A Number, or a List/Array of Numbers |
| DECIMAL(text, radix) | `text` | `radix` | As above |

| Formula | Result |
| --- | --- |
| `SIN([0, PI()/2])` | `[0, 1]` |
| `COMBIN([5, 6], 2)` | `[10, 15]` |
| `COMBIN(5, [2, 3])` | `#VALUE!`: the second parameter is scalar |
| `ATAN2({1;0}, 1)` | `{0.785…;1.570…}` |
| `GCD([12, 18], 24)` | `6` |
| `LCM([4, 6],, 10)` | `60`: Empty is ignored, as in SUM |
| `GCD([12, "x"])` | `#VALUE!`: a non-number item |
| `FACT(5.9)` | `120`: truncated, as in Excel |
| `FACT("5")`, `SIN(TRUE)` | `#VALUE!` (R136) |
| `ACOS(2)`, `FACT(-1)`, `FACT(171)`, `GCD(-4, 2)` | `#NUM!` |
| `COT(0)`, `CSC(0)` | `#DIV/0!` |
| `ROMAN([1, 4])` | `["I", "IV"]` |
| `ARABIC("MMXXVI")` | `2026` |
| `DECIMAL("FF", 16)` | `255` |
| `ARABIC("hello")`, `ROMAN(4000)`, `ROMAN(1, 5)` | `#VALUE!`, as Excel |
| `DECIMAL("F", 2)`, `DECIMAL("-FF", 16)`, `DECIMAL("1", 1)` | `#NUM!`, as Excel |
| `DECIMAL(101, 2)`, `ROMAN(499, TRUE)`, `ROMAN(TRUE)` | `#VALUE!` (R136); Excel reads them as 5, form 0 and 1 |

Inputs are actual Numbers (R136). Empty is zero in a scalar parameter (R86),
and the three many-number functions ignore Empty items, as SUM does.
ARABIC and DECIMAL read Text only: they convert text to a number on purpose,
which is allowed. A nested container gives `#VALUE!` at its own position
(F1/F2). Where Excel truncates a fraction, so does Grid: that is maths on a
Number, not a type conversion. Angles are radians. ROMAN's `form` is a
numbered mode: Numbers 0–4 only, so Excel's `ROMAN(499, TRUE)` and
`ROMAN(499, FALSE)` give `#VALUE!` here; an importer rewrites them as forms
0 and 4.

Errors are Excel's: out of domain or overflow `#NUM!`, a pole `#DIV/0!`, text that isn't roman (and ROMAN outside 0–3999 or form 0–4) `#VALUE!`, and text that isn't base digits (or a radix outside 2–36) `#NUM!`. Numbers use Grid's f64 maths: where a saved Excel capture differs in its last digits, the capture stays as recorded and Grid's own expectation sits beside it.

Implementation notes (R174): with no Numbers, GCD and LCM return zero
and MULTINOMIAL one. Existing errors preserve origin and details. Finite
combinatorial answers avoid temporary factorial overflow, and reciprocal
hyperbolic functions avoid overflowing their intermediate calculation.
BASE accepts nonnegative Numbers below 2^53, radix 2–36 and padding 0–255.
DECIMAL accepts at most 255 ASCII characters, with leading ASCII whitespace
and an optional 0x/0X hexadecimal prefix, without signs or trailing whitespace.
ARABIC accepts surrounding ASCII whitespace, subtractive forms and an optional
negative sign. All results stay contained until explicit SPILL.

## Ranks, percentiles and paired data

It extends the everyday math functions, the everyday statistics functions and the lookup functions and adds no new concept: the value asked about can be a List, the data is read whole, and settings stay single values.

| Functions | May be a List or Array | Read whole | Scalar only | Result |
| --- | --- | --- | --- | --- |
| KURT, SKEW, SKEW.P, MODE.SNGL | — | every argument | — | one Number |
| MODE.MULT | — | every argument | — | a List of the modes, in order of first appearance |
| RANK.EQ, RANK.AVG (number, data, [order]) | `number` | `data` | `order` | a Number per asked value, in its kind and size |
| PERCENTRANK.INC, PERCENTRANK.EXC (data, x, [significance]) | `x` | `data` | `significance` (truncated) | as above |
| PERCENTILE.INC, PERCENTILE.EXC (data, k) | — | `data` | `k` | one Number |
| QUARTILE.INC, QUARTILE.EXC (data, quart) | — | `data` | `quart` (truncated) | one Number |
| STANDARDIZE (x, mean, sd) | `x` | — | `mean`, `sd` | as RANK |
| FORECAST.LINEAR (x, known_y, known_x) | `x` | `known_y`, `known_x` as pairs | — | as RANK |
| CORREL, PEARSON, RSQ, SLOPE, INTERCEPT, STEYX, COVARIANCE.P, COVARIANCE.S | — | both inputs, as pairs | — | one Number |

The examples use `Scores` = `[3, 2, 2, 1]`.

| Formula | Result |
| --- | --- |
| `SKEW([1, 2, 3, 10])` | one Number |
| `KURT(3, 3, 3, 3)`, `KURT(3)`, `SKEW(3, 4)` | `#DIV/0!` (too few numbers, or no spread) |
| `KURT(1, "word", 3, 4)`, `SKEW(TRUE, FALSE, 3)` | `#VALUE!` (R136); Excel skips or reads them |
| `RANK.EQ(2, Scores)` | `2` |
| `RANK.AVG(2, Scores)` | `2.5` (tied values average) |
| `RANK.EQ(Scores, Scores)` | `[1, 2, 2, 4]` |
| `RANK.EQ(1, Scores, 1)`, `RANK.EQ(1, Scores, -1)` | `1` (any nonzero order is smallest first) |
| `RANK.EQ(5, Scores)` | `#N/A` (not in the data) |
| `RANK.EQ(2, Scores, TRUE)` | `#VALUE!` |
| `PERCENTRANK.INC({1,2,2,3}, 2)` | `0.333` (truncated to 3 digits) |
| `PERCENTRANK.INC({1,2,2,3}, 4)` | `#N/A` (outside the data) |
| `PERCENTRANK.INC({1,2,3,4}, {1,2;3,4})` | an Array 2×2 |
| `PERCENTRANK.INC({1,2,3,4}, 2, 0)` | `#NUM!` |
| `PERCENTILE.EXC({1,2,3,4}, 0.25)` | `1.25` |
| `PERCENTILE.EXC({1,2,3,4}, 0.1)`, `QUARTILE.EXC({1,2,3,4}, 4)` | `#NUM!` |
| `QUARTILE.EXC({1,2,3,4}, 1.9)` | `1.25` (quart truncated) |
| `PERCENTILE.INC(A1:A9, {0.25, 0.5})` | `#VALUE!`; Excel gives two values |
| `STANDARDIZE({3,5;7,9}, 3, 2)` | `{0,1;2,3}` |
| `STANDARDIZE(5, 3, 0)` | `#NUM!` |
| `STANDARDIZE("5", 3, 2)` | `#VALUE!` (R136); Excel gives 1 |
| `FORECAST.LINEAR([7, 8, 9], Sales, Months)` | a List of three forecasts |
| `CORREL({1,2,3}, {2;4;6})` | `1` (a row pairs with a column) |
| `CORREL({1,2}, {3,4,5})` | `#N/A` (counts differ) |
| `CORREL({1,2,3}, {4,4,4})` | `#DIV/0!` (no spread) |
| `CORREL({1,"x",3,4}, {2,4,TRUE,8})` | `#VALUE!` (R136); Excel skips those pairs and gives 1 |
| `CORREL({1,#N/A}, {2,4})` | `#N/A`, passed through |
| `MODE.SNGL(3, 3, 1, 1, 2)` | `3` (the first mode) |
| `MODE.MULT(3, 3, 1, 1, 2)` | `[3, 1]`; Excel gives the vertical array `{3;1}` |
| `MODE.MULT(2, 3, 4)` | `#N/A` (no repeated value) |

Inputs are actual Numbers (R136). Empty is ignored in data and skips its pair,
as in Excel; Text, Booleans and dates give `#VALUE!` even inside ranges, where
Excel silently skips them. An existing error in the data passes through with
its reason (R89). RANK's `order` is a numbered choice, as MATCH's `match_type`
is, so it stays Excel's Number and a Boolean there gives `#VALUE!` (the S5 rule is for
TRUE/FALSE switches). A List or Array in a scalar setting gives `#VALUE!`;
several percentiles at once wait for MAP, and if `k` should take a List,
LARGE and SMALL change with it in one go.

Error kinds and the minimum counts follow the saved Excel captures, which are
the final word on each case. Numbers use Grid's f64 maths; last-digit
differences from the captures are recorded as intentional and never forced.

Excel import: a formula that relied on Excel skipping text or Booleans in a range now gives `#VALUE!`, and `MODE.MULT` comes back as a List rather than a column. Both are visible in the cell; an importer may note them.

Implementation notes (R175): PERCENTRANK returns #N/A on empty data and 1 for
a matching singleton, in both INC and EXC (independent Excel captures).
Percent-rank significance uses the existing decimal truncation helper,
including tiny percentages and precision beyond the ordinary f64 range.
Scaled central moments and paired regression avoid temporary powers and
differences overflowing when a finite answer exists; such Excel calculation
artifacts have separate Grid expectations. Both paired
sides are type-checked even when the other side is Empty.

## Shared rules S1–S8

Rules shared by the function families below, which refer to them as S1–S8.

- **S1 Strong typing** (R136). Nothing converts implicitly. Text,
  TRUE/FALSE or a date where a Number is wanted gives `#VALUE!`, and so does a
  Number where a date is wanted. Explicit conversion functions are
  fine.
- **S2 The value asked about may be a List; the data is read whole; settings
  stay scalar**. A List or Array keeps its kind and size
  (F1–F3). A List given as a setting gives `#VALUE!`.
- **S3 Many-input data works like SUM**: every Number of every
  argument goes in, Empty is ignored, and a non-number item or a nested
  container gives `#VALUE!`.
- **S4 Paired data**: both inputs need the same
  count of positions (else `#N/A`), in either orientation, and a pair with an
  Empty side is skipped.
- **S5 Each parameter keeps the type Excel documents.** A TRUE/FALSE parameter
  takes only TRUE/FALSE. A numbered mode (0/1, 1/-1, 1–4…) stays a
  Number, like `match_type` and RANK's order. An importer rewrites 0/1 in
  TRUE/FALSE parameters.
- **S6 Results stay in one cell until SPILL** (R84). A plain sequence is a
  List; rows and columns are an Array. Functions that pick or rearrange keep
  their input's kind.
- **S7 Errors follow the Excel captures.** Existing errors pass through with
  their reasons (R89). Grid's f64 maths stays, and last-digit
  differences are recorded as intentional, never forced.

## Sorting, uniqueness and reshaping

- **Kinds are kept** (S6). SORT, SORTBY, UNIQUE, CHOOSEROWS and
  CHOOSECOLS keep their input's kind and move whole values without looking
  inside them. TOCOL gives a List; TOROW a one-row Array, as TRANSPOSE
  of a List does; WRAPROWS and WRAPCOLS Arrays. VSTACK of Lists only gives a
  List and HSTACK of Lists an Array; mixed inputs give an Array, a List
  counting as one column.
- **Gaps are Empty, not `#N/A`.** VSTACK, HSTACK, WRAPROWS, WRAPCOLS and
  EXPAND fill missing places with Empty; EXPAND's `pad_with` can set another
  value. *Excel differs:* it pads with `#N/A`, which people usually wrap in
  IFERROR.
- **Order and sameness** use the engine's rules: SORT and SORTBY the sort
  order (R73); UNIQUE compares like lookup keys, so 5 and "5" differ,
  text ignores case (R87) and Empty is a value of its own. `sort_order` stays
  1/-1 and TOCOL/TOROW's `ignore` 0–3 (S5); `by_col`, `exactly_once` and
  `scan_by_column` take only TRUE/FALSE.
- **Positions.** CHOOSEROWS and CHOOSECOLS take positions as several
  arguments or as one List; a list of positions is what they are for, not a
  setting. Negative positions count from the end; zero or out of range gives
  `#VALUE!`. SORTBY's by-arrays must match the data's row count, or
  `#VALUE!`.
- Results nest and stay contained: `=SORT(UNIQUE(Orders[Region]))`.

Implementation details (R177):

- SORT and SORTBY are stable; Empty sorts last in either direction. SORT
  can sort either axis. SORTBY sorts rows using one or more matching key
  columns, each with its own scalar order. Orders must be exactly 1 or -1.
- UNIQUE keeps the first occurrence of each matching row or column, or
  just the ones occurring once when requested. As with lookup keys,
  errors and containers never match; their original values are kept.
  A retained Empty, Number 0 and empty Text are three different values.
- CHOOSECOLS accepts a single column selection for a List; repeating its
  column gives `#VALUE!`. CHOOSEROWS may repeat List items, and
  Arrays can repeat on either axis. Positions truncate towards zero before
  the bounds check, as captured in Excel. The List of positions is one
  alternative to supplying scalar position arguments.
- TOCOL/TOROW scan by row by default or by column when requested. Ignore
  modes 0–3 keep all values, skip Empty, skip errors, or skip both. Empty
  Text is kept. An all-ignored result gives `#CALC!`, as does a nonempty
  UNIQUE input with no exactly-once values.
- WRAPROWS/WRAPCOLS need a vector. The positive wrap count truncates, a
  count below one gives `#NUM!`, and a count above the vector length does
  not add padding by itself. EXPAND cannot shrink an axis; an omitted
  dimension keeps its current size. Wrap and expand read scalar padding
  only if needed. A selected error keeps its original reason.
- A scalar data value occupies one position. Whole Objects, Tables and
  Grids are rejected; selected nested values stay whole. Positional data
  uses existing R90 Array limits. No reference-returning or automatic
  placement behavior is added.

## LET and LAMBDA

- **LET(name, value, …, result).** A LET name lives only inside its LET and
  may hide a workbook Name or block name of the same spelling there, as in
  Excel. LET names follow the rules for Names, so they can't look like a cell
  reference (`A1`, `TAX2023`). Each value is worked out once, in order, and
  may use the names before it.
- **LAMBDA(x, y, body)** makes a function; `=LAMBDA(x, x*2)(5)` gives 10. A
  Name holding a LAMBDA is a function called by name: a Name `Tax` holding
  `=LAMBDA(amount, amount*0.2)` makes `=Tax(100)` give 20, and a named lambda
  can call itself. A built-in function's name without brackets can be passed
  where a function is expected (`BYROW(data, SUM)`, `GROUPBY(…, SUM)`);
  function names are all-caps and block names never are, so they can't be
  confused. A LAMBDA remembers the LET names around it.
- A cell whose result is a function never called gives `#CALC!` with a reason
  ("this is a function; give it values"). Calls stay inside R90's limits: a
  recursion depth the engine proposes (around 1,000) and the time budget; too
  deep gives `#NUM!` with a reason. ISOMITTED(param) is TRUE for a parameter
  the caller left out; optional parameters are written `[x]`.
- **Helpers.** MAP(list…, lambda) calls once per position and keeps the first
  input's kind and size (S2, F1–F3); all inputs must have the same dimensions, or `#VALUE!`. This is the facility for combining matching positions.
  REDUCE gives one value and SCAN every step, with the data's kind. BYROW and
  BYCOL give a List of one value per row or column; over a List each row is
  one item. MAKEARRAY(rows, cols, lambda) gives an Array, with scalar counts.
  Everything stays in one cell until SPILL (R84).
- Local names follow edits and undo like any formula, and a change to a Name
  holding a LAMBDA recalculates every cell that calls it.

### Built (2026-11-09, R180–R183)

- **How deep.** Function values call each other at most 100,000 deep, the
  same in the browser and however a formula recurses (directly, through a
  Name, MAP or REDUCE, or IFERROR and CHOOSE). Past it, `#NUM!` (R185,
  replacing R182's limits).
- **Words before `(`.** A built-in function always wins (`LET(sum, …)` still
  calls SUM as `SUM(…)`); then a local name; then a Name or block, bound
  when it is made (`=Tax(100)` reads `#NAME?` until the Name `Tax` exists).
- **Differences from Excel** (recorded beside the captures,
  `capture/excel/lambda-differences.ts`):
  - a value or parameter left out is Empty, not 0;
  - R209 now preserves a reference held by a local name or direct
    LAMBDA parameter, matching Excel; MAP still passes item values;
  - a LET or call works out every value first, so an Array past R90 fails
    the formula even when nothing reads it;
  - MAP's inputs must have the same size; Excel pads with `#N/A`;
  - MAP over one value gives one value, not a 1 × 1 Array;
  - each call keeps one value: a container answer is `#CALC!` at its
    position, where Excel sometimes unwraps a one-item array;
  - a one-cell reference given to MAP is the cell's value, so its error
    passes through;
  - local names are never all capitals, so Excel's `LET(SUM, …)` is written
    `LET(sum, …)`.

## Text

- **Characters are counted as people see them.** LEN, LEFT, RIGHT, MID, FIND,
  SEARCH, REPLACE and TEXTBEFORE/TEXTAFTER positions count Unicode grapheme
  clusters: `LEN("👍")` is 1, and so is a flag or a family emoji. *Excel
  differs:* it counts UTF-16 units, so 2. Plain Latin text gives the same
  answers. This adds the `unicode-segmentation` crate; report its wasm size.
- **Text functions take Text.** LEN, LEFT, RIGHT, MID, FIND, SEARCH, REPLACE,
  SUBSTITUTE, REPT, TRIM, CLEAN, UPPER, LOWER, PROPER, EXACT, TEXTBEFORE,
  TEXTAFTER, TEXTSPLIT and ENCODEURL take Text; Empty is "" (R86); a Number
  or TRUE gives `#VALUE!` (S1). *Excel differs:* `LEN(123)` is 3 there; here
  write `LEN(VALUETOTEXT(123))`.
- **Joining.** CONCAT, CONCATENATE and TEXTJOIN join exactly as `&` does, and
  take every item of every argument, like SUM (S3). A date, time,
  datetime or duration gives `#VALUE!` with the reason `use_text`, as `&`
  does (R237): TEXT is the way to turn one into text. TEXTJOIN's
  `ignore_empty` takes only TRUE/FALSE.
  VALUETOTEXT and ARRAYTOTEXT are the explicit conversions, `format`
  stays 0/1 (S5). T(value) gives the text itself, or "" for anything else.
- **Lists.** The text may be a List (S2): `UPPER(Names)`. Positions, counts,
  delimiters, instance numbers and modes stay scalar. TEXTSPLIT gives a List
  with only a column delimiter and an Array with a row delimiter (S6), padding
  missing cells with Empty (Excel pads with `#N/A`), as VSTACK does.
- **Excel's rules people know stay.** SEARCH ignores case (R87) and supports
  `?`, `*` and `~`; FIND is case-sensitive with no wildcards. TRIM removes
  U+0020 at the ends and collapses runs; CLEAN removes codes 0–31; PROPER
  capitalises after any non-letter ("o'neil" gives "O'Neil"). UPPER and LOWER
  use full Unicode with no locale (R87). CHAR and CODE use Excel's
  Windows-1252 table for 1–255 (`CHAR(128)` is "€"); UNICHAR and UNICODE use
  code points. TEXTBEFORE/TEXTAFTER's `match_mode` and `match_end` stay 0/1
  (S5), and `if_not_found` defaults to `#N/A`.
- A result past the text limit (R90), and bad positions or counts (MID start
  below 1), give `#VALUE!`, as captured.

Implementation details (R176):

- FIND/SEARCH transform within_text; find_text is a scalar pattern. EXACT
  transforms text1; text2 stays scalar. SUBSTITUTE's old/new text and
  REPLACE's new text stay scalar. CHAR/UNICHAR transform their number.
  ARRAYTOTEXT reads a whole dataset, while VALUETOTEXT transforms its value.
- Scalar text queries stay scalar. A mapped TEXTSPLIT keeps the outer query
  kind and dimensions, with each result List/Array nested at its position.
  Column delimiters take priority over row delimiters when they overlap.
  Removing every item with ignore_empty gives #CALC!, as captured.
- TEXTBEFORE/AFTER's fallback and TEXTSPLIT's pad_with are lazy: only selected
  values are evaluated. Their defaults remain #N/A and Empty respectively.
- Each Text result is limited to 32,767 graphemes; growing joins and
  substitutions check while building. This is not a restriction on stored
  input Text. Combining sequences and flags are not counted as UTF-16 units.
- Explicit temporal conversion uses R88's 1970 epoch: Date YYYY-MM-DD,
  Time HH:mm:ss.sss, DateTime YYYY-MM-DDTHH:mm:ss.sss without a zone, and
  signed Duration PT{decimal seconds}S. Fractional milliseconds are retained
  where the value kind permits them. Years outside 0000–9999 have a sign and
  at least six digits. Values outside the serializable integer calendar range
  give #VALUE!. Strict format quotes ISO text, as it quotes other Text.
  Numbers use the existing canonical representation; no format reader,
  locale or cell presentation is consulted.

## SUMPRODUCT and matrices

- **SUMPRODUCT** multiplies matching positions. Every array must have the same
  dimensions, or `#VALUE!`; Empty is 0 (R86); Text or TRUE gives
  `#VALUE!` (S1). *Excel differs:* it treats text as 0 and TRUE as 0 unless
  written `--`, so `SUMPRODUCT((Region="West")*Amount)` gives `#VALUE!` here.
  Use `SUMIFS(Amount, Region, "West")`, or `N()`; help text says so.
- SUMX2MY2, SUMX2PY2 and SUMXMY2 pair their data (S4).
- **Matrices.** MMULT, MDETERM and MINVERSE take Arrays and ranges, a List
  counting as one column; MUNIT(n) gives an n×n Array. Wrong sizes give
  `#VALUE!`; a singular matrix gives `#NUM!` for MINVERSE and 0 for MDETERM,
  as captured. One LU routine with partial pivoting is written once and
  reused by the regression functions.
- FREQUENCY(data, bins) reads the data like SUM (S3) and gives a **List** of
  len(bins)+1 counts (S6); Excel gives a vertical array. SERIESSUM's x may be
  a List (S2); n, m and the coefficients are read whole. PERCENTOF(subset,
  all) sums both like SUM; a total of 0 gives `#DIV/0!`.

Implementation details (R178)

- Matrix operands require Numbers in every cell. A scalar Number is a
  one-by-one matrix. Matrix results are Arrays, including singletons.
  MUNIT takes one scalar Number, truncates the dimension towards zero and
  rejects nonpositive sizes with `#VALUE!`. Rectangular inputs and outputs
  use the existing Array limits.
- The LU routine chooses the largest available absolute pivot. The noise
  estimate for that pivot is machine epsilon times the sum of the
  magnitudes of its elimination corrections. An untouched small pivot
  has a zero noise estimate. A zero pivot or one smaller than that
  estimate is singular.
- FREQUENCY uses numeric bins in the supplied order, with Empty skipped
  and invalid data rejected under S1/S7. The first copy of a duplicate
  boundary receives the count. With no numeric bins the List holds the
  overflow count alone.
- SERIESSUM reads the non-Empty coefficients row by row, using exponents
  n, n+m, n+2m and so on. Empty coefficients are skipped before assigning
  exponents, as captured. Nonreal powers or nonfinite results give
  `#NUM!`. Only x transforms, preserving its List or Array shape.
- All results stay contained unless explicitly placed by `SPILL()`.

## Financial basics

- The first parameter may be a List (S2): `PMT([0.04,0.05], 360, 300000)`
  gives two payments; every other parameter is scalar. NPV's values and
  IRR/MIRR/XNPV/XIRR's cash flows are data, read whole; NPV works like SUM
  (S3), ignoring Empty, as Excel does. XNPV and XIRR pair values with dates by
  position (S4), and the dates must be real Dates (R88); a Number gives
  `#VALUE!` (S1).
- `type` stays 0/1 (S5); VDB's `no_switch` takes only TRUE/FALSE.
- **One root finder** for RATE, IRR and XIRR, reused by the bond functions: `guess` is
  the starting point, with Newton's steps and a bracketing fallback. *Excel
  differs:* where Excel gives up with `#NUM!` but a real root exists, Grid
  gives the root, recorded as an intentional difference (S7). With no root,
  both give `#NUM!`.
- Errors and signs follow the captures; IRR needs at least one positive and
  one negative flow, or `#NUM!`. Rates are fractions: 5% is 0.05.

Implementation details (R179)

- XNPV and XIRR align positions before skipping any pair with an Empty
  value. Different position counts give `#N/A`. Discount exponents use
  actual days divided by 365, relative to the first retained date. XNPV
  rejects a date before that date. XIRR accepts it, as observed in the
  Excel captures. A balanced schedule all on one date gives XIRR of zero.
- The shared solver works in `log(1 + rate)` to stay within the real rate
  domain. It starts at the guess and uses bounded Newton steps and
  bracketing, checking for a turning point when both ends have the same
  sign and their slopes differ in sign. The guess can select a different root. RATE with no
  periodic payment has a direct solution. Stable annuity arithmetic and
  tighter rate convergence can differ from Excel's results.
- VDB follows Excel's fractional-period schedule when straight-line
  switching is enabled. The depreciation functions and cumulative loan
  payments use closed forms where possible so large period counts do
  not require a step per period.

## Older function names

Implementation details (R188)

- The older names register the modern function bodies with the same argument
  counts and reference reads. Their sample/population choices, scalar
  controls, typed errors and contained results match the modern names.
- Formula text keeps the name written. The aliases can also be passed as
  function values, such as `BYCOL(data, STDEV)`.
- Autocomplete labels them "Older name for …" and places modern names
  before older names among matching suggestions.

## Database functions

- The database is a range whose first row holds headers, or a Table block
  whose field names are its headers. The field is a header's Text, matched
  without case (R87), or a column number from 1; an unknown field gives
  `#VALUE!`.
- Criteria are a range or Table: a header row, then condition rows, each cell
  a criterion exactly as in SUMIFS, wildcards included. Conditions in
  one row must all hold; any row may match; a blank criteria cell matches
  anything. *Excel differs:* computed criteria (a formula under a header that
  isn't a field) give `#VALUE!` with a reason.
- DSUM, DAVERAGE, DMAX, DMIN, DPRODUCT, DSTDEV(P) and DVAR(P) work like
  SUM/AVERAGE (S3); text in a matching row gives `#VALUE!` where Excel
  skips it. DCOUNT counts Numbers and DCOUNTA non-empty values. DGET
  gives `#VALUE!` when nothing matches and `#NUM!` when more than one row
  does. All settings are scalar; each function gives one value.

Implementation details (R189)

- Arrays and one-column Lists represent a header row followed by records.
  A Table uses its field names as headers, including when read through its
  block's data. Database and criteria inputs need headers and at least one
  record or condition row. Whole Grids are not read automatically.
- Fractional numeric field positions truncate as captured in Excel.
  DCOUNT and DCOUNTA with the middle argument omitted count matching
  records. An explicitly Empty or empty Text field remains invalid.
- Criteria use R167, including exact typed Text equality. Blank criteria
  rows match every record. A record matching several criteria rows is
  included once. Errors in inspected criteria fields pass through.
- DGET counts all matching records before selecting a scalar. A selected
  Empty gives #VALUE! as captured. Unlike Excel, additional matches with
  Empty selected fields still make the answer #NUM!, as the contract
  requires. A selected nested container gives #VALUE!.
- Variances and standard deviations share the plain statistics calculation.
  Non-number data in a selected numeric field gives #VALUE!. DCOUNT
  classifies Numbers and DCOUNTA classifies non-Empty scalars, including
  errors and empty Text.

## Engineering

- Base conversions follow BASE and DECIMAL. DEC2BIN,
  DEC2OCT and DEC2HEX take a Number; a negative becomes Excel's 10-character
  two's complement; `places` is scalar. BIN2*, OCT2* and HEX2* take **Text**
  digits. *Excel differs:* `BIN2DEC(1010)` works there; here write
  `BIN2DEC("1010")`. Bad digits or out-of-range values give `#NUM!`.
- BITAND, BITOR, BITXOR, BITLSHIFT and BITRSHIFT take whole Numbers from 0 to
  2^48−1, else `#NUM!`. DELTA and GESTEP take Numbers.
- CONVERT keeps Excel's unit table and prefixes as data in the function, with
  case-sensitive unit names ("m" isn't "M"); an unknown unit or mixed kinds
  give `#N/A`.
- The first parameter may be a List (S2); everything else is scalar.

Implementation details (R190, R191)

- All twenty functions transform only the first input one level, preserving
  List/Array kind and dimensions. Existing errors retain their metadata;
  nested items fail at their own positions. Settings remain scalar.
- Fixed-width conversions use a signed ten-digit word in their base (10,
  30 or 40 bits). Positive output may be zero-padded to 1–10 characters;
  negative output always uses ten. Padding is still validated for negatives.
  Omitted padding uses the shortest positive representation.
- Bit values must be whole Numbers between 0 and 2^48−1. Shift amounts
  truncate toward zero and must then be between -53 and 53; a negative
  amount reverses direction. An overflowing left shift gives #NUM!, and
  even a zero input must respect the shift limit. Grid deliberately rejects
  Excel's captured zero results for BITLSHIFT(1,53) and BITLSHIFT(0,54).
- DELTA and GESTEP default the second Number to zero. An omitted required
  first argument gives #N/A, as captured; an Empty value follows the normal
  numeric reader's zero behavior.
- CONVERT keeps the documented unit names, aliases and captured conversion
  constants as local data. Decimal prefixes apply only to supported units;
  squared and cubed units raise the prefix factor to that power. Binary
  prefixes apply to bits and bytes only. Temperature conversions include
  their offsets. Names, aliases and prefixes are case-sensitive.

## GROUPBY and PIVOTBY

- Group keys compare like lookup keys and UNIQUE: 5 and "5"
  are different groups; text ignores case, shown with the first spelling met;
  Empty is a group of its own; an error in a key gives that error. Groups sort
  in the engine's sort order (R73).
- The function is a built-in name (`SUM`, `AVERAGE`, `COUNT`…) or a LAMBDA. It gets each group's values as a List and follows its own
  contract, strong typing included.
- `field_headers`, `total_depth`, `sort_order`, `field_relationship` and
  `relative_to` keep Excel's numbered modes (S5). `filter_array` is TRUE/FALSE
  matching the rows; a Number gives `#VALUE!`. Rows, values and columns
  must have matching row counts, or `#VALUE!`.
- The result is an Array with optional headers and totals, contained until
  SPILL: `=GROUPBY(Orders[Region], Orders[Amount], SUM)`.

### Built grouping behavior (R205)

Lists are columns and Arrays retain their rectangular rows and columns.
Selected Table fields work directly; whole Tables, Objects and Grids are not
traversed. Every data input has the same row count. Only the Boolean filter's
selected records participate, after removing any source header row. An empty
selection gives `#VALUE!`. Existing key/filter errors keep their source and
reason. Nested keys are unsupported (`#VALUE!`); nested values are handed to
the selected callback as data and follow its own contract.

A callback receives a List of the original values in source order. SUM,
AVERAGE, COUNT and other built-in names reuse their ordinary implementations;
LAMBDA closures and named callbacks use the existing evaluator. A callback
requiring two arguments also receives a List for the comparison population.
GROUPBY uses all selected records. PIVOTBY's relative_to modes are column
totals (0), row totals (1), all records (2), parent column (3), and parent row
(4). Parent scopes remove the innermost key on that axis. A callback must
produce one scalar/Error per aggregation: a container answer gives `#VALUE!`
there, while an uncalled function gives `#CALC!`. Other groups continue.

Header modes are 0 (no source headers), 1 (consume headers, hide them), 2
(generate headers), and 3 (consume and show headers). Omission detects source
headers when the first value is Text and the second is Number. The captured
automatic layout governs when those headings are displayed. Controls are
scalar Numbers, with exact integer modes; numeric Text, Booleans and singleton
Arrays do not substitute for them. sort_order also explicitly accepts a
one-dimensional numeric vector of distinct key-field indexes.

Total depth 0 omits totals, ±1 adds a grand total, and ±n additionally totals
the first n−1 key levels. Its magnitude cannot exceed the number of key
fields. Negative modes place totals first. The captured omitted mode uses a
grand total. field_relationship 0 sorts hierarchically; 1 treats the fields as
a flat table and rejects subtotal depths. Sorting uses one-based key/output
measure indexes, with negative indexes descending and Empty last (R73).
PIVOTBY preserves the captured convention that sorting rows by a measure
requires column totals. Subtotals aggregate original records, including for
AVERAGE; they never sum the displayed aggregates.

Multiple value columns produce multiple aggregates. A horizontal function
vector (`HSTACK(SUM,COUNT)`) adds columns and a function-label row; a vertical
vector (`VSTACK(SUM,COUNT)`, or a computed List) adds rows and a function-label
column. When both multiple values and a function vector are supplied, Excel's
captured convention applies the vector to the first value column. Headings
follow the captured orientation, including the extra heading column in a
vertical multi-value layout. Missing pivot intersections and structural gaps
are empty Text; an actual Empty group key remains Empty.

Requested column captions reuse VALUETOTEXT's canonical scalar serialization,
including fixed ISO for temporal headers. This constructs a Text caption;
the underlying group keys and calculation data retain their original kinds.

The independent Microsoft Excel COM captures retain all original results.
Approved differences cover the typed settings/masks, actual Empty keys,
whole-function key-error propagation, and the callbacks' existing strong
typing., PIVOTBY also computes the per-measure grand totals Excel
omits when values has multiple columns. [Microsoft documents both multiple
value aggregations and grand totals](https://support.microsoft.com/en-us/excel/functions/pivotby-function)
without a multiple-value exception. The same source records independently
give East = 60 and 6, north = 50 and 5, west = 100 and 10, and overall = 210
and 21 in `groupby-multi-values`; these prove the omitted totals in
`pivotby-multi-values`. `groupby-auto-multi` independently proves each
row/overall total of `pivotby-auto-multi`, and `groupby-auto-two-values-single`
proves `pivotby-auto-two-values-single`'s A = 20 and 2, B = 40 and 4, and
overall = 60 and 6. Native AVERAGE tests additionally
check that totals use original observations rather than displayed means.

## Dates and times

- **A plain Number where a date is expected gives `#VALUE!`:** `=YEAR(45000)`
  is `#VALUE!`; `=YEAR(DATE(2023,3,15))` works. The importer turns Excel's
  date serials into real Dates, for date-formatted cells and numbers fed to
  date parameters, so Excel's 1900 leap-year bug never appears (R88). Date
  maths stays (R86): `date + 5` is five days later.
- The first date parameter may be a List (S2): `YEAR(Orders[Date])`. Holidays
  are data, read whole: Dates, Empty ignored, a Number `#VALUE!`. WEEKDAY's
  and WEEKNUM's `return_type` and YEARFRAC's `basis` stay Numbers; DAYS360's
  `method` takes only TRUE/FALSE (S5). The.INTL weekend code is a Number or
  a 7-character Text like "0000011". DATEDIF's unit is "Y", "M", "D", "MD",
  "YM" or "YD".
- DATE, EDATE, EOMONTH, WORKDAY and WORKDAY.INTL give a Date and TIME a Time;
  YEAR, MONTH, DAY, HOUR, MINUTE, SECOND, WEEKDAY, WEEKNUM, ISOWEEKNUM, DAYS,
  DATEDIF, DAYS360, YEARFRAC and NETWORKDAYS give Numbers. A datetime works
  wherever a date or time is read; HOUR of a Date is 0; YEAR of a Time gives
  `#VALUE!`.
- DATE rolls months and days over (`DATE(2026,13,1)` is 2027-01-01,
  `DATE(2026,3,0)` is 2026-02-28) and TIME rolls hours past 24, as in Excel.
  *Excel differs:* DATE takes years 1–9999 literally, where Excel adds 1900
  to 0–1899 (`DATE(26,1,1)` is 1926 there); DATEDIF's "MD" is computed
  correctly, and Excel's wrong answers are recorded (S7).
- The day-count conventions (basis 0–4: US 30/360, actual/actual, actual/360,
  actual/365, European 30/360) are written once here and reused by the bond functions.
  An invalid date gives `#NUM!`, a bad unit `#NUM!`, a bad type `#VALUE!`.

### Built date/time behavior (R206)

All 21 date and time names are implemented. The first input maps over one level of
List or Array, preserving kind, size and item errors. Every later setting is
scalar; holiday data is read whole and deduplicated, ignoring Empty. Dates and
datetimes are accepted as date data; numeric serials, Text, Boolean and Empty
in a date parameter give `#VALUE!`. Time extraction also accepts Date at
midnight. Native calendar values outside years 1–9999 give `#NUM!`.

Numeric components, month shifts, offsets and numbered modes truncate toward
zero. DATE requires its supplied year (before rollover) to be 1–9999 and its
result to remain in that range. TIME uses signed 16-bit components and requires
a nonnegative total, then wraps at midnight. For example, TIME(1,-1,0) is 00:59.
WEEKDAY supports modes 1–3 and 11–17. WEEKNUM supports 1, 2, 11–17 and ISO 21;
ISOWEEKNUM uses the ISO week-year even when it differs from the calendar year.

DATEDIF requires start <= end; units ignore ASCII case. Y and M count complete periods and YM is the complete-month remainder modulo twelve. YD ignores whole years by projecting the end onto the start year (or its next year), retaining calendar rollover at leap day. Jan 31 to Feb 28 has M=0, MD=28; Jan 31 to Mar 1 has M=1, MD=1. The corrected MD results are explicit differences from Excel, alongside native temporal outputs, literal years and strict types.

NETWORKDAYS includes both endpoints and negates a reversed interval. WORKDAY
excludes its start for a nonzero offset; zero returns the start, including a
weekend. Holiday duplicates and holidays already on weekends subtract once or
not at all. Weekend codes 1–7 select two consecutive days; 11–17 select one.
A seven-character mask is Monday-first with 1 for a weekend. All-zero masks
allow every day; all-one masks give NETWORKDAYS 0 and WORKDAY `#VALUE!`.

`calendar.rs` shares Gregorian conversion and month shifts; `day_count.rs`
shares signed conventional day counts and nonnegative Excel YEARFRAC. Basis 0
uses YEARFRAC's US February adjustment, basis 4 changes day 31 to 30, and
DAYS360 retains its distinct NASD February rule. Basis 1 divides by 365/366
for up to one apparent calendar year and by the average length of all touched
years for longer spans. Basis 2 divides actual days by 360, basis 3 by 365.
Invalid bases/week modes give `#NUM!`; malformed weekend text gives `#VALUE!`.

## Now, today and random numbers

- The app sends "now", the user's time zone offset and a random seed with each
  recalculation; the engine never reads a clock (R88, R131).
- NOW gives a datetime and TODAY a Date, in local wall-clock time with no zone
  stored, changing only on a recalculation (R58). RAND gives a Number in
  [0, 1). RANDBETWEEN gives a whole Number, bounds rounded as in Excel, and
  bottom above top gives `#NUM!`. RANDARRAY gives an Array (S6), with scalar
  counts and `whole_number` TRUE/FALSE only.
- A new seed each recalculation gives new numbers after every edit, and after
  undo, as in Excel. Within one recalculation each RAND call draws its own
  stream from the seed and its cell's position, so cells never repeat each
  other and a fixed seed repeats in tests.

### Built clock/random behavior (R207)

All five names are implemented. Rust keeps these calculation inputs, reads no wall clock or entropy, and returns native local DateTime/Date values. Neither value carries a stored time zone. The first calculation after opening a workbook receives fresh inputs the same way; its journal entry replays those inputs without counting as an edit.

An optional part-1 section follows the unchanged command section on the wire.
Existing contextless requests remain valid and reuse the last supplied inputs.
Before any are supplied, clock/random bodies return a reasoned `#NUM!`
(`missing_recalculation_context`). Malformed or out-of-calendar contexts are
refused before mutation. A failed edit does not activate its new inputs.
Questions, including trial overrides, do not consume queued future inputs.

Random draws use the supplied seed, stable numeric slot address and an owned
machine counter. Actual slice/Keep going resumptions retain it; a whole-formula
retry, including dynamic dependency or named-LAMBDA discovery, starts the same
stream again. Different calls, items and positions have separate deterministic
draws. A pure formula question does not advance a stored calculation's stream.

RANDBETWEEN's first input transforms one level; its upper bound stays scalar.
It rejects reversed original bounds, rounds the lower up and upper down, then
raises an empty rounded interval to that lower integer, following the captures:
`RANDBETWEEN(1.2,1.8)=2` and `RANDBETWEEN(-1.8,-1.2)=-1`. Empty follows
the existing numeric zero rule; Text and Boolean bounds are not converted.
Exact integer ranges use rejection sampling to avoid modulo bias. Beyond
2^53, results remain representable whole Numbers under Grid's binary64 domain.

RANDARRAY takes scalar dimensions/min/max and Boolean whole_number. Counts
truncate; zero dimensions give `#CALC!`, negative dimensions `#VALUE!`,
and R90 limits still apply. Whole-number bounds must be integral.,
min must be strictly less than max, as the
[Microsoft RANDARRAY contract](https://support.microsoft.com/en-us/excel/functions/randarray-function)
documents. Excel's captured equal-bound constant Arrays are retained as
intentional domain differences. Results stay contained until explicit SPILL.

The 85 independently captured comparisons test deterministic properties,
domains, degenerate RANDBETWEEN bounds and typed controls. They never compare
an engine draw against an unrelated sampled Excel random value. The fixture
environment supplies fixed UTC/offset/seed inputs; raw captures stay unchanged.

## TEXT and parsing

- The engine has no formatter: it asks the app for the text, and the app answers with the formatter cells are drawn with, so TEXT and a cell never disagree.
  - `TEXT(value, format)` writes the value in a format code, the same codes
    a cell's format uses: `TEXT(A1, "d mmm yyyy")` is "20 Dec 2026",
    `TEXT(0.125, "0.0%")` is "12.5%". Dates read day first (en-GB), as
    cells do.
  - `TEXT(value)` with no format writes what the cell shows: `TEXT(A1)`
    follows A1's own format, and any other value is Automatic
    (`TEXT(1234567.891)` is "1,234,567.891"). The items of a range are
    Automatic for now. Such a formula is worked out again on every
    recalculation, so a format change shows at the next one.
  - A code that is not a format for the value gives `#VALUE!` with the
    reason `bad_format`. A date or time takes only a date or time code and
    a Number only a number code. *Excel differs:* `TEXT(DATE(2026,12,20),
    "0")` is the serial number 46376 there; dates and numbers are different
    kinds here. `[Relative]` is a cell format only.
  - Text with no format is itself; TRUE and FALSE give "TRUE" and "FALSE";
    Empty gives "". *Excel differs:* Empty is 0 there. A List or Array is
    written item by item; a whole Grid, Table or Object gives `#VALUE!`.
  - `FIXED(number, [decimals], [no_commas])` rounds as ROUND does and
    writes the number with fixed decimals (2 when left out) and thousands
    separators, unless `no_commas` is TRUE. Negative decimals round left of
    the point: `FIXED(1234.567, -2)` is "1,200".
- VALUE accepts an optional sign, digits with optional "," grouping, one "."
  decimal, an exponent and a trailing "%"; anything else, dates included,
  gives `#VALUE!`. NUMBERVALUE(text, decimal_sep, group_sep) is the
  locale-safe one: `NUMBERVALUE("1.234,5", ",", ".")` is 1234.5. DATEVALUE
  accepts ISO 8601 (`2026-11-08`) and gives a Date; TIMEVALUE accepts
  `hh:mm[:ss]` and gives a Time. These are explicit conversions.
  *Excel differs:* local forms like "8/11/2026" are ambiguous and give
  `#VALUE!`; more forms can come later, each with an exact rule.
- The value may be a List (S2); separators stay scalar. A date with `&` is an
  open question.

All four parsers require Text (Empty is the existing empty Text read, which
has no valid digits/date/time). Number, Boolean and temporal inputs are not
silently converted to Text. A List/Array maps one level, preserving its kind,
dimensions and per-item errors; nested containers give `#VALUE!` at their own
positions. No result spills without explicit SPILL.

The numeric grammar permits ASCII digits, one leading sign, grouping before
the decimal point, one decimal point, an optional signed exponent, and one
trailing percent sign. Surrounding ordinary spaces are ignored. VALUE uses
"." and ","; absent optional NUMBERVALUE separators use those same fixed defaults.
An explicit separator uses its first Unicode scalar character; empty Text,
explicitly omitted separators and equal separators are invalid. VALUE validates
an initial group of one to three digits followed by three-digit comma groups,
with leading zeros allowed. NUMBERVALUE ignores group sizes before the decimal,
as documented. Explicit separator characters take precedence over their usual
sign, percent, exponent or whitespace roles. Unsupported syntax and nonfinite parsed
results give `#VALUE!`. Percent scaling moves the decimal before conversion,
so a finite result such as VALUE("1e310%") does not overflow prematurely.
*Excel differs:* a space between the number and its percent sign ("5 %") gives
`#VALUE!` here; Excel accepts it.

DATEVALUE uses a zero-padded four-digit year and two-digit month/day, and
validates Gregorian dates in years 1–9999 without DATE-style rollover or the
Excel 1900 leap-day fiction. TIMEVALUE uses two-digit 00–23 hours and 00–59
minutes/seconds, with seconds optional. Native Date results use epoch days;
native Time results use milliseconds since midnight. Local month/day forms,
AM/PM, date-time strings and zone suffixes are not accepted.

## References

- **INDEX** given a reference gives a reference, tracked in the dependency
  graph like a typed one: `=SUM(A1:INDEX(A:A, 10))`. Given a List or Array
  value it gives the value: `INDEX(Months, 3)` is `Months[3]`. Row or column
  0 means the whole column or row; out of range gives `#REF!`. Positions are
  scalar (S2). The engine designs the reference-returning API on R148.
- **Positions count within the block**, from its own A1: ROW(B5) is 5 and
  COLUMN(B5) 2. ROW() and COLUMN() give the calling cell's position; outside a
  Grid cell (a block property, a form field) they give `#VALUE!` with a reason.
  ROWS and COLUMNS count a reference, a List (one column) or an Array.
- **ADDRESS** gives Text like `"$A$1"`. `abs_num` stays 1–4 (S5); the 5th
  parameter is the block name, quoted as the formula printer quotes names
  (`ADDRESS(1,1,1,TRUE,"Sales")` gives `"Sales!$A$1"`); `a1` takes only
  TRUE/FALSE, and FALSE gives `#VALUE!`, since Grid has no R1C1 syntax.
- AREAS gives 1 for any reference (no multi-area references) and `#VALUE!` for
  a value; it stays for imported files. FORMULATEXT gives the cell's formula
  as the engine's printer writes it, or `#N/A`. TRIMRANGE drops empty outer
  rows and columns, `trim_rows` and `trim_cols` 0–3 (S5). OFFSET and INDIRECT
  stay excluded.

### Built (2026-11-13, R209/R216)

All nine functions have bodies, editor help, authored Excel capture inputs,
and byte-API tests. ROW and COLUMN give a scalar for one position, or an
Array along their axis for a multi-cell reference. Row/column positions
truncate fractions; Number settings remain scalar and strongly typed.
FORMULATEXT maps the supported reference geometry to printed formula text or
`#N/A` without reading cell values, and gives a scalar for a single slot.
Renaming a Name refreshes affected cached formula text, including undo/redo.
An error supplied by a calculated argument passes through with its original
origin and reason; a successful reference's contents stay unread for inspection.
TRIMRANGE's 0–3 modes mean neither, leading, trailing and both edges; Empty
Text, zero, FALSE and errors are present. An entirely Empty trimmed range
gives `#REF!`, matching the fresh Excel captures under S7. A no-trim request
keeps even an Empty reference.

Reference results live only on the evaluator's resumable stack, in local
bindings, and in call arguments. They never become stored values or new wire
kinds. `Call::reference` resolves an argument without reading its cells;
`return_reference` returns that location. Existing positional and reduction
readers consume it. `Positional::source_address` exposes stored position
metadata before a value is read, including Empty slots.

The graph keeps source references filed for edits, line shifts and names.
Normal evaluation discovers actual value reads, records newly selected edges,
and retries after ordering them before publishing a value. It never evaluates
speculatively during graph ordering. Read discovery pauses and resumes with
the formula, so the normal guard and Stop operation still apply. Scalar IF,
LET and directly invoked LAMBDA preserve references; MAP passes values.

ADDRESS's A1-only syntax, strict controls, Empty preservation and formula
printer spelling remain documented differences beside unchanged raw Excel
results. Results stay contained until outermost SPILL.

## SUBTOTAL and AGGREGATE

- A row hidden by a Table filter is skipped by every SUBTOTAL and AGGREGATE
  code. Grid has no manually hidden rows, so codes 1–11 and 101–111 give the
  same answer today; when manual hiding exists, 101–111 skip those rows too,
  as in Excel. On a Grid block nothing is hidden, so SUBTOTAL equals the plain
  function. SUM still sees every row.
- `function_num` keeps Excel's numbers (S5): 1 AVERAGE, 2 COUNT, 3 COUNTA,
  4 MAX, 5 MIN, 6 PRODUCT, 7 STDEV.S, 8 STDEV.P, 9 SUM, 10 VAR.S, 11 VAR.P,
  and AGGREGATE's 12–19 (MEDIAN, MODE.SNGL, LARGE, SMALL, PERCENTILE.INC,
  QUARTILE.INC, PERCENTILE.EXC, QUARTILE.EXC). Each follows its function's
  contract. AGGREGATE's `options` stays 0–7, a typed way to
  skip errors, hidden rows and nested totals; its `k` is scalar (S2).
- A SUBTOTAL or AGGREGATE cell inside the range is skipped, so totals don't
  double count. One Number each; Table total rows will use `SUBTOTAL(109, …)`.

Implemented. Function and option controls truncate to their
documented integer modes. SUBTOTAL accepts 1–11 and 101–111. AGGREGATE accepts
1–19; its options 0–3 exclude nested totals, 4–7 include them, and 2/3/6/7
ignore Error values. All options exclude Table-filtered rows. Unlike Excel,
AGGREGATE options 0/2/4/6 (include hidden rows) still skip Table-filtered
rows. Codes 14–19
take exactly one dataset and a scalar rank, percentile or quartile setting;
the other codes combine their immediate datasets. Data follows the selected
function's typing and Empty contract, including typed COUNT/COUNTA.

Stored source positions are examined before reading their values, including
positions in a sparse Grid or a drawn spill. A hidden or excluded total cell
does not become a value dependency or create a false cycle. Formula metadata,
filter definitions, and filter-field values remain dependencies, so editing
filters, replacing a nested total, and undo/redo recalculate the answer.
Called built-in aliases in LET retain the nested-total classification;
merely mentioning or keeping a function value does not exclude its cell.
Selected items are then passed to the existing statistic through the normal
owned evaluation machine. No statistical algorithm is copied into these
functions, and no new value or wire kind is introduced.

## Regular expressions

- Use the pure Rust `regex` matcher for wasm. Report the wasm size. Above about
  300 KB, measure `regex-lite` before choosing.
- *Excel differs:* Excel uses PCRE2. Look-behind, look-ahead and
  back-references give `#VALUE!` with a reason naming the feature; the
  captured cases are recorded (S7). The captures also cover classes, anchors,
  groups, alternation, quantifiers and Unicode.
- The text may be a List (S2); pattern and replacement are scalar.
  `case_sensitivity` stays 0/1 (0 case-sensitive) and REGEXEXTRACT's
  `return_mode` 0/1/2 (S5). Replacements use `$1` and `${name}`.
- REGEXTEST gives TRUE or FALSE and REGEXREPLACE Text. REGEXEXTRACT mode 0
  gives the first match or `#N/A`; modes 1 (all matches) and 2 (the groups)
  give a List (S6). A bad pattern gives `#VALUE!`.

REGEXEXTRACT mode 2 keeps unmatched groups as `#N/A` and empty groups as empty
Text. It gives `#VALUE!` when the pattern has no groups. REGEXREPLACE defaults
to occurrence 0 (all), counts negative occurrences from the end, and leaves
the source unchanged when that occurrence is absent. Use `$$` for a literal
dollar, and `$0` for the entire match.

Excel's PCRE2 also lets `$` match before a final newline and can retry for
a nonempty match at the same position after an empty match. Grid uses Rust's
end anchor and advances one Unicode scalar after an empty match. Captures
preserve these Excel results and record Grid's outputs alongside them.

One regex search is linear in the input length for a fixed pattern. Finding
successive matches can rescan the suffix. A standalone greedy repetition of
one character or a character class ends at its first nonmatching character.
Grid limits patterns to 8 KiB in source and 512 KiB in compiled size. One call
shares a 64 MiB work and output budget, with scans weighted by matcher size
and explicit capture work. Going over a limit gives `#VALUE!`.
[Rust regex search guarantees](https://docs.rs/regex/1.13.2/regex/#untrusted-input).

## Statistical distributions

- The kernels (incomplete gamma and beta, erf and erfc, Bessel, inverse
  solvers) are written by hand from published algorithms, sources noted in
  comments. A crate such as `statrs` would differ from Excel in the last
  digits with no way to fix them.
- The first parameter (x, probability or z) may be a List (S2):
  `NORM.DIST([1,2,3], 0, 1, TRUE)` gives three values; means, deviations and
  degrees of freedom are scalar. `cumulative` takes only TRUE/FALSE (S5;
  Excel also accepts 1/0, which an importer rewrites). `tails` (1/2) and the
  test `type` (1–3) stay numbered modes. T.TEST, F.TEST, CHISQ.TEST and Z.TEST
  read their data whole (S3); T.TEST type 1 and PROB pair by position (S4).
  BESSEL's order is truncated.
- Older names (BETADIST through ZTEST) give exactly their new names' answers,
  as the older function names, with the old parameter order.
- Answers match the captures to Excel's 15 significant digits; remaining
  differences are recorded (S7). Domain errors give `#NUM!`, bad types
  `#VALUE!`.

## Regression and forecasting

- LINEST, LOGEST, TREND and GROWTH use the matrix functions' LU routine, and LINEST's
  statistics report standard errors, F and degrees of freedom for tests
  with the distribution functions. known_y and known_x are read row by
  row; known_x may have several columns; row counts must match, or `#N/A`. A
  row with an Empty anywhere is skipped (S4); Text or TRUE gives `#VALUE!`
  (S1). `const` and `stats` take only TRUE/FALSE. LINEST and LOGEST give an
  Array (1 row, or 5 with stats). TREND and GROWTH's new_x is the asked value
  (S2). One predictor preserves the kind and size of new_x. With several
  predictors, new_x must have one column for each predictor and produces
  one prediction per row in a one-column Array. An error in one
  prediction row stays in the corresponding output position. Collinear x
  columns follow the captures: a dropped column gets 0.
- FORECAST.ETS,.CONFINT,.SEASONALITY and.STAT: the timeline is Dates or
  Numbers, one kind, evenly spaced after sorting, else `#NUM!`.
  `seasonality`, `data_completion` (0/1) and `aggregation` (1–7) stay
  numbered modes; the target date is the asked value. Microsoft doesn't
  publish the full algorithm, so match the captures as closely as the
  published AAA ETS method allows and record the rest (S7), without tuning
  constants to single cases. ETS is the lowest priority here.

The implementation uses compensated, scaled least squares. An exact fit
has no finite F statistic. ETS uses additive innovations, least-squares
initial states and a bounded gain fit. Intervals use the distribution functions Normal
quantile and require a confidence level strictly between 0 and 1.

## Bonds and securities

- Settlement, maturity, issue and coupon dates must be real Dates (R88); a
  Number gives `#VALUE!`, as the date functions. COUPNCD and COUPPCD give a Date (Excel
  returns a serial); everything else gives a Number.
- `basis` 0–4 uses the date functions' day counts; `frequency` is 1, 2 or 4, else
  `#NUM!`. YIELD and the ODD*YIELD functions use the financial functions' root finder, with
  the same rule on Excel's failures (S7).
- The first parameter may be a List (S2). Errors follow the captures
  (settlement on or after maturity gives `#NUM!`); capture all five bases.

### Built bond/security behavior (R214)

All 28 bond and security names are implemented. Dates use the date functions' strict Date and
DateTime reader, with years 1–9999; later controls stay scalar and typed.
Only the first input maps Lists/Arrays one level, preserving kind, shape,
item errors and error provenance. COUPNCD/COUPPCD return native Dates. All
other results are Numbers and remain contained until explicit SPILL.

Frequency truncates toward zero to 1, 2 or 4; basis truncates to 0–4, with
negative supplied bases rejected. AMORLINC/AMORDEGRC support bases 0/1/3/4.
ACCRINT's calc_method accepts Boolean only (default TRUE), and par defaults
to 1000 when omitted; ACCRINTM's optional par also defaults to 1000. Numeric
Empty follows the existing numeric reader; dates never coerce Empty or serials.

Coupon dates stay anchored to maturity (or the first/last coupon for odd
periods), retaining the original day or month end across February. Basis 0
remaining coupon days are the normal period less accrued days; basis 4 uses
European conventional days. Regular price and duration use the fraction of
the period not yet accrued. The single-coupon YIELD formula uses its documented
direct settlement-to-redemption day count and actual period length on actual
bases; its simple-interest convention can therefore differ from PRICE's
single-coupon convention. Short/long odd coupons split into quasi-coupons.
Full coupon cash payments count as one, while accrued partial-day fractions
use the selected basis. ODDL functions use actual quasi-period lengths for
all actual-day bases. Simple discount functions share YEARFRAC; PRICEMAT and
YIELDMAT use one issue-to-settlement annual denominator. Treasury bills allow
at most one calendar year; TBILLEQ uses semiannual equivalence past 182 days.

YIELD and the odd yields share the existing real-domain rate solver. Verified
Excel convergence failures and early termination are recorded with independent
70-digit inversions. Grid also corrects three COUPDAYS actual-period bugs,
ACCRINT's documented FALSE method after first_interest, an actual/actual
accrual denominator, and AMORDEGRC's documented asset-life
constraints. Its six-year decimal-rate difference comes from Grid's preserved
input precision. Its legacy 50%/100% final payments may cross salvage before stopping,
as the published function defines. No captured Excel answer is replaced.

Rounded AMORDEGRC recurrence is bounded to 4096 period updates. Periods past
the asset life, exhausted depreciation and stable rounded balances stop early;
an unresolved recurrence gives `#NUM!`. AMORLINC uses a closed form even for
enormous numeric period controls.

## Complex numbers

- Complex numbers are Text, as in Excel (`"3+4i"`), with no new value kind. A
  Number is accepted too, since a real number is a complex number; TRUE/FALSE
  give `#VALUE!`. The suffix is `i` or `j`; mixing them gives `#VALUE!`, and
  text that doesn't parse gives `#NUM!`.
- One parser and one printer, written once; the printer writes up to 15
  significant digits.
- The first parameter may be a List (S2); IMSUM and IMPRODUCT take every item
  of every argument (S3); IMPOWER's power and COMPLEX's later parts are
  scalar.

### Implementation (R215)

All 26 functions use a single complex Text parser and 15-significant-digit
printer. The parser accepts decimal and exponent coefficients, optional
unit coefficients (`i`, `-j`), and ASCII spaces around coefficients/signs.
Spaces do not join digits, and the suffix is case-sensitive. A missing
suffix denotes a real value; a specified suffix remains significant for
the mixed-i/j check even when its imaginary coefficient is zero.

The scalar results of IMREAL, IMAGINARY, IMABS and IMARGUMENT are Numbers;
the remaining functions return Text. IMARGUMENT of zero gives `#DIV/0!`;
division by zero, logarithms of zero, and zero raised to a nonpositive
power give `#NUM!`. Principal roots, logarithms and powers use arguments
in (-pi, pi], with zero imaginary coefficients canonicalized to positive
zero. Empty is zero for a scalar input and ignored by the two reductions.
An empty reduction gives Text `"0"`; an explicitly omitted required input
gives `#N/A`.

Cartesian roots and scaled logarithms avoid squaring a large or tiny
magnitude. Scaled division and reciprocal trigonometric functions retain
representable results, including subnormal coefficients; a genuinely
overflowing coefficient gives `#NUM!`. Exact-axis roots and powers do not
add a spurious real or imaginary coefficient from an approximate pi.
These mathematical corrections, Grid's f64 input precision,
and ordinary last-digit differences are recorded separately from raw
Excel data in the complex fixture adapters.

### Implementation and numerical accuracy (R212)

All 53 modern functions and 28 older names run through the standard formula table. The numerical facade in distribution_math supplies direct normal/t tails, incomplete gamma/beta and bracketed inverse solvers to other engine functions. Tests use whole numeric data, and paired tests retain positions until Empty pairs are removed. Settings are scalar and cumulative is strictly Boolean.

Kernels are original implementations of published NIST DLMF formulas: gamma series/continued fractions (8.7, 8.9), incomplete beta (8.17), Stirling/reflection (5.11, 5.5), Bessel series/integrals/recurrences (10.2, 10.9, 10.29, 10.32), and asymptotic expansions (10.17, 10.19, 10.40, 10.41). Large-order coefficients are generated from the Debye polynomial recurrence. Displacing the Fourier contour damps the turning-point integrals without imposing a valid-input argument cutoff. No third-party implementation code or numerical crate is incorporated.

Excel's Bessel routines use older approximations and may differ substantially (BESSELI(100,2) by about 0.05%)., independently verified mathematical answers are preserved. Direct tails also retain representable probabilities that Excel loses through subtraction or solver limits. Authored cases and recorded differences live in distribution-cases.ts and distribution-differences.ts; the raw Excel oracle is never edited to fit a kernel.

Independent audit evidence: mpmath 1.3.0 (75-digit oracle generation; 50-digit direct Bessel checks) verified 456 scalar probes through order 1000. Thirty-six probes through order 100,000,000 used 75-digit DLMF Debye expansions away from the turning point and independent adaptive quadrature of the defining integral at it; J/Y relative error stayed below 9e-16 on these probes. SciPy 1.16.3 AMOS served as an additional cross-check, with its own underflow and phase-loss limits checked against the high-precision references. Audit packages are local tools only, never engine dependencies. Native regression constants and distribution-mathematics.ts preserve the independent oracles; this is measured coverage, not a universal error guarantee.
