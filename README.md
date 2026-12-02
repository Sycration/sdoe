# sdoe — design of experiments

A design-of-experiments application with a Rust engine and a Qt Quick desktop frontend.

```
core/      sdoe-core: all mathematics and project data handling (rlib + cdylib)
app/       sdoe-app: Qt Quick (QML) desktop frontend, uses sdoe-core as a crate
include/   sdoe.h: C header for the shared library
js/        sdoe.js: JavaScript interface to the WebAssembly build
web/       sdoe-qt-web: web server with the application for the browser built in
```

The engine contains the project data (factors, responses, runs, models,
settings), the undo history and every calculation. It contains no file system
code: its inputs and outputs are text (project JSON, CSV, reports), and
the frontend reads and writes the files.

## Building

Requirements: Rust 1.85+, Qt 6 (Core, Gui, Qml, Quick, QuickControls2) with
`qmake` on `PATH` (or `QMAKE=/path/to/qmake6`).

```sh
cargo run --release -p sdoe-app            # desktop application
cargo run --release -p sdoe-app -- my.sdoe # open a project file
cargo build --release -p sdoe-core         # shared library only
cargo test --release -p sdoe-core          # engine tests
```

Screenshot tours step through the interface and save pictures of the window
(`app/tours/README.md`):

```sh
QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QT_QUICK_CONTROLS_STYLE=Fusion \
  SDOE_SCREENSHOT_DIR=/tmp/shots SDOE_TOUR=app/tours/review.json ./target/release/sdoe
```

The JavaScript helpers of the interface (`app/qml/*.js`) and the Rust code of
the application have tests:

```sh
cargo test --release -p sdoe-app
for t in app/tests/*.test.js; do node "$t"; done
```

The shared library lands in `target/release/` as `libsdoe.so` (Linux),
`libsdoe.dylib` (macOS) or `sdoe.dll` + `sdoe.dll.lib` (Windows).

The WebAssembly build needs no glue code or bindings generator:

```sh
rustup target add wasm32-unknown-unknown
cargo build --release -p sdoe-core --lib --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/sdoe.wasm js/
# tests, and a comparison of every reply with the native engine:
cargo build --release -p sdoe-core --example replay
node js/test.mjs js/sdoe.wasm target/release/examples/replay
```

The application also runs in the browser: Qt for WebAssembly compiles it
(Qt Quick interface and engine) to `sdoe.wasm`, and `sdoe-qt-web`, a single
executable, serves it. The application runs in the browser; projects are
opened through the browser's file picker and saved as downloads.

```sh
sdoe-qt-web                          # http://127.0.0.1:8080/
sdoe-qt-web --listen 0.0.0.0:8080    # also for other computers
sdoe-qt-web --open                   # opens the default browser
```

`scripts/release.sh web` builds it (Qt for WebAssembly and emscripten in
matching versions; the script's header lists them). By hand: build
`sdoe-app` for `wasm32-unknown-emscripten` with `QMAKE` pointing at a qmake
for Qt for WebAssembly, then `SDOE_WEB_APP=<dir with sdoe.js, sdoe.wasm and
qtloader.js> cargo build --release -p sdoe-qt-web`. `app/build.rs` explains the
link settings.

The interface uses the desktop's Qt Quick Controls style (Windows, macOS,
`org.kde.desktop`/Breeze on KDE Plasma, Fusion elsewhere on Linux) and colours
from the system palette, including dark mode. On Linux, the desktop style
depends on the session environment (`XDG_CURRENT_DESKTOP`, `WAYLAND_DISPLAY`),
which terminals and launchers inside the desktop session provide.

## Releases

`scripts/release.sh` runs the engine tests and builds the release assets
into `dist/v<version>/`: the application as a Linux AppImage (glibc 2.28+),
a Windows zip and a universal macOS app bundle (Qt bundled), the library for
Linux x86_64 and ARM64 (glibc 2.28+), Windows x86_64, macOS (universal) and
Android (four ABIs), each with `sdoe.h`, `API.md` and
`LICENSE`, the WebAssembly module with `sdoe.js` and its TypeScript
definitions, `sdoe-qt-web` for Linux (static), Windows and macOS, plus
`SHA256SUMS`. It also writes draft release notes and prints
the `gh release create` command. `--add` builds selected steps into an
existing `dist/v<version>/`.

The Linux application is built in an AlmaLinux 8 container (podman or docker,
from `packaging/linux/Containerfile`) against the official Qt 6.8 LTS binaries,
so the AppImage and its bundled Qt need only glibc 2.28, the same as the Linux
libraries. The script builds the container image and downloads Qt on first use.

The macOS steps cross-compile with [osxcross](https://github.com/tpoechtrager/osxcross).
For the application, the script downloads Qt for macOS (with aqtinstall) in
the version of the host Qt, whose moc, rcc and QML tools generate the code.
The bundle is signed ad hoc by the linker, not with an Apple Developer ID;
`scripts/macho-signature.py` checks the signatures that arm64 Macs require. Its header lists the steps, the required
packages (Fedora names) and the settings.

## Documentation

[docs/](docs/README.md) describes every feature of the application: factors,
designs, models, the analysis statistics and optimisation, with examples.
The pages are compiled into the application, which displays them under
**Help > Documentation** with a search over all pages.

## API

Frontends drive the engine through JSON commands, from Rust
(`sdoe::Engine::call`), C (`sdoe.h`) or JavaScript (`sdoe.js`). [API.md](API.md) documents every
command, parameter, design option, sheet column, plot format and the project
file format.

## Capabilities

**Factors** — continuous, discrete numeric (fixed levels), categorical and
mixture components, each with a role:

- *Controlled*: set in the experiment and in production.
- *Noise*: set in the experiment, random in production (robust design).
- *Environmental*: cannot be set; measured at every run and modelled as a
  covariate (temperature of the day, raw-material batch, humidity…).
- *Block*: grouping created by blocked designs.

**Conditional factors** — a factor can apply only when another factor meets
a condition (`T < 0`, `M = Freeze, Flash`), e.g. a defrosting method that
only matters below freezing. Where it does not apply, its value stays blank
and its model terms are 0. See
[API.md](API.md#conditional-factors).

**Designs** — full factorial (mixed levels), 2-level fractional factorial
(minimum aberration, user generators, alias structure, fold-over),
Plackett-Burman (Hadamard orders up to 100+), definitive screening
(conference matrices), central composite (rotatable, orthogonal, face-centred,
spherical, inscribed, blocked), Box-Behnken, D/I/A-optimal coordinate exchange
for any factor mix and model (including augmentation of existing runs,
planning around known/forecast environmental values and Bayesian D-optimal
designs with potential terms), locally D-optimal designs for nonlinear models, optimal split-plot designs for hard-to-change
factors, extreme vertices of constrained regions, space-filling designs
(maximin Latin hypercube, uniform designs of small centred L2 discrepancy,
Sobol and Halton sequences, fast flexible filling of constrained regions),
mixed-level strength-2 orthogonal arrays, covering arrays of strength 2 to 6
for configuration testing, nested and crossed variance-component designs,
simplex lattice and centroid mixtures, Taguchi inner × outer orthogonal
arrays (L4–L32, L18, L25, L16 four-level), and augmentation by fold-over,
complementary fractions, axial points and replicates. **Recommend…** lists
candidate designs for the goal of a study and a run budget. Linear
constraints and excluded combinations restrict the region. Design evaluation
includes power, detectable effects and sample size.

**Environmental factors** — measured columns are highlighted for entry; models
include them as covariates; the analysis output includes a test of
environment × factor interactions with a note when they are significant;
optimisation either holds them at today's value or averages over their
distribution (robust optimisation); the *adjustment law* gives the best
controlled settings as fitted formulas of an environmental factor; *Next run*
computes the most informative (or best predicted) settings for the current
conditions.

**Analysis** — formula language (`A + B + A*B + A^2`, `(A+B+C)^2 - B*C`),
presets, hierarchical models, stepwise AICc, backward elimination, automatic
model and transform search ranked by predicted R² on the original scale,
ANOVA with lack of fit, coefficients with VIF and confidence intervals,
generalised linear models (binomial, Poisson, negative binomial, gamma; Firth
and quasi-likelihood), mixed models for split plots and random blocks (REML
with Satterthwaite degrees of freedom),
diagnostics, Box-Cox, Lenth/half-normal screening, leave-one-out and k-fold
cross-validation, validation and test runs, a side-by-side comparison of
candidate models, model averaging, variance models (the log of the variance as
a model of the factors, by REML), canonical analysis,
profiler, contours, 3D surfaces, interaction plots, signal-to-noise analysis,
and equations in actual or coded units as plain text, LaTeX, Excel, Python or
C. Several responses together: a summary of all models with a map of term p
values, principal components of the responses (saved as derived responses),
PLS regression with cross-validated components and VIP, and MANOVA (Pillai,
Wilks, Hotelling-Lawley, Roy). User-defined nonlinear models (Levenberg-Marquardt
with bounds, profile-likelihood intervals) and Gaussian-process (kriging)
models with Gaussian or Matérn 5/2 correlation, both used by the profiler and
the optimiser. Multi-objective optimisation shows the Pareto front of the goals,
and Bayesian optimisation proposes the next runs by expected improvement on a
Gaussian-process surrogate.

**Exploration** — before modelling: a summary of every column with missing
values, histograms and normal quantile plots with skewness and kurtosis, box
plots by group, a scatterplot matrix and a correlation heat map with p-values,
for all runs or the runs that satisfy a condition.

**Quality tools** — process capability (Cp, Cpk, Cpm, Pp, Ppk with intervals
and expected ppm); X̄–R, X̄–S, individuals, p, np, c, u, EWMA and CUSUM charts
with phase I limits and Western Electric or Nelson tests; gauge R&R (crossed
and nested, ANOVA method), gauge bias and linearity; Weibull, lognormal,
log-logistic and exponential life data with right censoring, accelerated life
models with factor terms and probability plots; normal and distribution-free
tolerance intervals; equivalence tests (TOST).

**Optimisation** — Derringer-Suich desirability over multiple responses with
goals, limits, weights and importance, or the probability of meeting every goal;
held factors; desirability profiler with
confidence and prediction bands; the probability that a run at a solution meets
each goal; Monte Carlo simulation of factor variation, model uncertainty and
run-to-run variation with defect rates and an interval on the desirability;
confirmation runs.

**Data entry** — spreadsheet editing with typing, Enter/Tab navigation,
clipboard exchange with spreadsheets, an always-present new row, level pickers,
undo/redo, derived responses computed from formulas, selection of runs by a
condition, sorting by any column, recoding and merging of values, CSV and
Excel (.xlsx) import with column mapping, type detection and missing-value
marks (also for observational data), CSV export.

**Reporting and reproducibility** — reports in PDF, Word and HTML (full,
summary and data-sheet templates); R and Python (statsmodels) scripts that
refit every model and compare the results with sdoe's; a command log saved as
a script that repeats an analysis on new data.

## Development aid

With `SDOE_SCREENSHOT_DIR=/some/dir`, the application loads the reactor
example, steps through the main views, saves a PNG of each and exits (works with
`QT_QPA_PLATFORM=offscreen`).

## License

The engine (`core/`) and the desktop application (`app/`) are licensed under the GNU General Public License v3.0. See
[LICENSE](LICENSE) for the full text. The web server `sdoe-qt-web` (`web/`) is licensed under the GNU Affero General Public License v3.0. See [web/LICENSE](web/LICENSE).

The engine includes the Liberation Sans and Liberation Mono fonts (`core/fonts/`), which it embeds in the PDF, Word and HTML reports. They are licensed under the SIL Open Font License 1.1; see [core/fonts/LICENSE](core/fonts/LICENSE). Release archives carry this licence as `LICENSE-fonts`.
