# Projects, setup and data

This page covers the project file, the Setup page (factors and responses), the Runs page (data entry, selecting, sorting and recoding runs), importing and exporting data, the reports, the R and Python scripts, and the command log.

Related pages: [exploring data](explore.md) for plots of the data before modelling, [designs](designs.md) for run generation, [models](models.md) for model terms, [analysis](analysis.md) for the statistics and [optimisation](optimisation.md) for goals and the Next run dialog.

## Projects

A project holds the title, notes, factors, responses, runs, the model chosen for each response, the last design and the optimisation settings. It is stored in one file with the extension `.sdoe` (JSON text). Developers can find the layout in [API.md](../API.md#project-file-format).

### File menu

| Item | Shortcut | Effect |
|---|---|---|
| New | Ctrl+N | Starts an empty project and shows the Setup page. |
| Open… | Ctrl+O | Opens a `.sdoe` file. |
| Open example | | Loads one of the two built-in examples (see below). |
| Save | Ctrl+S | Saves to the current file. Asks for a name when the project has none. |
| Save As… | Ctrl+Shift+S | Saves under a new name. The window then uses that file. |
| Import data… | | Reads a delimited text file (CSV) or an Excel workbook (.xlsx). See [Importing data](#importing-data). |
| Import from clipboard | | Reads delimited text from the clipboard. |
| Export runs (CSV)… | | See [Exporting runs as CSV](#exporting-runs-as-csv). |
| Export report… | | A report in PDF, Word or HTML. See [Reports](#reports). |
| Export analysis (R)… | | See [R script](#r-script). |
| Export analysis (Python)… | | See [Python script](#python-script). |
| Save command log… | | Saves the commands that led to the project as a script. See [Command log](#command-log-and-scripts). |
| Run script… | | Runs a saved command log on the current project. |
| Quit | Ctrl+Q | Closes the program. |

The shortcuts are the standard ones of the platform. The window title shows the file name, or "Untitled", and a dot when there are unsaved changes. New, Open, Open example and Quit then ask "Save changes to the current project?" with Save, Discard and Cancel.

In the web build, files are uploaded and downloaded through the browser instead of file dialogs, and Quit is absent.

Opening a file fails with a message when the file is not a project, was saved by a newer version of the program, or breaks a rule the sheets enforce (for example a continuous factor with Low not below High, a response with a lower limit above the upper limit, or a condition that refers to a missing factor).

### Pages

The tabs are Setup, Design, Runs, Explore, Analysis, Optimize, Evaluate and Quality. The View menu and Ctrl+1 to Ctrl+8 switch between them. The Explore page is described in [exploring data](explore.md), the Quality page in [quality tools](quality.md).

### Examples

File > Open example offers two projects with simulated data:

| Example | Content |
|---|---|
| Reactor with measured humidity | Temperature, Time, Catalyst (categorical), Stirring (discrete) and Humidity (environmental), responses Yield and Impurity, 26 runs from an optimal design, and a fitted Yield model. |
| Polymer blend (mixture) | Three mixture components (Resin, Hardener, Filler) with lower bounds, response Strength, and a simplex lattice design with data. |

An example opens on the Analysis page. The `examples/` directory of the source tree holds more projects, which File > Open… loads. Every project comes as a pair: `<name>-blank.sdoe` holds the factors, responses and the planned design without results, and `<name>-data.sdoe` holds the same project with simulated results, models and optimiser settings. The project notes of a data file describe the project. `field-datacentre-cooling-log-blank.sdoe` has no runs because the project has no design: its data file holds observational data.

### Undo and redo

Edit > Undo (Ctrl+Z) and Edit > Redo (Ctrl+Shift+Z or Ctrl+Y, depending on the platform) step through the changes to the project. Each of these is one step:

- one cell edit;
- one paste, one clear, one row insertion or deletion;
- one title or notes edit;
- one design application, import, randomisation, sort or recoding.

The history holds up to 200 steps. New, Open and Open example clear it. Saving does not clear it. After an undo the project counts as changed.

## Setup page

The Setup page has the project title, the Factors sheet, the Responses sheet, the Constraints sheet and a Notes field. The title is saved when the field loses focus; so is the notes text. The report and the R script include the title and the notes.

When the project has a mixture factor, a Mixture total field appears next to the title. It holds the sum that the mixture components must reach (default 1). It must be a positive number. Other text is rejected with an error, and the total keeps its value.

The sheets end with an empty row. Typing a name in that row adds a factor or response, and typing a constraint adds a constraint. Other cells of that row add an entry with a default name when a value is typed.

### Editing sheets

The Factors, Responses and Runs sheets share the same editing keys.

| Action | Effect |
|---|---|
| Type a character | Starts editing the current cell with that character. |
| Enter, F2 or double-click | Edits the current cell with its text selected. |
| Enter | Commits and moves down. |
| Tab, Shift+Tab | Commits and moves right or left. |
| Up, Down (while editing) | Commits and moves up or down. |
| Esc | Cancels the edit. |
| Arrow keys | Move the current cell. |
| Click, Shift+click, Ctrl+click | Select cells. |
| Click a row number | Selects the whole row. |
| Ctrl+A | Selects all rows. |
| Delete, Backspace | Clears the selected cells. |
| Ctrl+C, Ctrl+X, Ctrl+V | Copy, cut and paste (see below). |
| Right-click | Opens the context menu. |
| Drag a column border | Resizes the column. |

Cells of fixed choices (Type, Role, Goal, Status, categorical level columns) open a list. Typing a letter in such a cell selects the first entry that starts with that letter. Hovering over a column header shows a tooltip.

A rejected entry shows its reason in the status bar and leaves the cell unchanged.

**Context menu.** Copy, Paste, Clear, Insert row and Delete rows exist on every sheet. Insert row adds an entry at the current row. Delete rows deletes the selected entries. On the Runs sheet, Mark planned, Mark done and Exclude from analysis set the status of the selected runs.

**Clipboard.** Copy produces tab-separated text of the selected cells without a header, so the text pastes into spreadsheet programs. Paste reads text from the current cell onward. Rows beyond the end of the sheet add entries. The delimiter is a tab if the text contains one, otherwise a semicolon, otherwise a comma when the text has several lines. Cells that cannot be set are listed in the status bar (six at most); the other cells of the paste are applied.

Deleting rows from the Factors or Responses sheet also removes the data that depends on them:

- deleting a factor removes its values from all runs, the model terms that contain it, its optimisation settings, and the conditions of other factors that refer to it;
- deleting a response removes its values and its model.

### Factors

One row per factor. The columns are:

| Column | Meaning | Input |
|---|---|---|
| Symbol | Short name used in model formulas and conditions. | Starts with a letter; letters, digits and `_` only; unique without regard to case. New factors take A, B, C, … (I and O are skipped), then AA, AB, …. |
| Name | Full name. | Not empty. Appears in column headers, plots and reports. |
| Units | Free text, such as `°C`. | Optional. Shown in square brackets in headers. |
| Type | Continuous, Discrete, Categorical or Mixture. | Choice; see below. |
| Role | Controlled, Noise, Environmental, Block or Whole plot. | Choice; see below. |
| Low, High | Range of continuous and mixture factors. | Numbers with Low below High. Read-only for other types. |
| Levels | Values of discrete and categorical factors. | Comma-separated list. Read-only for other types. |
| Condition | Rule that makes the factor apply in some runs only. | See [Conditional factors](#conditional-factors). |
| Changes | Easy or Hard: a hard-to-change factor stays constant within each whole plot of a [split-plot design](designs.md#split-plot-optimal). | Choice, Controlled and Noise factors that are not mixture components. Default Easy. |

A new factor is Continuous on -1 to 1 with the role Controlled. Numbers accept a decimal point or a single decimal comma (`1,5`). Text such as `1,234` (one to three digits, a comma, three digits) is rejected, because it could be a thousands separator: write `1.234` or `1234`.

For a continuous factor, a Low at or above the current High moves High by the same amount, and a High at or below the current Low moves Low by the same amount. A range can therefore be entered in either order: to change -1 to 1 into 30 to 70, enter 30 in Low (High becomes 32), then 70 in High. For a mixture component, Low must stay below High and High above Low.

#### Types

| Type | Values | Notes |
|---|---|---|
| Continuous | Any number from Low to High. | |
| Discrete | One of at least two listed numbers, such as `200, 400, 600`. | Levels are sorted and duplicates are removed. Low and High show the smallest and largest level. Treated as a numeric factor with the range of its levels. |
| Categorical | One of at least two named levels, such as `X, Y`. | Level names may be separated by commas, semicolons or tabs. Duplicates are removed. Matching ignores case. |
| Mixture | A proportion between Low and High. | The components of a mixture must add up to the Mixture total. See [designs](designs.md) and [models](models.md) for how mixtures are designed and modelled. |

A type can also be entered by its first letters (`cat`, `mix`). Changing the type converts the existing values:

| Change | Result |
|---|---|
| Continuous to Discrete | Levels are Low, the midpoint and High. |
| Any type to Mixture | Low is 0 and High is the Mixture total. |
| Discrete to Categorical | The levels become their number texts. |
| Anything else to Categorical | Levels are `L1` and `L2`. |
| Categorical to a numeric type | The range is 0 to 1 (Discrete: 0, 0.5, 1). Run values that are not numbers are removed. |
| Categorical run values | A value that is not a level of the new list is kept and marked as an error on the Runs sheet. |

Model terms that no longer fit the new type are removed from the models, and so are conditions that no longer fit.

Editing the Levels of a categorical factor works in two ways:

- With the same number of levels, the levels are renamed by position. Run values and conditions follow the new names. Changing `Air, Water` to `Air, Steam` renames Water to Steam everywhere.
- With a different number of levels, run values keep their text. A value that is no longer a level is marked as an error.

#### Roles

| Role | Meaning |
|---|---|
| Controlled | The experimenter sets the factor in the experiment and in production. |
| Noise | The experimenter sets the factor in the experiment, but it varies at random in production. Used in robust design. |
| Environmental | The experimenter cannot set the factor. Its value is measured and entered for each run. It enters the model as a covariate. |
| Block | A grouping of runs, such as a day or a batch. Designs with blocks create this factor. |
| Whole plot | The whole plot of each run in a split-plot experiment: runs with the same value share the settings of the hard-to-change factors. Split-plot designs create this factor. It enters the analysis as a random effect ([models](models.md#random-effects)). |

Differences that follow from the role:

- Designs assign values to Controlled and Noise factors. Environmental and Block factors are not designed ([designs](designs.md)).
- Environmental factors accept new values. A categorical or discrete level that is entered or imported for an environmental factor is added to its level list. For other roles, a value outside the levels is rejected.
- The Low and High of an environmental factor give the expected range. Importing data widens a continuous environmental range to cover the imported values.
- Block and whole-plot factors and mixture components cannot be conditional, and other factors cannot depend on a block or whole-plot factor.
- Whole-plot factors are not model terms. **Randomize** on the Runs page keeps the runs of each whole plot together and randomises the order of the whole plots and of the runs within each.

The Runs page colours the columns by role: Environmental (measure), Noise and Response each have their own tint and header accent. Block columns have a tint without accent.

### Responses

One row per response. Name and Units describe the measured quantity. The remaining columns set the goal that the optimiser uses. See [optimisation](optimisation.md) for how they combine into a desirability.

| Column | Meaning | Default |
|---|---|---|
| Name | Not empty. | `R1`, `R2`, … for responses created from another column. |
| Units | Free text. | Empty. |
| Goal | None, Maximize, Minimize, Target or In range. | None. |
| Lower | Lower limit of acceptable values. | Empty: the observed minimum. |
| Target | Value to reach. Editable only when the Goal is Target. | Empty. |
| Upper | Upper limit of acceptable values. | Empty: the observed maximum. |
| Weight | Shape of the desirability curve. Below 1 is lenient, above 1 is strict. Limited to 0.1 to 10. | 1 |
| Importance | Relative importance in the overall desirability, 1 to 5. | 3 |
| Formula | Computes the response from other columns (a derived response); empty for a measured response. See below. | Empty. |

Checks: Lower must not exceed Upper, Target must lie between Lower and Upper, and Weight must be positive. Empty Weight and Importance fall back to the defaults. Values outside the limits of Weight and Importance are brought to the nearest limit.

#### Derived responses

A response with a formula takes its values from the other columns of each run, for example a yield from a mass and a purity, or a ratio of two measurements. The Runs sheet shows its values as read-only cells, and they follow every change of the columns the formula uses. A derived response is fitted, explored and optimised like a measured one.

| Element | Examples |
|---|---|
| Columns | A factor symbol (`A`), a factor or response name (`Purity`), or `Run`, `Std`, `Type`, `Status`. Names with spaces or operator characters go in double quotes, backquotes or square brackets: `"Extract mass"`, `[Gloss 60°]`. Factors give their values in actual units. |
| Numbers | `10`, `0.5`, `1e-3`. |
| Arithmetic | `+`, `-`, `*`, `/`, `^` (power), parentheses. |
| Functions | `ln(x)` (also `log`), `log10`, `log2`, `exp`, `sqrt`, `abs`, `round(x)` or `round(x, digits)`, `pow(x, y)`, `min(…)`, `max(…)`, `mean(…)`, `sum(…)`, `if(condition, a, b)`. |
| Conditions | `=`, `!=`, `<`, `<=`, `>`, `>=`, `and`, `or`, `not`. Text in single quotes (`'Ethyl acetate'`); a single word that names no column is also text (`Solvent = Ethanol`). A condition is 1 when true and 0 when false. |

Where a column the formula uses is empty, or the result is not a finite number (a logarithm of 0, a division by 0), the value is missing. A formula may use another derived response, but not itself, directly or through others. Clearing the formula keeps the current values as measured ones. When a column the formula uses is deleted or renamed, the formula no longer reads and its values become empty until the formula is corrected.

Example: with the responses `Extract mass` (g from 10 g of plant material) and `Purity` (%), the formula `"Extract mass" * Purity * 10` gives the mass of active recovered in mg (`examples/chem-extraction-explore-data.sdoe`). `ln(Viscosity)`, `Yield / (Yield + Impurity)` and `if(Catalyst = 'Pd-A', Yield, Yield - 2)` are other formulas.

The R script reads the values of a derived response like measured ones; a comment above the data names the formula.

### Conditional factors

A conditional factor applies only when another factor (its parent) meets a condition. A defrosting method matters only when the temperature is below 0, and a catalyst loading matters only when a catalyst is used.

Type the condition in the Condition column.

| Parent type | Operators | Examples |
|---|---|---|
| Continuous, Mixture | `<`, `<=`, `>`, `>=` with one number | `T < 0`, `Temp >= -5` |
| Discrete | `<`, `<=`, `>`, `>=` with one number; `=`, `!=` with a list of levels | `N <= 2`, `N = 1, 3` |
| Categorical | `=` (any of the levels) and `!=` (none of the levels) | `M = Freeze, Flash`, `M != Air` |

Rules for the text:

- The parent is named by symbol or by name. Case is ignored.
- `==` and `<>` are accepted for `=` and `!=`; `≤`, `≥` and `≠` for `<=`, `>=` and `!=`.
- List items are separated by commas or semicolons.
- The sheet shows the condition with the parent's symbol, whatever name was typed. If the parent's symbol changes later, the condition follows the factor.
- A condition can depend on a factor that is itself conditional. The factor then applies only where all of its ancestors apply.
- Clearing the cell removes the condition.

An entry is rejected when the condition:

- refers to the factor itself, an unknown factor or a block factor, or creates a cycle;
- sits on a block factor or a mixture component;
- uses an operator that does not fit the parent (`<` on a categorical factor, `=` on a continuous one);
- names a value that is not a level of the parent;
- holds for every value or for no value of the parent;
- has a threshold outside the parent's range. `<=` at the low end and `>=` at the high end are allowed.

Messages from a project with Temperature (A, -20 to 20), Defrosting (B, categorical: Air, Water) and Pressure (C):

| Condition typed for Pressure | Message |
|---|---|
| `Temperature < 40` | the value must lie inside the range of A (-20 to 20) |
| `Temperature = 0` | A is continuous; use <, <=, > or >= |
| `Defrosting < 1` | B is categorical; use = or != with its levels |
| `Temperature` | write a condition such as T < 0 or M = A, B |

The program removes a condition when its parent is deleted, or when a change of the parent's type, levels or role makes the condition invalid. A change of the parent's range keeps the condition.

#### Example

```
Symbol  Name         Type         Low/High or Levels   Condition
A       Temperature  Continuous   -20 to 20
B       Defrosting   Categorical  Air, Water           A < 0
```

Defrosting applies in runs with a temperature below 0 only.

#### What happens where the factor does not apply

- **Runs sheet.** The cell is blank, has the background of the page and cannot be edited. It does not count as a missing value. Text typed or pasted into it does not raise an error. A value that fits the factor is kept and reappears when the factor applies again. Other text, such as `n/a`, leaves the cell empty.
- **Model.** Every model column that contains the factor is 0 in that run. For a numeric factor, 0 is the coded centre. For a categorical factor, 0 means no contrast. The effects of the factor come from the runs where it applies. See [models](models.md).
- **Designs.** Designs leave the factor blank in the runs where it does not apply ([designs](designs.md)).
- **Equations, optimisation, reports.** Equations in actual units come as one equation per region. Tables show a dash for the factor. The report gains an Applies when column. The R script gives NA.

#### Example of entered runs

With the factors above, a paste starting at the Temperature column of the Runs sheet:

```
-20	Air
-20	Water
20	Air
```

The first two rows are kept. In the third row the temperature is 20, so Defrosting does not apply and the pasted `Air` is not stored.

### Constraints

Constraints remove part of the factor region: settings that the process cannot run, that are unsafe or that make no sense. A reactor may not run at the highest temperature and the highest pressure together; a formulation needs its filler and plasticiser below a combined share; a catalyst may not work below a temperature. Type one constraint per row of the Constraints sheet.

| Kind | Form | Examples |
|---|---|---|
| Linear | Terms joined by `+` and `-`, an operator `<=` or `>=`, another linear expression. A term is a number, a factor, or a number times a factor (`2*A`, `2 A`, `0.5*Pressure`). | `Temperature + 4*Pressure <= 260`, `Filler - 2*Plasticiser >= -0.2`, `A + 5 <= B` |
| Excluded combination | `not`, then clauses joined by `and` (or `&`), optionally in parentheses. Each clause has the form of a [condition](#conditional-factors). | `not (Catalyst = Ni and Temperature < 150)`, `not (M = Air, Water and N = 3)` |

Rules:

- Linear constraints use the factor values in actual units, the same as on the Runs sheet. Continuous, discrete and mixture factors can appear; categorical factors cannot (use an excluded combination for their levels). `<` and `>` are accepted and mean the same as `<=` and `>=`; `≤` and `≥` are accepted too. Terms of both sides move to the left: `A + 5 <= B` is shown as `A - B <= -5`.
- An excluded combination removes the settings where every clause holds. The clauses can name categorical, discrete and numeric factors.
- Constraints apply to controlled and noise factors; environmental and block factors are not set by a design.
- Factors are named by symbol or name, as in conditions; names with spaces go in backquotes or double quotes. The sheet shows the constraint with symbols and follows renames of symbols and of categorical levels.
- **Type** shows Linear or Excluded combination. **Runs breaking it** counts the runs (not excluded) that do not satisfy the constraint; the cells of the factors of a broken constraint have the warning colour on the Runs sheet.
- Clearing the text, or deleting the row, removes the constraint. **Insert row** is not available on this sheet.

An entry is rejected when:

- it has an equality (`=`) or a chain of comparisons (`0 <= A + B <= 1`); enter two constraints instead;
- a term multiplies two factors, or a factor appears in no term;
- it names an unknown factor, a categorical factor in a linear constraint, or an environmental or block factor;
- no setting within the factor ranges satisfies it, or every setting does (then it does not restrict the region). This check uses the ranges of the single factors; whether all constraints together leave a region shows when a design is made.
- a clause of an excluded combination breaks the rules of conditions (a value that is not a level, a clause that holds for every value).

The program removes a constraint when one of its factors is deleted, or when a change of type, levels or role makes it invalid. A change of a range keeps the constraint.

Where constraints take effect:

- **Designs.** Optimal designs, extreme vertices designs and the augmenting designs are built inside the region (see [designs](designs.md#constraints)); the other design types leave out the runs that break a constraint, and a note gives their number.
- **Evaluate page.** The prediction variance, the fraction of design space plot and G-efficiency cover the feasible region only; a warning lists runs that break a constraint.
- **Optimize page and Next run.** The search stays inside the region ([optimisation](optimisation.md#search)).
- **Report.** The report lists the constraints with the number of runs that break each.

**Example.** For the example project `chem-hydrogenation-constrained`:

```
Constraint                                   Type                   Runs breaking it
A + 4*B <= 260                               Linear                 0
not (C = Ni and A < 150)                     Excluded combination   0
```

with A the temperature (120 to 200 °C), B the pressure (5 to 25 bar) and C the catalyst. At 25 bar the temperature stays at or below 160 °C, and nickel runs at 150 °C or more.

## Runs page

The Runs page is the run sheet: one row per run, and an empty row at the end for new runs.

### Columns

| Column | Content | Editable |
|---|---|---|
| Run | Run order. | No |
| Std | Standard order, as given by the design. | No |
| Type | Point type: `factorial`, `axial`, `center`, `optimal`, … from a design, `added` for a run typed in or inserted, `imported` for a run from a CSV file. | No |
| Status | Planned, Done, Validation, Test or Excluded. | Yes |
| One column per factor | Value in actual units. The header reads `Symbol: Name [units]`. | Yes |
| One column per response | Measured value. The header reads `Name [units]`. | Yes, except derived responses |
| Note | Free text. | Yes |

Typing in the empty row adds a run with the point type `added`. The Run, Std and Type cells are read-only.

### Cell colours

| Appearance | Meaning |
|---|---|
| Yellow tint | A value is missing: a factor setting that is empty, or a response without a measurement. |
| Warning colour text | A continuous or mixture value outside the range of its factor, or a value of a factor in a constraint that the run breaks. The value is still used. |
| Error colour text | A categorical value that is not a level. |
| Grey text, struck through for responses | The run is Excluded. |
| Empty, flat cell | The factor does not apply in this run. |
| Grey text | Read-only cell. |

### Entering values

| Column type | Accepted input |
|---|---|
| Continuous, mixture | A number. A value outside the range is accepted and flagged. |
| Discrete | One of the levels. The editor is a drop-down with free entry. A value that is not a level is rejected, except for an environmental factor, which gains the level. |
| Categorical | One of the levels, chosen from a list. Matching ignores case. A value that is not a level is rejected, except for an environmental factor, which gains the level. |
| Response | A number. |

Clearing a cell removes the value. Entering a response value sets a Planned run to Done. Clearing the response does not set it back to Planned.

The status bar below the sheet shows "N of M runs done", with a progress bar. Runs with the status Done, Validation or Test count.

### Excluded runs

Status Excluded leaves a run out of all analyses. The row stays in the sheet and in the CSV export. In the R script the run stays in the `runs` table and is dropped from the fit by the `keep` vector (runs with the status Planned or Done). Use Exclude from analysis in the context menu, or set the Status cell, for outliers and failed runs. Set the status back to Done to include the run again.

### Validation and test runs

Status **Validation** or **Test** leaves a measured run out of the fits, like Excluded, but the fitted models predict it, and the Analysis page reports how well (see [analysis.md](analysis.md#validation-statistics)):

- **Validation** runs serve to compare and choose models: the model comparison ranks the candidates by their validation error when there are validation runs ([models.md](models.md#comparing-models)).
- **Test** runs serve to check the chosen model once at the end. A test error that is used to choose between models becomes a validation error and loses its meaning.

Set the status in the Status cell, with Use for validation or Use for test in the context menu of the selected rows, or at random with **Validation split…** above the sheet. The dialog takes the percentage of validation runs (default 20) and of test runs (default 0). Of the runs with the status Done, Validation or Test, round(percentage × runs / 100) become validation and test runs at random (a fixed seed: the same project gives the same split), and the others Done. Planned and Excluded runs keep their status. A split of 0 % and 0 % sets every held-out run back to Done.

Held-out runs count in the default goal limits (the observed range) and in the data plots, but not in design evaluation, augmentation or the Next run dialog, which describe the runs the models are fitted to. Leaving runs out costs degrees of freedom: in a small designed experiment the cross-validation statistics, which use every run, are often the better check.

### Buttons

| Button | Effect |
|---|---|
| Randomize order | Assigns a random run order and sorts the sheet by it. When the project has a block factor, runs stay grouped by block and the order is random within each block. Each use gives a new order. |
| Sort > By run order | Sorts the rows by the Run column. |
| Sort > By standard order | Sorts the rows by the Std column. |
| Sort > By column… | Sorts the rows by a factor or response column, ascending or descending. See below. |
| Select… | Selects the rows that satisfy a condition. See below. |
| Recode… | Replaces values of a column. See below. |
| Next run… | Suggests settings for one more run given the current environmental conditions. Enabled when the project has factors. See [optimisation](optimisation.md). |
| Import… | Opens the import dialog. |
| Export… | Exports the runs as CSV. Enabled when there are runs. |

Sorting changes the row order only. It does not renumber the runs.

### Selecting, sorting and recoding runs

**Select…** takes a condition and selects the rows of the runs that satisfy it, for example `Temperature > 50 and Solvent = 'Ethyl acetate'`, `Status = Done and Purity < 60` or `not (A = 30)`. The selected rows then take the actions of the context menu: Delete rows, Copy, Exclude from analysis, Use for validation, and so on. The status bar reports the number of runs selected. A condition uses the columns, functions and operators of [derived responses](#derived-responses); a run whose value is missing for a comparison does not satisfy it. The status of a run does not matter: excluded runs are selected too when they satisfy the condition. The same conditions limit the plots of the [Explore page](explore.md).

**Sort > By column…** sorts the runs by one factor or response column, ascending or (with Descending) descending. Numbers sort by value, categorical values by the order of their levels, and empty cells come last in both directions. Runs with equal values keep their order, so sorting by a second column and then by a first one orders by the first and then the second. Sorting is one undo step.

**Recode…** lists the distinct values of a column with the number of runs that hold each, and a field for each new value. Fill in the fields of the values to change and choose OK; empty fields keep their values.

| Column | Effect |
|---|---|
| Categorical factor | A new name renames the level everywhere: in the runs, the level list, conditions and constraints. The name of another level merges the two levels into that one (levels without runs are listed too, so that they can be merged). At least two levels must remain. |
| Numeric factor or response | Replaces each listed value by the new number. `NA` clears the cells. A discrete factor accepts only its levels. |

Derived responses cannot be recoded. Recoding is one undo step, and the status bar reports the number of cells changed.

## Importing data

File > Import data… reads a delimited text file (CSV, TSV) or an Excel workbook (.xlsx). File > Import from clipboard reads text from the clipboard, for example cells copied from a spreadsheet program. The Import… button of the Runs page is the same as Import data…. Both open the Import data dialog.

Requirements for the data: the first row holds the column headers, and the rows below it hold one run each.

### Workbooks

From a workbook (.xlsx, as saved by Excel, LibreOffice and most spreadsheet programs) the dialog reads one worksheet: the first one with a header row and at least one data row. When the workbook has several worksheets, a list at the top of the dialog chooses another. Cells give their values as shown in the sheet's data, not their formatting:

- numbers in full precision (`0.1`, not a rounded display such as `0.10`);
- dates and times in a date or time format as `2024-12-01`, `2024-12-01 12:30` or `09:00` (a date column is therefore text, suggested as Ignore);
- formulas as their last calculated results, as saved in the file;
- booleans as `TRUE` and `FALSE`, and error values as their text (`#DIV/0!`).

Files in the older Excel format (.xls) and OpenDocument spreadsheets (.ods) cannot be read: save them as .xlsx or CSV first.

### Delimited text

Requirements for the text:

- a header line and at least one data line;
- a delimiter that the program detects from the first lines: tab, semicolon or comma;
- double quotes around fields that contain the delimiter or line breaks; `""` inside quotes stands for one quote;
- empty lines are skipped, and a leading byte-order mark is ignored.

The decimal separator is a point. A single decimal comma is also read (`1,5`) when the text has no point, so with a comma delimiter, write such numbers in quotes or use a semicolon as the delimiter. With a semicolon delimiter every comma inside a number is a decimal comma (`1,234` is 1.234); with any other delimiter `1,234` is not read as a number, because it could be a thousands separator.

### The dialog

The dialog shows the row and column counts and one line per column: the header, the detected type, up to three sample values and a list of targets. Choose the target for each column.

| Detected type | Meaning |
|---|---|
| numeric | Every value is a number. |
| categorical | Text with few distinct values (at most 12 or half the values, and fewer than the values). |
| text | Text with many distinct values, such as identifiers, dates or notes. |
| empty | No values. |

The type is followed by the number of missing cells, if any.

**Missing**: the field at the top lists the cell texts that mean a missing value, separated by commas, compared without regard to case. The default list is `NA, N/A, NaN, ., -, ?, #N/A, missing`. Such cells are imported as empty cells, so a numeric column with a few `NA` cells stays numeric. Empty cells are always missing. Edit the list and leave the field to update the preview.

| Target | Effect |
|---|---|
| Ignore | The column is not imported. |
| New controlled factor | Creates a factor with the role Controlled. |
| New environmental factor | Creates a factor with the role Environmental. |
| New noise factor | Creates a factor with the role Noise. |
| New response | Creates a response. |
| Run order, Standard order | Sets the order numbers of the runs. |
| Status | Sets the status (Planned, Done, Validation, Test or Excluded; the first letters suffice). |
| Note | Sets the run note. |
| Factor *symbol*: *name* | Fills an existing factor. |
| Response *name* | Fills an existing response. |

Each existing factor, response or run field accepts one column. If two columns share a target, the dialog shows "More than one column has the same target." and the Import button stays disabled. Several columns may be ignored or create new factors.

Choose Append runs (default) to add the rows after the existing runs, or Replace runs to remove all existing runs first. Replace runs keeps the factors, responses and models. The status bar then reports "Imported N runs." followed by messages.

### Suggested targets

The dialog suggests a target for each column. Before matching, the program removes a `Symbol: ` prefix and a ` [units]` suffix from the header.

| Header (case ignored) | Suggestion |
|---|---|
| Name of an existing factor | That factor |
| Name of an existing response | That response |
| `run`, `run order`, `runorder` | Run order |
| `std`, `std order`, `standard order`, `stdorder` | Standard order |
| `status` | Status |
| `note`, `notes`, `comment` | Note |
| `type`, `point type` | Ignore |
| A column with no values | Ignore |
| A text column (many distinct values) | Ignore |
| The last numeric column, when the project has no response yet | New response |
| Anything else | New controlled factor |

A file exported with Export runs (CSV)… therefore maps back onto the same factors and responses. The suggestions are only a start: change them in the dialog.

### What the import creates

- A new factor from a numeric column is Continuous from the smallest to the largest value of the column. If all values are equal, High is Low + 1.
- A new factor from any other column is Categorical. Its levels are the distinct values in order of first appearance. A column with a single value gets an extra level `Other`. A numeric column with one stray entry that is not a missing-value mark, such as `none`, therefore becomes categorical, with every value as a level.
- New factors get the next free symbol. The name is the header, without `Symbol: ` prefix and ` [units]` suffix. Units are left empty and must be filled in afterwards. Text in parentheses, such as `(C)`, stays in the name.
- A new response takes the header as its name and the default goal settings.
- Imported runs have the point type `imported`.
- Empty cells and cells with a missing-value mark leave the value missing.
- Without a Status column, a run with a response value is Done and any other run is Planned.
- Without Run order or Standard order columns, the numbers continue after the highest existing number (Append) or start at 1 (Replace).

For an existing factor, a cell that cannot be read is left empty and counted. After the import the status bar reports the count ("N cells could not be read and were left empty."). A cell is unreadable when:

- a number column holds text, or a response cell is not a number;
- a categorical or discrete value is not one of the levels. An environmental factor gains the level instead, and the cells of a conditional factor are skipped without a count (marks such as `n/a`).

These are the same rules as for entering a value on the Runs sheet.

Ranges: an environmental factor widens to cover the imported values. For a controlled or noise factor the range stays. The status bar then shows "Some values of *name* lie outside its range." and the Runs sheet marks those cells.

### Example: importing observational data

A cooling log recorded without a design:

```
Date,Inlet temp (C),Fan speed,Mode,Power kW
2026-01-03,18.5,40,Eco,52.1
2026-01-04,21,55,Eco,58.4
2026-01-05,24.5,70,Boost,71.9
2026-01-06,19,55,Boost,66.0
```

The program suggests Ignore for `Date` (a different text in every row), New controlled factor for the next three columns and New response for `Power kW`. A mapping that fits the log:

| Column | Target | Result |
|---|---|---|
| Date | Ignore | |
| Inlet temp (C) | New environmental factor | Continuous, 18.5 to 24.5. Measured, not set. |
| Fan speed | New controlled factor | Continuous, 40 to 70. |
| Mode | New controlled factor | Categorical: Eco, Boost. |
| Power kW | New response | Response `Power kW`. |

The import creates 4 runs of the point type `imported` with the status Done. Rename the factors, enter their units and set the roles and ranges on the Setup page.

If the Fan speed column held `n/a` in one row, the cell would count as missing (`N/A` is in the default list of missing values) and the column would stay numeric. A mark that is not in the list, such as `none`, would make the column categorical with the levels `40, 55, 70, none`: add it to the Missing field to keep the column numeric.

Observational data has no design: the factor settings are whatever occurred. The run table then lacks the balance of a designed experiment, and the factors can be correlated with each other. [Analysis](analysis.md) explains the variance inflation factors that show this.

## Exporting runs as CSV

File > Export runs (CSV)… (also the Export… button of the Runs page) writes the run sheet as a comma-delimited file with a header line.

- The columns are those of the Runs sheet: Run, Std, Type, Status, the factors (`A: Temperature [°C]`), the responses (`Texture [unit]`) and Note.
- All runs are written, including Excluded runs.
- Numbers are written at full precision.
- Cells that are missing or where a conditional factor does not apply are empty.
- Fields that contain a comma, a quote or a line break are quoted.

Example for the project with the conditional Defrosting factor:

```
Run,Std,Type,Status,A: Temperature [°C],B: Defrosting,Texture,Note
1,1,added,Done,-20,Air,7.5,
2,2,added,Done,-20,Water,8.1,
3,3,added,Done,20,,6.2,
4,4,added,Done,20,,6,
5,5,added,Planned,5,,,
```

The file imports again through the import dialog, which maps its headers back to the factors and responses of the project. Units are not recovered for new factors (see above).

## Reports

File > Export report… asks for a template and a format, then for a file name (in the browser the file is downloaded).

| Template | Content |
|---|---|
| Full report | The project title and notes; the factors; the constraints with the number of runs that break each; the design method and notes; the run table (Run, Std, Status, factors, responses, Note; excluded runs in grey); for each response its formula (derived responses), model and transform, warnings, statistics including the cross-validation and validation errors, the analysis of variance (or deviance, F tests or Wald tests), the coefficients in coded units, the variance model's coefficients when there is one, the equation in actual units (one per region for conditional factors), the stationary-point or canonical analysis, and four plots: predicted against actual, normal plot of residuals, Pareto chart of effects and residuals against predicted values; and the optimisation. |
| Summary | Title and notes, the factors, the number of runs, one table of the models (model, runs used, R², adjusted and predicted R², standard deviation), the equations in actual units, and the optimisation. |
| Data sheet | The factors, the responses with their goals and formulas, and the run table: a record of the experiment, for example for a lab notebook. |

The **optimisation** section appears when a response has a goal. It lists the best three solutions of the optimiser with its current settings (criterion, held factors, environmental values), as on the Optimize page.

| Format | Properties |
|---|---|
| PDF | A4 pages with page numbers. Tables break across pages with their header repeated; a table too wide for the page is set in a smaller type and, if still too wide, split into groups of columns, each led by the first column. Plots are vector graphics, two per row. The text is set in Liberation Sans and Liberation Mono, embedded in the file (the characters it uses), so that it looks the same everywhere and can be searched and copied. Characters that the fonts lack show as a box. |
| Word (.docx) | Styled headings (Title, Heading 1, Heading 2; they appear in Word's navigation pane), paragraphs, tables with repeated header rows, and the plots as SVG pictures. Word 2016 and later and LibreOffice show the plots; older programs show blank boxes in their place. The text is set in Liberation Sans and Liberation Mono, which the file embeds in full, so that it looks the same and stays editable on computers without these fonts (Word may ask to allow embedded fonts). Edit the styles to change the look of the whole document. |
| HTML | One self-contained file with SVG plots that shows in any browser, with the Liberation fonts embedded (the characters it uses). |

The report uses the model that is currently set for each response (the default model of the design unless it was changed on the Analysis page). A response without a usable fit shows the reason in place of the results. Excluded runs are left out of the fits. The files hold no author, dates or other details of the computer that wrote them, and the same project gives the same file. The fonts come with the program (Liberation Sans and Liberation Mono 2.1.5, SIL Open Font License 1.1). The statistics are explained in [analysis](analysis.md).

## R script

File > Export analysis (R)… writes a script, `analysis.R` by default, that repeats the model fits in R and checks the results of sdoe against R. Use it to confirm the numbers independently or to continue the analysis in R. The script requires R 4.0 or newer. The design evaluation at the end uses the [AlgDesign](https://cran.r-project.org/package=AlgDesign) package and Firth fits use the [brglm2](https://cran.r-project.org/package=brglm2) package when they are installed (`install.packages(c("AlgDesign", "brglm2"))`); negative binomial fits use MASS and mixed models nlme, which come with R; everything else uses base R.

Run it with `Rscript analysis.R`, or source it in an R session. It prints the results for each response and ends with a comparison.

### Structure

| Section | Content |
|---|---|
| Header comments | Title, notes, factor and response list with their R names, the design method. |
| Runs (actual units) | The data frame `runs`, written as an inline table. Factor columns are named by symbol (`A`, `B`, …), response columns by name made into valid R identifiers (`Tensile strength (MPa)` becomes `Tensile_strength_MPa`). Values of conditional factors are `NA` where the factor does not apply. |
| Coding | The function `code()`, which converts actual values to the coded model columns exactly as sdoe does: continuous and discrete factors to -1 … +1, mixture components to pseudo-components, categorical factors to sum-to-zero effect coding, conditional factors to 0 where they do not apply. The vector `keep` removes Excluded runs. |
| Analysis | The function `analyse()`, then for each response a call of `lm()` with the model of sdoe (including its transform and the back-transformation of predictions). Terms that sdoe aliases are left out of the formula and listed in a comment. Responses with another [distribution](models.md#response-distributions-generalised-linear-models) use `glm()` with the family and link (`cbind(successes, trials - successes)` with a trials response; `MASS::glm.nb()` for the negative binomial shape, then `glm()` with that shape held) and the function `analyse_glm()`, which prints the GLM statistics, the analysis of deviance (partial `drop1()` tests), the coefficients with Wald intervals and the mean at the centre point with its confidence interval. A Firth fit uses the brglm2 package (`method = brglm2::brglmFit, type = "AS_mean"`) and is compared only when brglm2 is installed; otherwise the script prints how to install it. Responses with a [variance model](models.md#variance-models) use `lm()` for the model matrix and the function `analyse_dglm()`, which refits the model with `statmod::remlscore()` (the statmod package; then undamped scoring steps to the zero of the REML score) and prints Wald tests and the coefficients of both models, the variance model's rows starting with `var:`. Responses with [random effects](models.md#random-effects) use `nlme::lme()` (REML, whole plots nested in blocks) and the function `analyse_mixed()`, which computes the Satterthwaite df from the exact derivatives of the REML criterion. |
| Comparison with sdoe | The values that sdoe computed, and `check()` calls that compare them with the R results. |
| Design evaluation | The runs that break each [constraint](#constraints), the design evaluated with AlgDesign, and a D-optimal design from a grid of the region for comparison (see [below](#design-evaluation)). |

Responses without a fit in sdoe get a comment `# No fit in sdoe: …` and no R model.

### Output of one response

For each response, the script prints:

1. Statistics: runs, standard deviation, mean, coefficient of variation, R², adjusted R², predicted R², adequate precision, PRESS, AICc and BIC;
2. the analysis of variance with partial tests per term, lack of fit and pure error where replicates exist, and the corrected total;
3. the coefficients in coded units with standard errors, t values, p values, 95% confidence intervals and variance inflation factors;
4. the prediction at the centre point with 95% confidence and prediction intervals. The centre point uses the first level of each categorical factor. For a response with a goal, `p_goal` is the probability that a new run at the centre point lies within the goal's limits ([optimisation.md](optimisation.md#probability-of-meeting-the-goals)). R computes it its own way: `goal_prob()` searches the axis of the transformed response for the points where the back-transformed value crosses a limit (with `uniroot()`) and sums the t probabilities between them; for a GLM, `integrate()` averages the distribution function of the family (`pbinom()`, `ppois()`, `pnbinom()`, `pgamma()`) over the normal distribution of the linear predictor. With enough runs, the statistics also hold the cross-validated errors and the errors of the validation and test runs (`cv_loo`, `cv_kfold`, `validation_rmse`, …): the function `validate()` refits the model without each fold of sdoe's fold assignment (written into the call as `folds`), with the data and options of the fit (`MASS::glm.nb()` again for a negative binomial), and predicts the runs whose status is Validation or Test with `predict()`. Only the folds come from sdoe.

[Analysis](analysis.md) defines these quantities.

### Reading the comparison

The last lines of the output come from `check()`. It compares every value that the program computed (statistics, ANOVA table, coefficient table, prediction) with the value from R. Two values agree when they differ by less than 1e-6, relative to the value, or relative to the largest value of the same kind when the value is near 0. For mixed models the limit for p values and interval ends is 1e-5: the two programs find the variances with different optimisers, and p values far in the tail magnify the small differences of the Satterthwaite df.

Output for the reactor example:

```
Yield: all 156 values agree with sdoe
Impurity: all 189 values agree with sdoe
```

The number is the count of values compared. When some values differ, the line reads `Yield: 3 of 156 values differ from sdoe`, followed by a table with the columns `value` (which table), `term`, `sdoe` and `R`.

The objects `fit_<response>` (the `lm` fit), `res_<response>` (the results list), `runs`, `coded` and `points` stay available in the R session after the script runs.

### Design evaluation

The last section of the script checks the design itself, with the runs that are not excluded.

1. **Constraints** (only with constraints). The function `satisfies()` tests every constraint on a data frame in actual units; a linear constraint allows a tolerance of 1e-9 relative to its size. The script prints the number of runs that break each constraint and compares it with the **Runs breaking it** column of the Constraints sheet: `Constraints: all 2 values agree with sdoe`. This part uses base R.
2. **Evaluation with AlgDesign.** The model is the default model of the Evaluate page for **Current runs** (`design_model`). `AlgDesign::eval.design()` gives `determinant` = det(X'X)^(1/p) / n and `A` = trace((X'X)^-1) n / p. The script turns them into the D-efficiency of the Evaluate page (100 × determinant) and its A (trace of (X'X)^-1), adds the standard error / σ of every coefficient (square roots of the diagonal of (X'X)^-1), and compares them with sdoe's values: `Design evaluation: all 14 values agree with sdoe`. Without AlgDesign, the script prints how to install it and skips this part. When the runs cannot estimate every term of the model, or sdoe cannot evaluate them (for example, environmental values not yet measured), a comment says so and there is no evaluation.
3. **D-optimal comparison.** For comparison only, `AlgDesign::optFederov()` chooses a D-optimal design with the same number of runs from a grid of the feasible region: 5 levels of each continuous factor (3 for many factors), the levels of discrete and categorical factors, and a lattice of the mixture components (step 1/10 down to 1/4 in pseudo-components, the finest that keeps the grid at 20 000 points or fewer), filtered by the component bounds and the constraints. Factors outside the model stay at the centre point. The script prints a line such as

   ```
   D-efficiency: these runs 42.04 %, a D-optimal design of 24 runs from 170 grid points of the region 40.49 %
   ```

   The two values need not agree: the grid of AlgDesign is coarser than the candidates of sdoe's optimal designs (which include the vertices of a constrained region), and a design built for another criterion (I-optimal, a classical design) has a lower D-efficiency than a D-optimal one. A model with environmental or block factors has no comparison, since a design does not set them; neither has a grid above 20 000 points. When optFederov finds no non-singular design on the grid, the script says so.

## Python script

File > Export analysis (Python)… writes `analysis.py`, the counterpart of the R script: it repeats every model fit in Python and compares the results with sdoe's. It needs Python 3 with numpy, scipy, pandas and [statsmodels](https://www.statsmodels.org) (`pip install statsmodels` installs the others too). Run it with `python3 analysis.py`.

The script has the sections of the R script: the analysis functions, the runs in actual units (the data frame `runs`, with the R script's column names), the coding (`code()`, the same coded columns as sdoe; a categorical factor's effect columns are named `factor[level]`), one section per response, the comparison with sdoe and the design evaluation. Each model column is written out as a product of coded columns (for example `("A:D[Ethanol]", [("A", 1), ("D[Ethanol]", 1)])`), so that no formula language is involved.

| Model | Fit in Python |
|---|---|
| Least squares | statsmodels `OLS`. Columns that are linear combinations of earlier ones are left out, as R's `lm()` leaves them out. Partial tests refit the model without each term; lack of fit uses replicated design points. |
| Generalised linear model | statsmodels `GLM` with the family and link (`[successes, trials − successes]` with a trials response; `scale="X2"` for gamma and quasi-likelihood). For the negative binomial, theta comes from statsmodels' maximum-likelihood fit (`NegativeBinomial`), refined by alternating the fit and the maximum-likelihood theta as `MASS::glm.nb()` does; the tests hold theta at that value. |
| Mixed model | statsmodels `MixedLM` (REML; whole plots nested in blocks) gives the starting variances; Newton's method with the exact derivatives of the REML criterion refines them. The Satterthwaite df, F tests and intervals follow the R script. |
| Variance model | REML Fisher scoring in numpy (the algorithm of statmod's `remlscore`, which has no Python counterpart). |
| Firth's correction | Not compared: statsmodels has no Firth fit. A comment in the section says so; the R script compares it with brglm2. |

Each response prints the same statistics and tables as in R and ends with a line such as `Yield: all 156 values agree with sdoe` (the same tolerances as the R script). The design evaluation computes the D-efficiency, A and the standard error / σ of every coefficient with numpy and checks the constraints; the D-optimal comparison with AlgDesign exists only in the R script.

## Command log and scripts

The program records the commands that change the project, from opening or creating it: data entry, factor and response changes, designs, model choices and optimiser settings. Undo removes the last recorded command and redo puts it back, so the log always leads to the current project. Commands that only show results (fits, plots, reports) are not recorded.

**File > Save command log…** saves the log as a script (a `.json` file of commands of the [JSON interface](../API.md#command-log)). **File > Run script…** runs a script on the current project. The dialog lists the kinds of commands in the script with their numbers, each with a check box:

| Kind | Commands |
|---|---|
| Open or create the project | Opening a file, a new project, a built-in example. |
| Factors, responses and constraints | The Setup page, the title and notes. |
| Design | Applying a design. |
| Runs and data entry | The Runs sheet, imports, sorting, recoding, status changes. |
| Models | The Analysis page: model terms, transforms, distributions, variance models. |
| Optimisation settings | The Optimize page: held factors, criterion, simulation settings. |

By default only the models and the optimisation settings are run, so the script repeats the analysis on the data of the current project. The status bar reports the number of commands run; the first command that fails stops the script and shows its error. Running a script is undoable, one step per command.

Example: analyse the data of a first batch (choose the models on the Analysis page, set the optimiser), then File > Save command log…. When the next batch is measured, open the blank project of the study (or the project with the old runs replaced by File > Import data… with Replace runs), enter or import the new data, and run the saved script: the same models and settings apply to the new data. The script refers to factors and responses by their internal numbers, so it runs on the project it was recorded with or a copy of it (such as the blank and data files of a study), not on an unrelated project.
