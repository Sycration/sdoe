# Screenshot tours

A tour drives the interface through a list of steps and saves a picture of
the window after the steps that name one, then quits. It is a development
aid for checking the interface without clicking through it.

```sh
SDOE_SCREENSHOT_DIR=/tmp/shots SDOE_TOUR=app/tours/review.json ./target/release/sdoe
```

Without a display (for example in a terminal session or CI), add
`QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software`, and
`QT_QUICK_CONTROLS_STYLE=Fusion` for a style that does not depend on the
desktop. `QT_FORCE_STDERR_LOGGING=1` prints the QML warnings (binding loops,
errors) and the tour's progress lines (`tour: …`). Without `SDOE_TOUR`, the
built-in tour of `Main.qml` runs (the reactor example through every page).

The pictures are `NN-<shot>.png` in `SDOE_SCREENSHOT_DIR`, numbered in order,
of the whole window with its menu, tabs and open dialogs.

## Tour files

A tour file is a JSON array of steps. Each step is an object; its keys run
in the order of this table, then the tour waits (`wait`, default 1200 ms, and
until background commands end) and saves the picture named by `shot`.

| Key | Value | Effect |
|---|---|---|
| `size` | `[width, height]` | Resizes the window. |
| `example` | `"reactor"`, `"blend"` | Loads a built-in example. |
| `open` | path | Opens a project file; relative paths start at the tour file's folder. |
| `call` | `[method, params]` or a list of them | Runs engine commands (API.md); errors are printed. |
| `tab` | `"setup"`, `"design"`, `"runs"`, `"explore"`, `"analysis"`, `"optimize"`, `"evaluate"`, `"quality"` or an index | Shows a page. |
| `design` | `{method, options}` | Selects a design method on the Design page with these options and previews it. |
| `response` | name | Selects a response on the Analysis page. |
| `analysisTab` | `"diagnostics"`, `"effects"`, `"profiler"`, `"surface"`, `"interaction"`, `"data"`, `"robustness"` or an index | Shows a tab of the Analysis page. |
| `multi` | `"summary"`, `"pca"`, `"pls"` or `"manova"` | Shows the analysis of all responses on the Analysis page at that tab (`response` returns to one response). |
| `nonlinear` | `true` | Opens the nonlinear model dialog of the Analysis page for the selected response. |
| `surface3d` | `true` | Shows the 3D surface. |
| `edit` | `[row, column, text]` | Starts editing a cell of the Runs sheet (`[-1, -1]` ends it). |
| `evaluate` | `{source, model, formula, snr, alpha, power, halfWidth, distribution, baseline, trials, theta, cv}` | Sets the Evaluate page controls and evaluates. |
| `sampleSize` | `true` | Opens the Sample size dialog. |
| `explore` | `{kind, column, by, columns, where}` | Sets the Explore page controls (column names) and shows the plot; `kind` is `"summary"`, `"distribution"`, `"box"`, `"scatter_matrix"` or `"correlation"`. |
| `quality` | `{kind, options, where}` | Shows the Quality page analysis `kind` (`capability`, `control`, `gauge`, `linearity`, `life`, `tolerance`, `equivalence`) with these options (column options by column name) and condition. |
| `select` | condition | Selects the runs of the Runs sheet that satisfy the condition. |
| `importFile` | path | Opens the import dialog on a file (delimited text or a workbook). |
| `reportOptions` | `true` | Opens the Export report dialog. |
| `recommend` | `{goal, budget}` | Opens the design recommendations of the Design page for a goal (a key of `design.goals`) and a run budget. |
| `nextRun` | `{suggest}` | Opens the Next run dialog on the Runs page; with `suggest` true, also computes a suggestion. |
| `improvement` | number of runs | Opens the Next run dialog with Expected improvement for the first response with the goal Maximize or Minimize and proposes that many runs. |
| `pareto` | `true` | Computes the Pareto front on the Optimize page (shows its tab). |
| `scriptFile` | path | Opens the Run script dialog on a saved command log. |
| `band` | `"ci"`, `"pi"`, `"none"` | Sets the band of the profilers (Analysis and Optimize pages). |
| `average` | `true`, `false` | Model averaging in the profiler of the Analysis page. |
| `compare` | `true` | Opens the model comparison of the selected response. |
| `optimize`, `law` | `true` | Runs the optimiser, the adjustment law. |
| `simulate` | `{sd, coefficients, error, runs}` | Sets the simulation controls of the Optimize page (`sd`: factor id to standard deviation) and simulates the selected solution. |
| `help`, `helpLink`, `helpSearch` | page, link, query | Opens the documentation window (use `"target": "help"` to save it instead of the main window). |
| `close` | `true` | Closes open dialogs and the documentation window. |
| `wait` | milliseconds | Delay before the picture. |
| `shot` | name | Saves a picture after the step. |

`review.json` visits the features added with constraints, augmentation,
power and GLMs; `uncertainty.json` the profiler bands, goal probabilities and
simulation; `validation.json` validation runs, model comparison and model
averaging; `variance.json` variance models and the probability criterion; `quality.json`
the Quality page with its examples; `narrow.json` visits every page at the smallest window size
(900 × 600).
