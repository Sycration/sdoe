# sdoe engine API

The engine (`sdoe-core`) holds the project data, the undo history and every
calculation. Frontends send it commands: a method name plus a JSON object of
parameters. The engine has no file system access. Commands take and return
text (project JSON, CSV, HTML), and the caller reads and writes the files.

- [Calling the engine](#calling-the-engine)
- [Common conventions](#common-conventions)
- [Project](#project)
- [Sheets](#sheets)
- [Runs, factors and responses](#runs-factors-and-responses)
- [Conditional factors](#conditional-factors)
- [Design](#design)
- [Models](#models)
- [Analysis](#analysis)
- [Evaluation](#evaluation)
- [Optimisation](#optimisation)
- [Import and export](#import-and-export)
- [Plot format](#plot-format)
- [Project file format](#project-file-format)

## Calling the engine

### C

```c
#include "sdoe.h"
SdoeEngine *e = sdoe_engine_new();
char *r = sdoe_call(e, "project.example", "{\"name\":\"reactor\"}");
sdoe_string_free(r);
r = sdoe_call(e, "analysis.fit", "{\"response\":\"6\"}");   /* JSON result */
sdoe_string_free(r);
sdoe_engine_free(e);
```

```sh
cc demo.c -Iinclude -Ltarget/release -lsdoe
```

| Function | Description |
|---|---|
| `SdoeEngine *sdoe_engine_new(void)` | Creates an engine with an empty project. |
| `void sdoe_engine_free(SdoeEngine *)` | Destroys an engine. `NULL` is ignored. |
| `char *sdoe_call(SdoeEngine *, const char *method, const char *params_json)` | Runs a command. `params_json` may be `NULL` or `""` for no parameters. Returns a newly allocated UTF-8 JSON string. |
| `SdoeEngine *sdoe_engine_snapshot(SdoeEngine *)` | Copies an engine without its undo/redo history, so that a long command can run on the copy while the original stays available to other threads. Commands run on the copy as on the original, except `edit.undo` and `edit.redo`. Free the copy with `sdoe_engine_free` or pass it to `sdoe_engine_adopt`. |
| `char *sdoe_engine_adopt(SdoeEngine *engine, SdoeEngine *snapshot)` | Takes the changes made on `snapshot` (project and its undo entries, design preview, saved state) back into `engine` and frees `snapshot`. Returns `{"ok":true}`, or `{"ok":false,"error":...}` with `engine` unchanged when both changed the project. |
| `void sdoe_engine_cancel(SdoeEngine *)` | Cancels the command running on the engine; callable from any thread while `sdoe_call` runs, and returns at once. With no command running, the next one is cancelled. The cancelled call returns `{"ok":false,"error":"cancelled"}` and leaves the engine unchanged; a command that already completed its change succeeds. The long computations (optimal and fractional design searches, Latin hypercube iterations, the sample-size search, response optimisation) stop at their next checkpoint. Not usable in the WebAssembly build, where commands run on the calling thread. |
| `void sdoe_string_free(char *)` | Releases a string returned by `sdoe_call`, `sdoe_engine_adopt` or `sdoe_version`. |
| `char *sdoe_version(void)` | Library version, e.g. `"0.1.0"`. |

Calls on one engine are serialised internally.

### JavaScript (WebAssembly)

```js
import { init, Engine } from "./sdoe.js";
await init();                       // loads sdoe.wasm next to sdoe.js
const e = new Engine();
e.call("project.example", { name: "reactor" });
const fit = e.call("analysis.fit", { response: "6" });
if (fit.ok) console.log(fit.result.stats);
e.free();
```

The module runs in browsers, Node.js 18+, Deno and workers. `sdoe.wasm`
has no imports. `sdoe.d.ts` contains the TypeScript definitions.

| Function | Description |
|---|---|
| `init(source?)` | Loads the WebAssembly module; returns a promise. Without `source`, it loads `sdoe.wasm` from the directory of `sdoe.js` (with `fetch`, or from the file system in Node.js). `source` may be a URL or path string, a `URL`, a `Response` (or a promise of one), the module bytes or a `WebAssembly.Module`. Further calls return the same promise. |
| `initSync(bytes)` | Loads the module synchronously from its bytes or a `WebAssembly.Module`. |
| `version()` | Library version, e.g. `"0.1.0"`. |
| `new Engine()` | Creates an engine with an empty project. Requires `init()`. |
| `engine.call(method, params?)` | Runs a command. `params` is an object or JSON text and may be omitted. Returns the parsed reply. |
| `engine.callJson(method, paramsJson?)` | Same with JSON text in and out. |
| `engine.free()` | Destroys the engine; further calls throw. Engines are also freed after garbage collection, and `using e = new Engine()` frees at the end of the block. |

Each engine has its own project. A Rust panic stops the WebAssembly instance
in an unknown state: the call returns `{"ok":false,"error":"internal error …"}`,
the instance and its engines are dropped, and `init()` loads a new instance.

### Rust

`sdoe::Engine::call(&mut self, method, params) -> String` takes and returns
the same JSON. `Engine::dispatch(method, &Map)` returns the result as a
`Result<serde_json::Value, String>`. The typed modules (`design`, `model`,
`optimize`, `condition`, …) are public as well.

### Replies

```json
{"ok": true, "result": <value>, "changed": <bool>, "revision": <n>}
{"ok": false, "error": "<message>"}
```

`changed` is true when the command changed the project data. `revision`
increases with every change, including undo and redo. Parameters that are not
a JSON object produce an error.

## Common conventions

- **Ids.** Factors and responses are referred to by id, given as a string
  (`"6"`) in parameters and results. `factors.list` and `responses.list` list
  them. A response id that does not exist is an error (`unknown response`).
- **Indices.** Row, column and other index parameters are non-negative
  integers (a JSON number or a decimal string). A negative, fractional or
  non-finite number, or one above 2^53 - 1, is an error. The same holds for
  every entry of `rows` arrays; `import.apply` needs a text entry for each
  `mapping` element.
- **Values.** Factor values are text in actual units: numbers (`"12.5"`,
  `"1e-3"`) or categorical level names (case-insensitive).
- **Points.** Point parameters (`values`, `env`) are objects
  `{factor_id: text}`. Factors left out of the object, or given as empty
  text, are set to their centre: the midpoint of continuous factors, the level
  nearest the midpoint for discrete factors, an equal share for mixture
  components, and the first level for categorical factors.
- **Tables** are objects
  `{columns: [..], rows: [[..]], tags: [..], emphasis: [..], numeric: [bool..]}`.
  `tags` holds one string per row for frontend actions (e.g. the model term
  of a row). `emphasis` holds one entry per row: `""`, `good`, `bad`, `muted`
  or `strong`.
- **Undo.** Every command that changes the project adds an undo step. A
  failed command makes no change to the project.

## Project

| Method | Parameters | Result |
|---|---|---|
| `app.version` | — | Version string. |
| `project.new` | — | Empty project; clears undo/redo and the design preview. |
| `project.open` | `text`: project file text | Loads the project; clears undo/redo and the design preview. |
| `project.save` | — | `{text}`: project file text (see [Project file format](#project-file-format)). |
| `project.mark_saved` | — | Records the current project as the saved state and clears the unsaved-changes flag. |
| `project.state` | — | See below. |
| `project.set` | `title`, `notes`, `mixture_total` (number > 0); all optional | Sets the given fields. A `mixture_total` that is not a number is an error. |
| `project.example` | `name`: `reactor` (default) or `blend` | Loads an example project. |
| `edit.undo` | — | Error `nothing to undo` when the history is empty. |
| `edit.redo` | — | Error `nothing to redo` when nothing was undone. |

`project.state` returns:

| Key | Meaning |
|---|---|
| `title`, `notes` | Project text. |
| `dirty` | The project differs from the state last loaded (`new`, `open`, `example`) or marked saved. Undo or redo back to that state clears it. |
| `can_undo`, `can_redo` | History state. |
| `revision` | Change counter. |
| `epoch` | Increases when a different project is loaded (`new`, `open`, `example`). |
| `factors`, `responses`, `runs`, `done` | Counts (`done`: runs with status Done). |
| `mixture_total` | Total of the mixture components (default 1). |
| `has_mixture`, `has_env` | The project has mixture components / environmental factors. |
| `constraints` | Number of constraints. |
| `design` | `{method, notes}` of the last applied design, or `null`. |

## Sheets

Four spreadsheet views of the project: `factors`, `responses`, `runs` and
`constraints`. Each sheet ends with an empty placeholder row; typing into it
adds an entry.

| Method | Parameters | Result |
|---|---|---|
| `sheet.get` | `sheet` | Sheet (see below). |
| `sheet.set` | `sheet`, `row`, `col`, `text` | Sets one cell from text. `row` is a zero-based index of an entry or the empty placeholder row after the last entry (which adds an entry); a larger `row` is an error. |
| `sheet.paste` | `sheet`, `row`, `col`, `text` | Pastes delimited text from the given cell onward, adding rows as needed. Returns `{errors: [..]}` for cells that could not be set. The delimiter is a tab if the text contains one, otherwise `;`, otherwise `,` for multi-line text. |
| `sheet.clear` | `sheet`, `top`, `left`, `bottom`, `right` | Clears the cells of the rectangle in one change. The empty row, read-only cells and cells that need a value keep their contents. |
| `sheet.copy` | `sheet`, `top`, `left`, `bottom`, `right`, `header` (default false) | `{text}`: tab-separated cell texts; `header` adds the column titles. |
| `sheet.insert_row` | `sheet`, `row` | Inserts a new entry at `row`. |
| `sheet.delete_rows` | `sheet`, `rows`: array of row indices | Deletes entries. Deleting a factor also removes its run values, the model terms that contain it, its optimisation settings and conditions that refer to it. Deleting a response removes its values and model. |

A sheet is `{columns, rows, placeholder}`:

- `columns[]`: `{title, kind, tip, editor, choices, numeric}`
  - `kind`: `meta`, `factor`, `noise`, `env`, `block`, `response`, `text`
  - `editor`: `text`, `choice` (fixed list in `choices`), `combo` (list with
    free entry), `none`
- `rows[][]`: `{text, state, editable}`
  - `state`: `normal`, `readonly`, `needed` (value to enter), `warn` (outside
    the factor range, or a factor of a constraint the run breaks), `excluded`
    (excluded run), `placeholder`, `error`
    (value is not a level), `inactive` (conditional factor that does not
    apply in this run)
- `placeholder`: the last row is the empty row for new entries.

### Factors sheet

| Col | Title | Input |
|---|---|---|
| 0 | Symbol | Starts with a letter; letters, digits and `_`; unique (case-insensitive). Used in formulas and conditions. |
| 1 | Name | Not empty. Typing a name in the placeholder row creates a factor. |
| 2 | Units | Free text. |
| 3 | Type | `Continuous`, `Discrete`, `Categorical` or `Mixture` (a prefix is enough). Run values are converted; model terms and conditions that no longer fit are removed. |
| 4 | Role | `Controlled`, `Noise`, `Environmental`, `Block` or `Whole plot` (a prefix is enough). A role other than Controlled or Noise clears Changes. |
| 5 | Low | Continuous and mixture factors only; below High. |
| 6 | High | Continuous and mixture factors only; above Low. |
| 7 | Levels | Discrete: at least two numbers separated by `,` `;` spaces or tabs. Categorical: at least two names separated by `,` `;` or tabs. With the same number of categorical levels, levels are renamed in place (in runs and conditions). |
| 8 | Condition | See [Conditional factors](#conditional-factors). Empty: the factor always applies. Not available for block and whole-plot factors and mixture components. |
| 9 | Changes | `Easy` (default) or `Hard` (a prefix is enough): hard-to-change factors stay constant within the whole plots of `split_plot` designs. Controlled and noise factors that are not mixture components only. |

New factors are continuous on [-1, 1], controlled, with the next free symbol
(A–Z without I and O, then AA, AB, …).

Roles:

- *Controlled*: set in the experiment and in production.
- *Noise*: set in the experiment, random in production (robust design).
- *Environmental*: cannot be set; measured at every run and modelled as a
  covariate. Unknown categorical or discrete values entered for an
  environmental factor (in the Runs sheet or by import) extend its level
  list; for other roles they are rejected (import leaves the cell empty).
- *Block*: grouping of runs, created by blocked designs.
- *Whole plot*: the whole plot of each run of a split-plot experiment,
  created by `split_plot` designs. Not a model term: formulas with it are
  errors and presets leave it out; models of a project with a whole-plot
  factor are mixed models with a random intercept per whole plot (see
  `analysis.fit`).

### Responses sheet

| Col | Title | Input |
|---|---|---|
| 0 | Name | Not empty. Typing a name in the placeholder row creates a response. |
| 1 | Units | Free text. |
| 2 | Goal | `None`, `Maximize`, `Minimize`, `Target`, `In range`. |
| 3 | Lower | Lower acceptable value (empty: observed minimum). |
| 4 | Target | Used with goal Target. |
| 5 | Upper | Upper acceptable value (empty: observed maximum). |
| 6 | Weight | Desirability shape, 0.1–10 (default 1): below 1 lenient, above 1 strict. |
| 7 | Importance | 1–5 (default 3). |
| 8 | Formula | Formula of a derived response (see [Expressions](#expressions)); empty for a measured response. A formula that does not parse, names a missing column or uses its own values is rejected. |

The runs sheet shows the values of a derived response as read-only cells
(editor `none`); `sheet.set` on them fails.

### Runs sheet

| Col | Title | Input |
|---|---|---|
| 0 | Run | Run order (read-only). |
| 1 | Std | Standard order (read-only). |
| 2 | Type | Point type, e.g. `factorial`, `axial`, `center`, `optimal`, `added` (read-only). |
| 3 | Status | `Planned`, `Done`, `Excluded`. Excluded runs are left out of all analyses. |
| 4 … | one column per factor | Value in actual units; empty for a missing value. |
| … | one column per response | Measured value. Entering a value sets a Planned run to Done. |
| last | Note | Free text. |

Typing in the placeholder row adds a run with point type `added`.

### Constraints sheet

| Col | Title | Input |
|---|---|---|
| 0 | Constraint | See [Constraints](#constraints). Typing in the placeholder row adds a constraint; empty text removes it. |
| 1 | Type | `Linear` or `Excluded combination` (read-only). |
| 2 | Runs breaking it | Number of runs (not excluded) that break the constraint (read-only; state `warn` when above 0). |

`sheet.insert_row` is an error on this sheet.

## Constraints

Constraints restrict the region of the controlled and noise factors.

| Kind | Text | Meaning |
|---|---|---|
| Linear | `2*A + B <= 10`, `Temperature + 4*Pressure <= 260`, `A + 5 >= B` | Linear expressions of continuous, discrete and mixture factors in actual units on both sides of `<=` or `>=` (`<`, `>`, `≤`, `≥` accepted). A term is a number, a factor, or a number times a factor (`2*A`, `2 A`). Shown with the terms on the left. |
| Excluded combination | `not (M = Air and N = 3)`, `not C = Ni & T < 150` | Settings where every clause holds are excluded. Clauses as in [conditional factors](#conditional-factors), joined by `and` or `&`. |

Errors: an unknown factor, an environmental or block factor, a categorical
factor in a linear constraint, a product of two factors, no factor, `=`, a
chain such as `0 <= A + B <= 1`, a linear constraint that no setting or
every setting within the factor ranges satisfies, and clause errors.
Constraints are stored by factor id and follow renames of symbols and of
categorical levels. They are removed with their factors, and when a change
of type, levels or role makes them invalid.

Effects:

- `design.preview`: `optimal` and `extreme_vertices` designs, `design.next_run`
  and `optimize.run` keep every point inside the region. The other methods
  leave out generated runs that break a constraint, with a note; when no run
  is left, the preview is an error.
- `evaluate.run`: prediction variance, `fds` and G-efficiency over the
  feasible region; a warning lists the runs that break a constraint.
- `optimize.run`: an error `no setting satisfies the constraints …` when no
  setting inside the region is found.
- `export.report`: a table of the constraints.

## Runs, factors and responses

| Method | Parameters | Result |
|---|---|---|
| `runs.randomize` | `seed` (optional) | Random run order (within blocks; the runs of a whole plot stay together, with the whole plots and the runs within each in random order). |
| `runs.sort` | `by`: a column key (default `run`), or a list of column keys or `{column, descending}` objects; `descending` (default false) for keys given as text | Sorts the runs (stable). Numbers by value, categorical values by level order, other text alphabetically, missing values last. |
| `runs.select` | `where`: condition text ([Expressions](#expressions)) | `{rows}`: indices of the runs that satisfy the condition (any status). |
| `runs.distinct` | `column`: column key | `{values: [{value, count}]}`: the distinct values in sort order with their numbers of runs; a categorical factor also lists its levels without runs (count 0). |
| `runs.recode` | `column`: factor or response key, `map`: `[[from, to], …]` (or an object from → to) | Categorical factor: renames levels, or merges a level into another one (at least two must remain); conditions and constraints follow. Numeric column: replaces values; an empty or null `to` clears the cells. Derived responses cannot be recoded. `{changed}`: cells changed. |
| `runs.set_status` | `rows`: array of row indices, `status`: `Planned`, `Done`, `Validation`, `Test` or `Excluded` | Sets the status. Validation and Test runs are left out of the fits and predicted by them. |
| `runs.validation_split` | `validation`, `test`: fractions (default 0), `seed` (default 1) | Of the runs with the status Done, Validation or Test, round(fraction × runs) become Validation and Test runs at random, the others Done; planned and excluded runs keep their status. `{validation, test}`: the numbers of runs. |
| `factors.list` | — | `[{id, symbol, name, units, kind, role, numeric, categorical, low, high, levels, center, condition}]`. `kind`: `Continuous`, `Discrete`, `Categorical`, `Mixture`. `levels`: level texts of discrete and categorical factors. `center`: centre value as text. `condition`: condition text (empty when unconditional). |
| `responses.list` | — | `[{id, name, units, goal, count}]`. `count`: runs with a value. |

Column keys: `factor:<id>`, `response:<id>`, `run`, `std`, `type`, `status`.

### Expressions

Formulas of derived responses and the conditions of `runs.select` and
`explore.*` share one syntax:

- columns: a factor symbol, a factor or response name, or `Run`, `Std`,
  `Type`, `Status` (matching ignores case when there is no exact match);
  names with spaces or operator characters in `"…"`, `` `…` `` or `[…]`;
- numbers, and text in single quotes; a bare word that names no column is
  text, so `M = Freeze` compares with the level Freeze;
- `+ - * / ^`, parentheses, comparisons `= != <> < <= > >=` (`==`
  also), `and`/`&&`, `or`/`||`, `not`/`!`;
- functions `ln`, `log` (natural), `log10`, `log2`, `exp`, `sqrt`, `abs`,
  `round(x[, digits])`, `pow(x, y)`, `min(…)`, `max(…)`, `mean(…)`, `sum(…)`,
  `if(condition, a, b)`.

Comparisons are numeric when both sides read as numbers and otherwise
compare text (`=` and `!=` without regard to case). Arithmetic with a
missing value is missing; a comparison with a missing value is false. A
result that is not finite is missing. The values of derived responses are
recomputed after every change of the project and when a project is opened.

## Exploration

The runs are those not excluded (all with `excluded: true`), limited by the
condition `where` when given. Columns are column keys of factors and
responses.

| Method | Parameters | Result |
|---|---|---|
| `explore.columns` | — | `[{key, name, kind, categorical}]`: the factors, then the responses. `kind`: `factor` or `response`. |
| `explore.summary` | `excluded`, `where` | `{table}`: per column N, Missing, Mean, SD, Min, Median, Max, Levels (categorical: the number of levels and the most frequent one). Row tags are the column keys; rows with missing values have the emphasis `bad`. |
| `explore.plot` | `kind`, `excluded`, `where`, and by kind: | |
| | `distribution`: `column` | Numeric: `{plots: [histogram, normal quantile plot], table}` with N, Missing, Mean, SD, SE of mean, Min, quartiles (type 7), Max, Skewness (G1), Excess kurtosis (G2). Categorical: `{plots: [bar chart], table}` of the counts per level. |
| | `box`: `column` (numeric), `by` (optional: categorical, or numeric with at most 12 distinct values) | `{plots: [box plot], table}`: per group N, Mean, SD, Min, quartiles, Max. Boxes and whiskers are `segments` series, outliers and means `points`. |
| | `scatter_matrix`: `columns` (2–8; default the first 6 columns) | `{plots, size}`: `size`² plots, row-major; plot (i, j) has column j across and column i up; the diagonal holds the histogram as a `band` series on the column's own scale. |
| | `correlation`: `columns` (numeric ones are used, at least 2) | `{plots: [matrix heat map with labels], table}`: Pearson r of every pair from the runs where both have values, with N and the p-value of r = 0. |

## Quality tools

Process capability, control charts, measurement systems analysis, life data,
tolerance intervals and equivalence tests on columns of the Runs sheet
([docs/quality.md](docs/quality.md)). The runs are those not excluded (all
with `excluded: true`), limited by the condition `where`, in run order.
Options are an object; a column option holds a column key (`factor:<id>` or
`response:<id>`), a number option a number or text (empty text for none).

| Method | Parameters | Result |
|---|---|---|
| `quality.kinds` | — | `[{id, name}]`: `capability`, `control`, `gauge`, `linearity`, `life`, `tolerance`, `equivalence`. |
| `quality.options` | `kind` | The options of the analysis as option specs (as `design.methods`), with the column choices of the project and defaults guessed from the column names (a response for the measurement; `Part`, `Operator`, `Reference`, `Status` and similar names for the other roles). A spec's `when.value` may list several values separated by `\|`. |
| `quality.run` | `kind`, `options`, `excluded`, `where` | `{plots, tables: [{title, table}], notes}`. |

Options by analysis (defaults in brackets):

| Analysis | Options |
|---|---|
| `capability` | `column`; `lower`, `target` (the middle of the limits), `upper` (at least one limit); `by` (a column whose values form the subgroups) or `size` [1] (consecutive runs); `sigma` `rbar` \| `sbar` \| `pooled` [rbar]; `confidence` [0.95]. Tables Summary, Capability (Cp, CPL, CPU, Cpk, Cpm, Pp, PPL, PPU, Ppk with intervals), Out of specification (ppm). |
| `control` | `chart` `xbar_r` \| `xbar_s` \| `imr` \| `p` \| `np` \| `c` \| `u` \| `ewma` \| `cusum`; `column`; `by` or `size` [5] (X̄, EWMA, CUSUM); `sizes` (a column of sample sizes) or `n` [50] (p, np, u); `limits_from` [0: all subgroups]; `rules` `basic` \| `western_electric` \| `nelson`; `lambda` [0.2]; `h` [5], `shift` [1]. One plot per chart, with series `Centre`, `Lower limit`, `Upper limit` (`hline`, or `line` steps when the limits vary), the statistic (`line` named after the chart) and `Signal` points. Tables Limits and Signals (chart, subgroup label, value, tests failed). |
| `gauge` | `column`, `part`, `operator` (empty: none); `design` `crossed` \| `nested`; `tolerance`; `multiplier` [6]; `alpha` [0.25: the interaction joins the error above this p; 0 keeps it]. Tables Analysis of variance and Gauge R&R (variance, % contribution, SD, study variation, % study variation, % tolerance). The study must be balanced. |
| `linearity` | `column`, `reference`; `variation` (process variation, for percentages); `confidence` [0.95]. Tables Bias (per reference value and on average, with t tests) and Linearity (line of bias on reference). |
| `life` | `column` (time, positive), `status` (1 failure, 0 censored; empty: all failures); `distribution` `weibull` \| `lognormal` \| `loglogistic` \| `exponential`; `formula` (factor terms, empty for none); `percentiles` ["10, 50"]; `times` (reliability); `confidence` [0.95]. Tables Fit, Parameters (log time), distribution parameters (without terms), Percentiles, Reliability. |
| `tolerance` | `column`; `method` `normal` \| `nonparametric`; `sides` `two` \| `lower` \| `upper`; `coverage` [0.90]; `confidence` [0.95]. |
| `equivalence` | `column`; `by` (a column with two values; empty: against `target` [0]); `lower`, `upper` (margins of the difference); `alpha` [0.05]; `variance` `welch` \| `pooled`. |

## Conditional factors

A factor can apply only when another factor (its parent) meets a condition.
For example, a defrosting method only matters when the temperature is below
0. The condition is entered in column 8 (Condition) of the factors sheet:

| Parent type | Operators | Examples |
|---|---|---|
| Continuous, mixture | `<`, `<=`, `>`, `>=` with one number | `T < 0`, `Temp >= -5` |
| Discrete | `<`, `<=`, `>`, `>=` with one number; `=`, `!=` with a list of levels | `N <= 2`, `N = 1, 3` |
| Categorical | `=` (any of), `!=` (none of) with a list of levels | `M = Freeze, Flash`, `M != Air` |

- The parent is given by symbol or name (case-insensitive). The engine
  stores the parent by id, so the condition stays valid when the parent's
  symbol is renamed.
- `==` and `<>` are accepted for `=` and `!=`, and `≤`, `≥`, `≠` for
  `<=`, `>=`, `!=`. List items are separated by `,` or `;`.
- Conditions chain: a factor whose parent does not apply does not apply
  either.
- The engine rejects a condition that:
  - refers to the factor itself or to an unknown factor;
  - creates a cycle;
  - refers to a block factor, or is set on a block factor or a mixture
    component;
  - uses an operator that does not fit the parent type;
  - names values that are not levels of the parent;
  - holds for every value or for no value of the parent;
  - puts a threshold outside the parent's range. `<=` at the low end and
    `>=` at the high end are allowed.
- The condition is removed when the parent is deleted, or when it is no
  longer valid after a change of the parent's type, levels or role. It
  stays after range changes. Renaming categorical levels in place renames them in
  the condition as well.

Where a factor does not apply:

- **Runs sheet.** The cell has state `inactive`, is blank and is not
  editable, and it does not count as a missing value. Values sent to it
  through `sheet.set`, `sheet.paste` or `import.apply` produce no error.
  A valid value is kept and shows up when the factor applies again; other
  text such as `n/a` clears the cell.
- **Model.** Every model column that contains the factor is 0: the coded
  centre for numeric factors, no contrast for categorical factors. The
  factor's effects come from the runs where it applies. This holds for
  fitting, prediction, plots, design evaluation, optimal designs, *Next
  run* and optimisation.
- **Model presets.** Presets do not include the interaction of a factor with a
  parent (or further ancestor) that takes a single value wherever the
  factor applies (e.g. `M*P` for `M` with condition `P = Frozen`). That
  column repeats the factor's main effect. More generally, with a discrete
  or categorical parent that takes s values where the factor applies,
  presets leave out the products with that parent to a power of s or more.
- **Restricted interaction columns.** In the model matrix, the product of a
  factor that applies only on some levels of a categorical parent or
  ancestor (at least 2) with that parent has columns only for those levels
  except the last one in the level list (e.g. `Gas[N2]*Flow` only, for
  `Flow` with condition `Gas != Air` and levels Air, N2, Ar), when the term
  without the parent is in the model. The other columns would be aliased.
- **Designs.** The factor is blank in generated runs. A full factorial
  contains each valid combination once per replicate. Optimal designs are
  built with the conditions taken into account. In other design types,
  the points are placed without regard to the conditions, and a design
  note states this. The notes also give the number of runs in which each
  conditional factor is set.
- **Equations.** In actual units, `analysis.equation` gives one equation
  per region, labelled e.g. `Temperature >= 0` and
  `Thawing = Fast, Temperature < 0`. In coded units, the text begins
  with a note that terms with the factor are 0 where it does not apply.
  The note is a comment in Python (`#`), C (`//`) and LaTeX (`%`) syntax,
  and is left out for Excel.
- **Optimisation and Next run.** Tables show `—` for the factor, and its
  entry in `values` is empty text.
- **Data plot.** Runs where the factor does not apply are not part of the
  `data` plot of `analysis.plot`.
- **Report.** The factor table gains an *Applies when* column.

## Design

| Method | Parameters | Result |
|---|---|---|
| `design.methods` | — | Method catalogue for the current factors (see below). |
| `design.preview` | `method`, `options` (object, see below) | `{runs, blocks, notes, table, model, augment}`. The preview is kept for `design.apply` and `evaluate.run`. `model`: formula of the model the design supports. `augment`: the design adds to the existing runs. |
| `design.apply` | `mode`: `replace` (default) or `append`; `randomize` (default true); `seed` (optional) | Writes the previewed runs. `replace` also clears the runs and models; augmenting designs always append. Blocked designs create or update a categorical *Block* factor; split-plot designs create a categorical *Whole plot* factor (role Whole plot) or add levels to it, and randomise the order of the whole plots and of the runs within each. Variance-component designs replace the levels of their random factors with the group labels 1, 2, …. Returns `{runs}`. |
| `design.next_run` | `env`: point with the current environmental values; `mode`: `info` (default) or `best`; `formula` (mode `info`, optional) | `{table, values, predictions}`. `info`: settings with the largest prediction variance for the model (default: the model of the first response). `best`: optimum desirability for the current environment. `values`: `{factor_id: text}`. `predictions`: text lines with the predicted responses and 95% prediction intervals. |
| `design.bayes` | `response` (goal Maximize or Minimize), `runs` (1–20, default 1), `env` (point with the current environmental values), `xi` (margin, default 0) | `{table, values, notes}`. Bayesian optimisation: runs that maximise the expected improvement over the best run so far, EI = gΦ(g/σ) + σφ(g/σ) with g = μ − y* (Maximize) or y* − μ (Minimize) minus `xi`, under the response's Gaussian-process model (otherwise one with Matérn 5/2 correlation over the continuous and discrete designed factors of its model, fitted for the proposal), over the decision space of the Optimize page. Further runs of a batch are chosen after adding the previous ones at their predicted means (kriging believer, best value updated). `table`: #, the factors, the predicted response, its SD and the EI per run. `values`: per run `{factor_id: text}` for `design.add_run`. |
| `design.goals` | — | `[{key, label}]`: the goals of `design.recommend`: `screening`, `interactions`, `optimisation`, `mixture`, `robustness`, `space_filling`, `configuration`, `variance`. |
| `design.recommend` | `goal`; `budget` (runs, optional; 0 or empty = none) | `{recommendations, notes}`. `recommendations`: `[{method, name, options, runs, reason, within_budget}]`, candidate designs for the goal and the current factors, best first, with the designs within the budget before the others. Each candidate is generated to give `runs`; `method` and `options` go to `design.preview` unchanged. With a budget, the run count of `optimal` designs and of space-filling designs is the budget; for `interactions`, a budget below the coefficients of the two-factor interaction model adds a Bayesian D-optimal design with the interactions as potential terms. Methods not available for the factors are left out. `notes`: what to add to the project for the goal (random factors, mixture components, noise factors), or that no design fits the budget. |
| `design.add_run` | `values`: `{factor_id: text}`; `type` (point type, default `added`) | Adds a run. Returns `{row}`. |

`design.methods` returns
`[{id, name, group, description, options, available, reason}]`; `reason`
explains why a method is not available. Each option is
`{key, label, kind, default, min, max, choices, tooltip, when}` with `kind` `int`,
`float`, `bool`, `text` or `choice`, and `choices` as `[[value, label]]`.
`when` (present only for conditional options) is `{key, value}`: the option
applies only while option `key` has that value.
Option values may be sent as JSON numbers, booleans or strings. An `int` option
outside its `min`–`max` range is an error naming the option. Factors with fewer
than 2 levels (categorical, discrete) or with low >= high (continuous, mixture)
are an error for every method.
Designs set controlled and noise factors only. Environmental factors are
recorded at each run (except with known values in optimal designs).

### `full_factorial`: Full factorial

Every combination of factor levels; any mix of continuous, discrete and
categorical factors. Available with controlled or noise factors and without mixture
components.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `levels` | int | 2 | 2–7: equally spaced levels per continuous factor |
| `center_points` | int | 0 | 0–50; categorical factors cycle through their levels |
| `replicates` | int | 1 | 1–20 |
| `block_replicates` | bool | false | Each replicate becomes a block |

### `fractional_factorial`: Fractional factorial (2-level)

Regular 2^(k−p) fraction with minimum-aberration generators; notes show the
resolution and alias structure. Available with at least 3 two-level factors
(categorical factors with exactly 2 levels) and without mixture components.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `runs` | choice | `auto` | `auto` (smallest with the minimum resolution) or a run count `4`, `8`, `16`, … |
| `resolution` | choice | `4` | `3`, `4`, `5`; used with `runs` = `auto` |
| `generators` | text | `""` | e.g. `D=ABC, E=-ABD` |
| `center_points` | int | 0 | 0–50 |
| `replicates` | int | 1 | 1–20 |
| `foldover` | bool | false | Adds the mirror image of the fraction; an error for resolution IV or higher, where the mirror image repeats the fraction |

### `plackett_burman`: Plackett-Burman

Two-level orthogonal screening design for main effects in a multiple of 4
runs. Available with at least 2 two-level factors and without mixture components.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `runs` | int | 0 | 0–96; 0 = smallest; otherwise a supported multiple of 4 |
| `center_points` | int | 0 | 0–50 |

### `orthogonal_array`: Orthogonal array

Strength-2 orthogonal array for any mix of level counts: every pair of
factors holds each combination of their levels equally often. For each
prime p of the level counts, a Rao-Hamming array over GF(p^E) (for two
levels only, a Hadamard array when smaller); the arrays of different primes
are combined by their Kronecker product. With three-level factors, arrays
of 3r runs from difference schemes D(r, r, 3) (r up to 108; e.g. L18, L36,
L54) are also built, and the smaller array is used. Level counts must be products of
the primes 2 to 13, and the array at most 100 000 runs. Continuous
factors take `levels` equally spaced levels, discrete and categorical
factors their own levels. Available with at least 2 factors and without
mixture components.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `levels` | int | 2 | 2–13 levels per continuous factor |
| `replicates` | int | 1 | 1–20 |

### `covering_array`: Covering array

Every combination of the levels of any `strength` factors appears in at
least one run (IPOG construction, best of 25 seeded tries, redundant runs
removed). For configuration and software testing; not balanced. Available
with at least 2 factors and without mixture components.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `strength` | int | 2 | 2–6, at most the number of factors |
| `levels` | int | 2 | 2–10 levels per continuous factor |

### `dsd`: Definitive screening

Three-level screening design from conference matrices. Main effects are
clear of two-factor interactions, and quadratic effects are estimable.
Available with at least 3 continuous or two-level categorical factors and without mixture
components.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `extra_center` | int | 0 | 0–10 |

### `ccd`: Central composite

Factorial core plus axial and centre points for quadratic models;
categorical factors are crossed with the design. Available with at least 2 numeric
factors and without mixture components.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `alpha` | choice | `rotatable` | `rotatable`, `orthogonal`, `face` (α = 1), `spherical` (α = √k), `practical` (α = k^¼) |
| `inscribed` | bool | false | Scales the design so all points stay within the ranges |
| `fraction` | choice | `auto` | `auto` (resolution V fraction when smaller), `full` |
| `center_points` | int | 5/6/7/6/9/10 for k = 2/3/4/5/6/more | 0–50 |
| `blocks` | choice | `1` | `1` (none), `2` (factorial / axial) |

### `box_behnken`: Box-Behnken

Three-level response surface design without corner points. Available with at least 3
numeric factors and without mixture components.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `center_points` | int | 5 (≤ 5 numeric factors), else 6 | 0–50 |

### `optimal`: Optimal (custom)

Coordinate-exchange optimal design for any combination of continuous,
discrete, categorical and mixture factors, any model and any run count.
Conditional factors are taken into account. Available with controlled or noise factors.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `criterion` | choice | `D` | `D` (parameter estimation), `I` (prediction), `A` |
| `model` | choice | `quadratic` (≤ 6 factors), else `2fi` | `linear`, `2fi`, `quadratic`, `cubic`, `custom` |
| `formula` | text | `""` | Formula for `model` = `custom`, e.g. `(A+B+C)^2 + A^2` |
| `runs` | int | 0 | 0–1000; 0 = model coefficients + 6, or the number of known environmental values |
| `augment` | bool | false | The existing runs stay, and the new runs complement them |
| `starts` | int | 20 | 1–500 random starts |
| `seed` | int | 1 | 0–1 000 000 000 |
| `env_interactions` | bool | false | Only with environmental factors: adds environment × factor interactions |
| `env_<factor id>` | text | `""` | Only with environmental factors: known or forecast values, one per run, separated by commas, spaces or new lines. With fewer values than runs, the values repeat in order. Environmental factors without values leave the design model. |
| `potential` | text | `""` | Only with `criterion` = `D`: formula of potential terms for a Bayesian D-optimal design (DuMouchel and Jones), e.g. `A*B + A*C` or `(A+B+C)^2`. Terms of the model are dropped from it. The runs may be fewer than the model and potential coefficients together. |
| `tau` | float | 1 | Only with `criterion` = `D`: prior standard deviation of the potential coefficients (> 0), relative to the scaled potential columns; the prior precision is 1/`tau`². |

### `nonlinear_optimal`: Optimal (nonlinear model)

Locally D-optimal design for a nonlinear model at guessed parameter values:
maximises log det of Σ g gᵀ, g the exact derivatives of the model with
respect to the parameters at the guesses. Coordinate exchange over 21 levels
of each factor of the formula (the levels of discrete factors), then
golden-section refinement of continuous coordinates. Factors outside the
formula stay at the centre point. Available with a continuous or discrete
controlled or noise factor.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `formula` | text | `""` | Nonlinear model (syntax of `model.nonlinear`), e.g. `a * exp(-k * Time)` |
| `guesses` | text | `""` | A value for every parameter: `name = value`, separated by `,` `;` or new lines |
| `runs` | int | 0 | 0–1000; 0 = 2 × the number of parameters; at least the number of parameters |
| `starts` | int | 20 | 1–500 random starts |
| `seed` | int | 1 | 0–1 000 000 000 |

### `split_plot`: Split-plot (optimal)

Coordinate-exchange optimal design in whole plots of equal size: factors
with Changes = Hard stay constant within each whole plot, the others change
run by run. The criterion uses the information X'V⁻¹X with
V = I + `ratio` ZZ'. Available with a hard-to-change factor and without
mixture components. The runs carry their whole plot (`design.apply`), and
the preview table has a Whole plot column.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `criterion` | choice | `D` | `D`, `I`, `A` |
| `model` | choice | `quadratic` (≤ 5 factors), else `2fi` | `linear`, `2fi`, `quadratic`, `cubic`, `custom` |
| `formula` | text | `""` | Formula for `model` = `custom` |
| `whole_plots` | int | 0 | 0–500; 0 = the larger of the whole-plot coefficients + 2 and ⌈(model coefficients + 4) / `runs_per_plot`⌉ |
| `runs_per_plot` | int | 4 | 1–100 |
| `ratio` | float | 1 | ≥ 0: whole-plot variance / residual variance |
| `starts` | int | 10 | 1–500 random starts |
| `seed` | int | 1 | 0–1 000 000 000 |

### `variance_components`: Variance components

Balanced design for the random factors of the project (categorical factors
with the role Whole plot or Block, in the order of the factor list,
outermost first). Nested: each group of a factor lies within one group of
the factor before; the groups get labels 1, 2, … across the whole design,
so that the crossed random effects of the mixed model describe the
nesting. Crossed: every combination of groups. `design.apply` replaces the
levels of the random factors with the labels. Controlled and noise factors
stay at the centre point. Available with random factors.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `structure` | choice | `nested` | `nested`, `crossed` |
| `replicates` | int | 2 | 1–100 measurements of each innermost cell |
| `levels_<factor id>` | int | number of levels of the factor | 1–1000; nested: groups within each group of the factor before |

### `lhs`: Latin hypercube

Maximin space-filling design; discrete and categorical factors are balanced.
Available with controlled or noise factors and without mixture components.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `runs` | int | 10 × number of factors | 2–5000 |
| `iterations` | int | 2000 | 0–200 000 maximin iterations |
| `seed` | int | 1 | 0–1 000 000 000 |

### `uniform`: Uniform

Latin hypercube with a small centred L2 discrepancy: from a random Latin
hypercube, exchanges of two values within a column are accepted by
threshold acceptance, and the design with the smallest discrepancy found
is kept. Discrete and categorical factors take the level of the interval
of their unit coordinate. Available with controlled or noise factors and
without mixture components.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `runs` | int | 10 × number of factors | 2–2000 |
| `iterations` | int | 20000 | 0–2 000 000 exchange steps |
| `seed` | int | 1 | 0–1 000 000 000 |

### `sequence`: Sobol or Halton sequence

Points `skip` + 1 to `skip` + `runs` of an unscrambled low-discrepancy
sequence, mapped from the unit cube to the factor ranges. Sobol: Joe-Kuo
direction numbers in Gray-code order (the points of
`scipy.stats.qmc.Sobol(d, scramble=False)`), at most 40 factors. Halton:
radical inverses in the first primes (the points of
`scipy.stats.qmc.Halton(d, scramble=False)`). Available with controlled or
noise factors and without mixture components.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `sequence` | choice | `sobol` | `sobol`, `halton` |
| `runs` | int | 16 | 2–100 000 |
| `skip` | int | 0 | 0–1 000 000 points left out at the start |

### `fff`: Fast flexible filling

A sample of 100 × `runs` points of the region (at least 5000, at most
40 000) that satisfy the constraints is grouped into `runs` clusters by
k-means (k-means++ start; categorical factors add 1 to the squared distance
when their levels differ), and each cluster contributes its point nearest
to the cluster mean. Handles constraints, categorical factors and mixture
components. Available with controlled or noise factors.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `runs` | int | 10 × number of factors | 2–2000 |
| `seed` | int | 1 | 0–1 000 000 000 |

### `simplex_lattice`: Simplex lattice

Mixture blends on a regular lattice of the pseudo-component simplex.
Available with at least 2 mixture components.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `degree` | int | 2 | 1–6 |
| `centroid` | bool | true | Adds the overall centroid |
| `axial` | bool | false | Adds axial check blends |
| `replicates` | int | 1 | 1–10 |

### `simplex_centroid`: Simplex centroid

All vertex, edge, face and overall centroids; supports the special cubic
model. Available with at least 2 mixture components.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `axial` | bool | false | Adds axial check blends |
| `replicates` | int | 1 | 1–10 |

### `taguchi`: Taguchi (robust parameter)

Orthogonal-array inner design for controlled factors crossed with an outer
design for noise factors; analyse with `analysis.robustness`. Available with
controlled or noise factors and without mixture components.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `levels` | choice | `2` | `2`, `3` levels per continuous factor |
| `inner` | choice | `auto` | `auto` (smallest that fits), `L4`, `L8`, `L9`, `L12`, `L16`, `L16b` (4-level), `L18`, `L25`, `L27`, `L32` |
| `outer` | choice | `auto` | `auto` (full factorial when small, else array), `full`, `array` |

### `extreme_vertices`: Extreme vertices

Vertices of the region of the mixture components and continuous factors,
bounded by their ranges, the mixture total and the linear constraints among
them, with edge midpoints and the centroid; discrete and categorical
factors are crossed with them. Available with at least 2 mixture components,
or with continuous factors and linear constraints. Excluded combinations
with one comparison on a continuous factor of the region bound it in the
combinations of the other factors they apply to. An error when the region
is empty or needs more than 300 000 linear systems.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `edges` | bool | true | Edge midpoints (point type `edge`) |
| `centroid` | int | 1 | 0–10 runs at the centroid |

### Augmentation methods

The methods of group `Augment` add runs to the existing runs that are not
excluded (`augment` is true in the preview, and `design.apply` appends).
They are available with such runs and controlled or noise factors without
mixture components (`replicate`: with mixture components too). Without runs
they are an error (`there are no runs to augment …`).

With `block` (default true, `replicate`: false), the new runs form a new
block: `design.apply` adds a level (the next free number) to the Block
factor, or creates the Block factor with level `1` for the existing runs and
`2` for the new ones. Without `block`, the new runs take the last existing
level of the Block factor (`replicate`: the copies keep the levels of their
runs). The preview's `model` leaves out block factors.

#### `foldover`: Fold-over

Mirror image of the existing runs. Runs that are their own mirror image are
not repeated. An error when the mirror image repeats the existing runs (all
factors of a resolution IV fraction or a full factorial). The notes give the
resolution and alias structure of the combined runs when they form a regular
fraction.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `factor` | choice | `all` | `all` (numeric and two-level categorical factors) or the id of one such factor |
| `center_points` | int | 0 | 0–50 |
| `block` | bool | true | New block |

#### `complementary_fraction`: Complementary fraction

A fraction of the size of the existing regular two-level fraction, with the
generator signs that give the combined design the highest resolution and
then minimum aberration. Errors: runs that are not a regular fraction, a
full factorial, more than 12 generators, factors with more than 2 levels, a
`resolution` that one fraction cannot reach.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `resolution` | choice | `best` | `best`, `4`, `5` (minimum) |
| `center_points` | int | 0 | 0–50 |
| `block` | bool | true | New block |

#### `axial`: Axial and center points

Axial and center points for a central composite design around the existing
factorial points (every numeric designed factor at ±1), per categorical
combination of those points. Needs at least 2 numeric factors.

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `alpha` | choice | `rotatable` | `rotatable` (α = n_F^¼), `orthogonal` (orthogonal blocking with `block`), `face`, `spherical`, `practical` |
| `center_points` | int | 2 | 0–50 |
| `block` | bool | true | New block |

#### `replicate`: Replicate runs

Copies of the existing runs (controlled, noise and mixture settings).

| Option | Kind | Default | Range / choices |
|---|---|---|---|
| `copies` | int | 1 | 1–10 |
| `block` | bool | false | Each copy forms a new block |

## Models

Each response has its own model (terms and transform). Without a stored
model, a response uses the model of the last applied design (plus the
measured environmental and block factors), or a default model.

| Method | Parameters | Result |
|---|---|---|
| `model.get` | `response` | `{random_blocks, has_blocks, random_factors, distribution, link, trials, quasi, firth, distributions, links, trial_choices, formula, dispersion, transform, terms, factors, presets, syntaxes, transforms, kind, nonlinear, gp, special_factors}`. `distribution`: `Normal`, `Binomial`, `Poisson`, `Negative binomial` or `Gamma`; `link`: its label (`Identity`, `Logit`, `Probit`, `Complementary log-log`, `Log`); `trials`: id of the trials response or empty text; `links`: links of the distribution; `trial_choices`: `[[id, name]]` of the other responses. `random_blocks`: blocks are random effects in this model; `has_blocks`: the project has a block factor; `random_factors`: names of the whole-plot factors. `factors`: ids of the factors in the model. `dispersion`: the formula of the variance model (empty: a constant variance). `presets` and `syntaxes`: `[[key, label]]`. `transforms`: labels of None, Ln, Log10, Square root, Inverse and the other powers of the Box-Cox ladder (`Power -0.5`, `Power 2`, `Power -2`, `Power 3`, `Power -3`), plus the current transform when it is another power. `kind`: `linear`, `nonlinear` or `gp`; `nonlinear`: `{formula, parameters: [{name, start, lower, upper}]}` or null; `gp`: `{kernel, nugget}` or null; `special_factors`: the factor ids of a nonlinear formula (null otherwise; `factors` lists those of the terms). |
| `model.set` | `response`; `formula`, `transform`, `hierarchy` (default false), `distribution`, `link`, `trials`, `quasi`, `firth`, `random_blocks`, `dispersion`; all optional | Sets the formula, transform and distribution. `dispersion`: formula of the variance model, the log of the variance of single runs (models.md, Variance models); empty text: a constant variance. Normal responses only, without block or whole-plot factors; `hierarchy` applies to it too, and a non-normal distribution clears it. `hierarchy` adds every missing lower-order term. A new `distribution` resets the link to its default and drops the other options; a non-normal distribution sets the transform to None, and a transform with one is an error. `link` (empty: default) must suit the distribution; `trials` (binomial; empty: one trial per run) must be another response; `quasi` (binomial, Poisson) estimates the dispersion; `firth` (binomial with logit, Poisson) uses Firth's penalised likelihood; `quasi` and `firth` exclude each other. `random_blocks` (bool) makes the block factor a random effect of this model (its terms leave the fixed model). |
| `model.preset` | `response`, `preset`, `env_interactions` (default false) | Replaces the terms with a preset; the transform stays. |
| `model.parameters` | `response`, `formula` | The parameters of a nonlinear formula, `[{name, start, lower, upper}]`, in order of appearance: those of the stored nonlinear model keep their settings, new ones start at 1 without bounds. Errors name the problem of the formula. |
| `model.nonlinear` | `response`, `formula`, `parameters` (optional, `[{name, start, lower, upper}]`; `lower`/`upper` null for none) | Stores a nonlinear model for the response in place of its terms (models.md, Nonlinear models): factors (symbol or name, double quotes for names with spaces; actual units) and parameters (every other name); operators `+ - * / ^`, functions `exp ln log log10 sqrt abs sin cos tan atan tanh`, constant `pi`. Parameters not given keep their stored or default settings. Returns `{parameters}`. `model.set` with a formula, `model.preset` or `model.linear` return to a linear model. |
| `model.gp` | `response`, `kernel`: `gauss` (default) or `matern52`, `nugget` (default false) | Stores a Gaussian-process model over the factors of the response's terms (constant mean, product correlation over the coded factors, as `DiceKriging::km`; models.md, Gaussian-process models). |
| `model.linear` | `response` | Removes a nonlinear or Gaussian-process model; the terms apply again. |
| `model.remove_term` | `response`, `term`: term label, e.g. `A*B` | Removes a term that is not part of a higher-order term in the model. |
| `model.select` | `response`, `method`, `alpha`, `pool`, `env_interactions` | Term selection; returns `{steps, formula}`. |
| `model.auto` | `response`, `env_interactions` (default true) | Automatic model and transform search; sets the best candidate and returns `{table, formula, transform}`. |
| `model.compare` | `response`, `env_interactions` (default true), `rank` (`auto` default, `cv`, `validation`, `aicc`, `bic`, `adj_r2`, `pred_r2`) | Candidate models side by side without changing the model (models.md, Comparing models): the current model and every candidate of the automatic search. `{table, candidates, rank}`: `table` has #, Transform, Terms, Adjusted R², Predicted R², AICc, BIC, RMSE (5-fold), Validation RMSE (only with validation runs), Model; the current model's row has the emphasis `strong`. `candidates`: `[{formula, transform, current}]` in the order of the table, for `model.set`. `rank`: the criterion used (`auto` is `validation` with validation runs, else `cv`). |

**Presets** (`linear`, `2fi`, `quadratic`, `cubic`): for designed factors,
the full polynomial structure (interactions up to order 2 or 3, squares and
cubes where the factor type allows them); for mixture components, Scheffé
products. From `2fi` up, presets also contain the products of each process
factor with every mixture component except the last: the components sum to
the total, so `D + A*D + B*D` spans the same columns as `A*D + B*D + C*D`
and keeps `D` as the hierarchy parent. Environmental factors enter as main effects; with
`env_interactions`, also as interactions with designed factors (and squared
terms for quadratic and cubic). Block factors enter as main effects.
`main` and `interactions` are accepted for `linear` and `2fi`.

**`model.select`**:

- `method`: `aicc` (default) runs stepwise selection by AICc from the
  linear terms; a step adds one term together with any of its missing
  lower-order terms, or removes one term. `backward` runs backward
  elimination by p-value.
- `alpha`: removal threshold for `backward` (default 0.10).
- `pool`: candidate terms; `current` (default) or a preset name, merged
  with the current terms.
- `env_interactions`: used when `pool` is a preset (default false).

**`model.auto`** ranks candidate models by predicted R² on the original
scale. The candidates combine the transforms None, Ln, Sqrt and Inverse
(only those valid for the data) with a quadratic term pool (cubic when the
data allow it). `env_interactions` (default true) adds the products of
environmental and designed factors to the pool. For each transform the
candidates are every model on the path of stepwise AICc selection from the
linear terms, and backward elimination by p-value (α = 0.10) from the linear
terms; candidates other than the AICc minimum need at least
max(3, runs / 4) residual df. The table lists the best candidate of each
transform.

**Transforms**: `None`, `Ln` (`log`), `Log10`, `Square root` (`sqrt`),
`Inverse` (`1/y`), `Power <λ>` (e.g. `Power 0.5`).

### Formula language

| Syntax | Meaning |
|---|---|
| `A + B` | Terms. |
| `A*B`, `A:B`, `A×B`, `A·B` | Product (interaction); `(A+B)*C` expands to `A*C + B*C`. |
| `A^2`, `A²`, `A³` | Power, up to 10. Parentheses nest at most 64 deep and a formula expands to at most 10000 terms. |
| `(A+B+C)^2` | All products of up to 2 distinct terms of the group. |
| `- B*C` | Removes a term. |
| `1` | Intercept (always included when the model has one; mixture models have none). |
| `` `Feed rate` `` or `"Feed rate"` | Factor by quoted name. |

Factors are looked up by symbol (exact, then case-insensitive), then by
name (exact, then case-insensitive). Categorical factors and mixture components have no
powers, and discrete factors support powers up to their number of levels
minus 1.

## Analysis

| Method | Parameters | Result |
|---|---|---|
| `analysis.fit` | `response` | `{response, formula, transform, stats, anova, coefficients, warnings, canonical, lenth, df_resid, suggestion}`. `stats`: `[[label, value]]`: runs used, standard deviation, mean, C.V. %, R², adjusted R², predicted R², adequate precision, PRESS, AICc, BIC, all on the transformed scale, and with a transform also predicted R² on the original scale (as ranked by `model.auto`). For every kind of model, the stats end with the validation statistics on the original scale when available: `RMSE (leave-one-out)` (with random effects `RMSE (leave one <factor> out)`), `RMSE (5-fold)`, and with validation or test runs `Validation runs`, `Validation RMSE`, `Validation R²`, `Test runs`, `Test RMSE`, `Test R²`. `anova` and `coefficients` are tables; coefficients are in coded units with standard error, t, p, 95% confidence interval and VIF. `canonical`: text lines of the canonical analysis. `lenth`: `{pse, me, sme, used}` of the Lenth screening; an effect is the coefficient times the span of its column over the coded region (2 for linear terms, interactions and two-level categorical factors, 1 for squares). For a generalised linear model (`distribution` other than Normal), `stats` holds runs used, distribution, mean, deviance, null deviance, theta (negative binomial), dispersion, deviance R², adjusted deviance R², Pearson chi-square, AICc and BIC; `anova` is the analysis of deviance with the columns Source, Deviance, df, Chi-square (or F with an estimated dispersion), p and the rows Model, terms, Residual, Null; `coefficients` has a `z` column (fixed dispersion) or `t`. `analysis.predict` gives the mean on the response scale and a confidence interval from the link scale; `pi` is empty. With random effects (a whole-plot factor, or `random_blocks`), the fit is a linear mixed model (REML, normal distribution only): `stats` holds runs used, for each random factor its groups and variance, residual variance, standard deviation, mean, REML criterion, AICc and BIC; `anova` has the columns Source, Num df, Den df, F, p (Wald F tests with Satterthwaite denominator df; rows Model and terms); `coefficients` has a `df` column (Satterthwaite). `analysis.predict` uses Satterthwaite df, and `pi` is for a new run in new groups. The plots `cooks` and `boxcox` show the residuals by group and a normal plot of the predicted group effects of the first random factor. With a variance model, `stats` holds runs used, mean, `Std. deviation (runs)` (the range of the predicted SD of the runs), REML criterion, AICc, BIC and the validation statistics; `anova` has the columns Source, df, Chi-square, p (Wald tests); `coefficients` has a `z` column; and `dispersion` is `{formula, coefficients, tests}` (tables of the variance model; otherwise `dispersion` is null). The plot `boxcox` is then |residual| · √(π/2) against the predicted SD, and `profiler` adds plots of the run SD (y label `Run SD of <response>`) and `prediction.sd`. `suggestion`: `null`, or `{text, method, options}` when the runs of the fit form a regular two-level fraction in which significant main effects or two-factor interactions are aliased with other main effects or two-factor interactions: `text` names the aliases and the fold-over that separates them; `design.preview` with `method` (`foldover`) and `options` previews it. `kind`: `linear`, `nonlinear` or `gp`. For a nonlinear model, `formula` is the nonlinear formula, `stats` holds runs, parameters, standard deviation, residual df, residual SS, R², adjusted R², predicted R², PRESS, RMSE (leave-one-out), AICc, BIC and iterations, `coefficients` has the columns Parameter, Estimate, Std. error, t, p, 95% CI low/high (Wald) and Profile low/high (profile likelihood; `—` for an end not reached within the bounds), and `anova` has no rows. For a Gaussian process, `formula` is `GP(A, B, …)`, `stats` holds runs, correlation, mean, process SD, nugget SD (with a nugget), log-likelihood, predicted R² and RMSE from the leave-one-out predictions, AICc and BIC, `coefficients` has the columns Parameter, Estimate, Lower bound, Upper bound (mean, variances, range of each factor in coded units), `anova` has no rows, and the residual plots use the standardised leave-one-out errors. `analysis.equation` gives the formula with the estimates (nonlinear) or a note (Gaussian process); `analysis.plot` kinds `pareto`, `halfnormal` and `boxcox` (and `cooks` for a Gaussian process) are errors for these models. |
| `analysis.equation` | `response`, `units`: `actual` (default) or `coded`, `syntax`: `plain` (default), `latex`, `excel`, `python`, `c` | `{text, count}`. Actual units: one equation per combination of categorical levels (and per region of conditional factors), at most 64. With a transform, Plain and LaTeX show both the transformed and the solved form. In Python, C and LaTeX the condition line above each equation is a comment, and Python text that uses `math` starts with `import math`. |
| `analysis.predict` | `response`, `values` (point) | `{y, ci, pi}`: prediction with 95% confidence and prediction intervals. |
| `analysis.plot` | `response`, `kind`, … | Plot (see below). |
| `analysis.robustness` | `response`, `sn`: `nominal` (default), `larger`, `smaller` | Signal-to-noise analysis grouped by controlled-factor settings: table of groups with n, mean, standard deviation and S/N, mean S/N and mean response per level, and the best level of each factor. `nominal` needs at least 2 observations per group. |
| `analysis.summary` | — | `{table, terms, pvalues, correlation, correlation_table}` for all responses: `table` one row per response (Response, Model, Transform, Runs, R², Adj. R², Pred. R², Std. deviation, p of the model; `—` where the kind of model has no such statistic; a response whose model cannot be fitted has the error in the Model column); `terms` the ANOVA p value of each term (rows) for each response (columns, empty without the term); `pvalues` the same as a heat-map plot of −log10(p) (null without terms); `correlation` and `correlation_table` as `explore.plot` kind `correlation` over the responses (null with fewer than two). |
| `analysis.pca` | `responses` (ids, optional: every response with at least 3 values), `scale` (default true: correlation matrix) | `{responses, runs, scale, components, loadings, plots, scores, formulas}`. Principal components of the responses over the runs with a value for each (not excluded, validation or test runs; original scale). `components`: table of eigenvalue, standard deviation, % of variance, cumulative %. `loadings`: table, one row per response, one column per component; each component has its largest loading positive. `plots`: scree plot and, with two or more responses, the biplot of the first two components. `scores`: `[{run, scores}]` (run index, scores of all components). `formulas`: per component, the formula of a derived response that computes its score. |
| `analysis.save_component` | `component` (1-based), `responses`, `scale`, `name` (optional; default `PC<k>`, with ` (2)`, … when taken) | Adds a derived response whose formula computes the score of the component (see `analysis.pca`). Returns `{id, name, formula}`. |
| `analysis.pls` | `responses`, `formula` or `preset` (default: the terms of the stored models of the responses), `components` (0 = automatic, default; up to 50), `scale` (default true: responses divided by their standard deviations) | `{responses, formula, components, max_components, notes, variance, coefficients, stats, plots}`. PLS2 (NIPALS, orthogonal scores, as `pls::plsr(method = "oscorespls")`) of the responses on the model columns (coded units). Automatic: the fewest components within one standard error of the smallest leave-one-out PRESS (total over the standardised responses), from 1 to the smaller of the model columns, n − 2 and 10. `variance`: per number of components, % X and Y variance and cumulative, and the leave-one-out RMSE of each response. `coefficients`: per model column, the coefficient for each response on its original scale and the VIP. `stats`: per response R², Q² (LOO), RMSE, RMSE (LOO). `plots`: predicted vs actual, PRESS vs components, VIP. |
| `analysis.manova` | `responses`, `formula` or `preset` (as `analysis.pls`), `test`: `pillai` (default), `wilks`, `hotelling`, `roy` | `{responses, formula, test, notes, table, all}`. Multivariate tests of each term adjusted for all others (hypothesis SSCP = increase of the residual SSCP without the term's columns), and of the whole model; approximate F as R's `summary.manova()`. `table`: Source, df, the statistic of `test`, Approx. F, Num df, Den df, p. `all`: the four tests for every source. The residual df must be at least the number of responses. |

`analysis.plot` kinds and parameters:

| `kind` | Extra parameters | Plot |
|---|---|---|
| `pred_actual` | — | Predicted vs actual. |
| `resid_fitted` | — | Residuals vs predicted. |
| `resid_normal` | — | Normal probability plot of residuals. |
| `resid_order` | — | Residuals vs run order. |
| `cooks` | — | Cook's distance. |
| `boxcox` | — | Box-Cox log-likelihood over λ. |
| `pareto` | — | Pareto chart of standardised effects. |
| `halfnormal` | — | Half-normal plot of effects. |
| `profiler` | `values`, `band`, `average` | One plot per model factor with a band, the other factors at `values`. `band`: `ci` (default, 95% confidence interval), `pi` (95% prediction interval; none for a GLM) or `none`. `average` (default false): the model average of the models of the search with the current transform, weighted by AICc (models.md, Model averaging); `prediction.average` is then `{models, weights}` with `weights` `[[formula, weight]]`, largest first. Returns `{plots, prediction}`. |
| `interaction` | `x`, `y` (factor ids), `values` | Response over `x` for levels of `y`. |
| `contour` | `x`, `y`, `values` | Contour plot (heat map) over two factors. |
| `surface` | `x`, `y`, `values`, `azimuth` (default 35), `elevation` (default 30) | Projected 3D surface. |
| `data` | `x` | Raw response values against one factor with a least-squares line; no model required. |

## Evaluation

| Method | Parameters | Result |
|---|---|---|
| `evaluate.run` | `source`: `runs` (default) or `preview`; `formula` or `preset` (+ `env_interactions`); `snr` (default 2), `alpha` (default 0.05), `power` (default 0.8), `half_width` (optional), `ratio` (default 1) | Design evaluation for a model. |
| `evaluate.sample_size` | the parameters of `evaluate.run` (including the distribution parameters below), and `fds` (default 0.8) | Comparison of designs and run counts for the target power. Long; cancellable. |

Without a formula or preset, the model is the preview's model (source
`preview`) or the default model. The power parameters may be JSON numbers or
text; empty text takes the default:

- `snr`: the effect size relative to σ used for power (> 0).
- `alpha`: significance level of the tests (above 0 and below 0.5).
- `power`: target power (above `alpha` and below 1).
- `half_width`: target half-width of the 1 − `alpha` confidence interval of
  a predicted mean, in units of σ (> 0). Without it there is no precision
  target.
- `ratio`: whole-plot variance / residual variance (≥ 0) for runs grouped in
  whole plots (the Whole plot factor of the current runs, or the whole plots
  of a split-plot preview).
- `fds`: target fraction of the design space for `half_width`
  (above 0, at most 1), used by `evaluate.sample_size`.
- `distribution` (default `Normal`), `link` (default of the distribution),
  `baseline`, `trials` (default 1), `theta` (default 1), `cv` (default 0.3):
  power for a GLM response. Each run gets the working weight at the
  `baseline` mean (a probability for `Binomial`, a positive mean otherwise);
  `snr` and `half_width` are on the link scale; the power is that of the
  Wald chi-square test (F for `Gamma`), and the detectable-effect column is
  titled `Detectable effect, link scale (…)`.

`evaluate.run` returns
`{formula, stats, table, power, split, warnings, correlation, fds}`:

- `stats`: runs, model coefficients, residual df, pure error df (from runs
  with equal settings of every factor), lack-of-fit df, D- and
  G-efficiency, A, average prediction variance, and with `half_width` the
  fraction of the design space with a half-width at most `half_width` σ.
  D-efficiency is relative to an orthogonal design on the coded ±1 cube;
  for models with mixture components it stays far below 100 % even for the
  best designs, and `warnings` (and the notes of optimal designs) say so.
- `table`: per model column, the standard error / σ and VIF.
- `power`: per tested term (not the intercept, not the linear blending
  terms of a mixture model), the numerator df, the power of the term's
  partial F-test at level `alpha` and the effect / σ detected with the
  target power. Numeric terms have the coefficient `snr` / 2; categorical
  terms use the least favourable pair of levels differing by `snr`
  (docs/designs.md, "Power table"). Rows below the target power have
  emphasis `muted`.
- `split`: true for runs grouped in whole plots. The information matrix
  is then X'V⁻¹X with V = I + `ratio` ZZ' (in units of the residual
  variance); `stats` has Whole plots, Whole-plot error df and Subplot error
  df in place of the residual, pure error and lack-of-fit df; `power` has
  an Error df column: terms whose columns are constant within every whole
  plot use the whole-plot error df (whole plots − whole-plot columns), the
  others the subplot error df. `evaluate.sample_size` is an error for such
  runs.
- `warnings` include notes on missing or few replicated runs.
- `correlation`: heat map plot of |r| between model terms.
- `fds`: fraction-of-design-space plot; with `half_width`, an `hline`
  series at the scaled prediction variance of the target half-width (left
  out when far above the curve).

`evaluate.sample_size` returns `{formula, design_formula, table, notes}`.
`design_formula` is the model of the generated designs: the model without
terms with environmental or block factors. `table` has the columns Design,
Runs, Residual df, Lowest power, Runs for the target power (as `r × n`
replicates, up to 50; `> 50 × n` beyond), with `half_width` the fraction of
the design space with the target half-width, and Note. Its rows are the
evaluated runs (`Current runs` or `Design preview`, left out with a note
when no run has values for the model factors), each available design method
with default options, `Optimal (D), n runs`: the smallest run count whose
D-optimal design reaches the target power for every term, and with
`half_width`, `Optimal (I), n runs`: the smallest run count whose I-optimal
design reaches the half-width over the `fds` fraction. Rows that reach the
target power have emphasis `good`; rows whose model is not estimable,
`muted`.

## Optimisation

Derringer-Suich desirability over the responses with a goal (Responses
sheet).

| Method | Parameters | Result |
|---|---|---|
| `optimize.get` | — | `{env, fixed, goals, simulation}`. `env`: noise and environmental factors with `{id, name, symbol, role, categorical, levels, mode, value, mean, sd}`. `fixed`: controlled factors with `{id, name, symbol, categorical, levels, value}`. `goals`: `{name, goal, lower, target, upper}`. `simulation`: the stored simulation settings `{factors, coefficients, error, runs}`; `factors`: the numeric controlled factors that can vary, `{id, name, units, sd}` (`sd` text, empty when the factor does not vary). |
| `optimize.set` | `env`, `fixed`, `criterion` (see below) | Stores the settings. |
| `optimize.run` | `env`, `fixed`, `criterion` (optional, stored first), `solutions` (default 8) | `{table, solutions, notes, robust}`. `criterion`: `desirability` (default) or `probability` (maximise P(all goals), desirability as a tie-breaker; optimisation.md, Search criterion). The table has a column `<response> run SD` for each response with a variance model. `solutions`: `[{values, d, p_all}]` best first; `p_all` (column P(all goals)) is the probability that a new run at `values` lies within the limits of every goal (null when a response with a goal has no distribution of single runs). `robust`: desirability averaged over random factors. Controlled factors in no model (and not the parent of a conditional factor in a model) are held at their centre; a note names them. |
| `optimize.pareto` | `x`, `y` (response ids with goals for the plot; default the first two), `candidates` (100–20000, default 2000), `refine` (0–200, default 30) | `{table, solutions, plot, goals, notes}`. The Pareto front of the responses with goals (at least two), with the stored settings of the Optimize page: objectives −y (Maximize), y (Minimize), \|y − target\| (Target), distance outside the limits (In range) of the predicted mean. Random settings within the constraints, the nondominated ones, `refine` of them refined by an augmented Chebyshev scalarisation (each refined setting is no worse in every goal than its start); the front is the nondominated refined settings (10⁻⁹ of each range as tolerance). `table`: #, the decision factors, the predicted responses with goals, D; sorted by the first goal. `solutions`: `[{values, d}]` in the order of the table. `plot`: every evaluated setting and the front for `x` and `y`. `goals`: `[{id, name}]`. |
| `optimize.profile` | `values` (point), `band` (`none` default, `ci`, `pi`) | Desirability profiler: `{rows, desirability, values, uncertainty, p_all}`. `rows`: plot rows, one per response plus the desirability, with one plot per decision factor; the response plots have the band (none with random factors). `values`: predicted responses at the point. `uncertainty`: table of Response, Prediction, 95% CI, 95% PI (`—` with random factors, PI `—` for a GLM) and P(within limits), the probability that a new run lies within the limits of the goal. `p_all`: the probability for all goals, their product (null when not available). |
| `optimize.simulate` | `values` (point); optional `sd` (`{factor_id: sd}` in actual units, numeric controlled factors), `coefficients`, `error` (booleans), `runs` (100 to 100000), `seed` (default 1) | Monte Carlo simulation of runs around the point (optimisation.md, Simulation). The settings given are stored with the project (`sd` replaces the stored SDs). `{table, plots, notes, runs}`: `table` has Response, Mean, SD, 2.5%, Median, 97.5%, Outside limits (%) per modelled response and a Desirability row; `plots`: a histogram per response and of the desirability. |
| `optimize.control_law` | `factor`: id of an environmental factor | Best controlled settings over the range of the environmental factor: `{plots, formulas, table}`. `formulas`: fitted polynomial adjustment laws of the controlled factors that are not held, e.g. `Feed = 12 + 0.3*Humidity (R² = 0.998)`. |

Settings:

- `env`: `{factor_id: {mode, value, mean, sd}}` for noise and environmental
  factors.
  - `mode`: `fixed` holds the factor at `value` (default: its centre).
    `random` averages over a distribution: numeric factors use `mean` and
    `sd` (default: observed values), categorical factors weight their
    levels equally.
  - The default mode is `random` for noise factors and `fixed` for
    environmental factors.
- `fixed`: `{factor_id: text}` holds controlled factors at a value. Empty
  text frees the factor.
- `criterion`: `desirability` or `probability`; kept when left out
  (`optimize.get` returns it).

## Import and export

| Method | Parameters | Result |
|---|---|---|
| `import.preview` | `text`: CSV or other delimited text; or `data`: the bytes of a file in base64 (an .xlsx workbook or text) with `sheet` (optional worksheet name); `missing` (optional): list of cell texts that mean a missing value (default `NA`, `N/A`, `NaN`, `.`, `-`, `?`, `#N/A`, `missing`; compared without case) | `{delimiter, sheets, sheet, missing_marks, rows, columns, targets}`. `sheets`: the worksheets of a workbook (empty for text); `sheet`: the one read (by default the first with a header and a data row). `columns[]`: `{name, numeric, kind, missing, distinct, min, max, suggestion, sample}`; `kind`: `numeric`, `categorical`, `text` or `empty`; `missing`: empty or marked cells. `targets`: `[[key, label]]`. |
| `import.apply` | the source parameters of `import.preview`, `mapping`: one target key per column, `mode`: `append` (default) or `replace` | Imports runs; returns `{runs, new_factors, new_responses, skipped_cells, messages}`. Cells with a missing-value mark are empty. |
| `export.csv` | — | `{text}`: the runs sheet as comma-separated text with a header line. Text fields (header cells included) that start with `=`, `+`, `-`, `@`, a tab or a carriage return get a leading `'`, so that a spreadsheet does not read them as formulas; numbers, including negative ones, are written as they are. Numbers use the shortest text that reads back to the same value, with an exponent (`1e-300`) below 1e-7 and from 1e16 up; `-0` is written as `0`. |
| `export.report` | `format`: `html` (default), `pdf` or `docx`; `template`: `full` (default), `summary` or `data` | `{html}` for HTML, `{data}` (the file in base64) for PDF and Word. `full`: factors, constraints, design, runs, and per response the model, statistics, ANOVA, coefficients, variance model, equations and four plots, then the best three solutions of the optimiser (when a response has a goal); `summary`: one table of the models, the equations and the optimum; `data`: factors, responses and runs. The files hold no dates or names, and the same project gives the same bytes. |
| `export.r` | — | `{text}`: R script (base R, and the AlgDesign package when installed), see below. |
| `export.python` | — | `{text}`: Python script (numpy, scipy, pandas, statsmodels) with the same structure and comparison as the R script; Firth fits are not compared and there is no D-optimal comparison. |

The R script contains the runs in actual units, a `code()` function that
converts actual values to the engine's coded model columns (including
conditional factors), and for each response with a fit the model as an
`lm()` call with the response's transform. Running it prints the statistics,
the analysis of variance (partial tests, lack of fit), the coefficients with
confidence intervals and VIF, and the prediction at the centre point with
95% confidence and prediction intervals. Its last section holds the engine's
own values and lists those that differ from the R results by more than 1e-6
(relative); without differences it prints `<response>: all <n> values agree
with sdoe`. Model terms that are aliased in every column are left out of the
R formula. The script ends with a design evaluation: the runs that break each
constraint (base R), `AlgDesign::eval.design()` for the default model of
`evaluate.run` (D-efficiency, A and the standard error / σ of every
coefficient, compared with the engine's values as `Design evaluation: all
<n> values agree with sdoe`), and for comparison an `AlgDesign::optFederov()`
D-optimal design of the same size from a grid of the feasible region. The
AlgDesign parts run only when the package is installed.

Import target keys: `ignore`, `new_factor`, `new_env`, `new_noise`,
`new_response`, `meta:run`, `meta:std`, `meta:status`, `meta:note`,
`factor:<id>`, `response:<id>`. Headers in the export format
(`S: Name [units]`) map back to existing factors and responses. New factors
are continuous over the observed range when the column is numeric, and
categorical otherwise. Cells that do not fit their factor count as
`skipped_cells`, except in columns of conditional factors. Text columns
(many distinct values) are suggested as `ignore`.

Workbook cells give their values: numbers in full precision, cells in a date
or time format as `YYYY-MM-DD`, `YYYY-MM-DD hh:mm[:ss]` or `hh:mm[:ss]` (1900
and 1904 date systems), formulas as their saved results, booleans as `TRUE`
and `FALSE`. Files in the old Excel format (.xls) are rejected with a
message.

## Command log

The engine records the commands that change the project (from the last
`project.open`, `project.new` or `project.example`, which start the log).
`edit.undo` removes the last command from the log and `edit.redo` puts it
back. Commands that do not change the project are not recorded, nor are
`log.*`, `script.*`, `project.save` and `project.mark_saved`.

| Method | Parameters | Result |
|---|---|---|
| `log.get` | — | `{sdoe_script, commands, text}`: `commands` are `[{method, params, kind}]`; `text` is the script as JSON text (what Save command log writes). |
| `log.clear` | — | Empties the log. |
| `script.run` | `script`: a script object or its JSON text (or `commands`: a list of `{method, params}` or `[method, params]`); `skip`: kinds to leave out; `continue` (default false): go on after a failing command | Runs the commands in order through the JSON interface (each is recorded and undoable). `{commands, ran, skipped, failed, errors: [{index, method, error}]}`; without `continue` the first failure stops the script. |

Kinds: `project` (open, new, example), `setup` (`project.set`, sheets other
than runs), `data` (the runs sheet, `runs.*`, `import.*`, `design.add_run`),
`design` (other `design.*`), `analysis` (`model.*`, `analysis.*`), `optimize`
(`optimize.*`), `other`. Script files have the layout of `log.get`
(`sdoe_script` is the format version, 1).

## Plot format

Plots are geometry for any frontend to draw:

```
Plot    {title, x_label, y_label, x: Axis, y: Axis, series: [Series],
         heatmap: Heatmap|null, kind, legend, value_range, note}
Axis    {min, max, ticks: [{v, label}], hidden}
Series  {name, kind, x, y, labels, values, ids, color, dashed}
Heatmap {nx, ny, x0, x1, y0, y1, values, vmin, vmax, diverging,
         row_labels, col_labels}
```

- Plot `kind`: `xy`, `3d` (projected polygons) or `matrix`.
- Series `kind`: `points`, `line`, `linepoints`, `bars`, `band`, `hline`,
  `vline`, `segments`, `labels`, `polygons`, `histogram`, `errorbars`,
  `hbars`. A `band` fills between `y` and `y2`; NaN separates its pieces.
  `labels` of a `matrix` plot are centred in their cells.
- Heat map `diverging`: values on a diverging colour scale (e.g. −1 to 1).
- `values`: per-point or per-polygon values for colour mapping, with
  `value_range` as the colour scale.
- `ids`: run numbers for click-through.
- `color`: palette slot (0… series colours, −1 muted, −2 reference,
  −3 highlight).
- Heat map `values` are row-major from (x0, y0).

## Project file format

`project.save` produces JSON (format version 2):

```json
{
  "format": 2,
  "title": "Frozen samples",
  "notes": "",
  "factors": [
    {"id": 1, "symbol": "T", "name": "Temperature", "units": "°C",
     "kind": {"type": "continuous", "low": -20.0, "high": 20.0},
     "role": "controlled"},
    {"id": 2, "symbol": "D", "name": "Defrosting", "units": "",
     "kind": {"type": "categorical", "levels": ["Air", "Water"]},
     "role": "controlled",
     "condition": {"factor": 1, "op": "<", "values": [0.0]}}
  ],
  "responses": [
    {"id": 3, "name": "Texture", "units": "", "goal": "maximize",
     "lower": null, "target": null, "upper": null, "weight": 1.0, "importance": 3.0}
  ],
  "runs": [
    {"id": 4, "std_order": 1, "run_order": 1, "point_type": "optimal", "status": "planned",
     "settings": {"1": -20.0, "2": "Air"}, "responses": {"3": 7.5}, "note": ""}
  ],
  "models": {"3": {"terms": [[[1, 1]], [[2, 1]]], "transform": {"type": "none"}}},
  "mixture_total": 1.0,
  "design": {"method": "Optimal (custom)", "notes": ["…"], "model": [[[1, 1]]]},
  "optimize": {"env": {}, "fixed": {}},
  "constraints": [
    {"type": "linear", "terms": [[1, 1.0]], "op": "<=", "rhs": 15.0},
    {"type": "exclude", "clauses": [{"factor": 2, "op": "=", "values": ["Water"]},
                                    {"factor": 1, "op": "<", "values": [-10.0]}]}
  ],
  "next_id": 5
}
```

- `kind.type`: `continuous` and `mixture` (`low`, `high`), `discrete`
  (`levels`: numbers), `categorical` (`levels`: names).
- `role`: `controlled`, `noise`, `environmental`, `block`, `whole_plot`.
- `hard_to_change` (optional, default false): Changes = Hard.
- `condition` (optional): `factor` is the parent id; `op` is one of `<`,
  `<=`, `>`, `>=`, `=`, `!=`; `values` holds numbers, or level names for
  categorical parents.
- `goal`: `none`, `maximize`, `minimize`, `target`, `in_range`.
- `formula` (optional, omitted when empty): formula of a derived response;
  the runs hold its computed values.
- `status`: `planned`, `done`, `validation`, `test`, `excluded`.
- `settings`, `responses`: values keyed by factor or response id; a missing
  key is a missing value.
- Model terms: lists of `[factor_id, power]` pairs; the empty list is the
  intercept.
- `transform.type`: `none`, `ln`, `log10`, `sqrt`, `inverse`, or `power`
  with `lambda`.
- `family` of a model (left out for the normal distribution):
  `{"distribution": "binomial", "link": "probit", "trials": 7, "quasi": true,
  "firth": true}`; `distribution` is `normal`, `binomial`, `poisson`,
  `negative_binomial` or `gamma`; `link` (`identity`, `logit`, `probit`,
  `cloglog`, `log`; left out for the default), `trials` (a response id),
  `quasi` and `firth` are optional. `random_blocks` of a model (optional,
  default false): blocks are a random effect. `dispersion` of a model
  (optional, left out when empty): the terms of its variance model. A family that breaks the rules of
  `model.set`, trials from a missing response, or a transform with a
  non-normal distribution are errors.
- `optimize.env`: `{factor_id: {mode, value, mean, sd}}`;
  `optimize.fixed`: `{factor_id: value}`; `optimize.simulation` (optional,
  left out at the defaults): `{sd: {factor_id: sd}, coefficients, error,
  runs}`, the settings of the simulation (defaults: no SDs, both true, 10000);
  `optimize.criterion` (optional): `desirability` (default) or `probability`.
- `constraints` (left out when empty): `linear` with `terms`
  (`[factor_id, coefficient]`, actual units), `op` `<=` or `>=` and `rhs`;
  `exclude` with `clauses` in the form of `condition`.
- Top-level fields other than `format` and `next_id` may be left out and
  take their defaults.
- Format 1 files (saved by versions before 0.3.0) open unchanged: the
  fields added in format 2 take their defaults, and the project is saved as
  format 2. A format above 2 is an error (`the project was saved by a newer
  version`), and so is a constraint that refers to a missing factor or fails
  the checks above.
