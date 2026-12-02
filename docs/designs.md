# Designs and design evaluation

This page describes the **Design** page, where the program generates the runs of an experiment, and the **Evaluate** page, where the program computes statistical properties of a design before any run is made.

Related pages:

- [setup-and-data.md](setup-and-data.md): factors, roles, ranges, mixture components, conditions and the Runs sheet.
- [models.md](models.md): model terms and formulas, which the Evaluate page and the optimal designs use.
- [analysis.md](analysis.md): fitting the data after the runs are done.
- [optimisation.md](optimisation.md): finding settings from a fitted model.

The examples use the factors Temperature (A, 150 to 190 °C), Pressure (B, 1 to 3 bar), Time (C, 10 to 30 min), Catalyst (D, 1 to 2 %), Stirring (E, 100 to 300 rpm) and Feed (F, 5 to 15 g/min). All are continuous and controlled unless stated. All numbers in the examples were produced by the program.

## Contents

- [Using the Design page](#using-the-design-page)
- [Concepts shared by all designs](#concepts-shared-by-all-designs)
- [Design types](#design-types)
- [Augmenting existing runs](#augmenting-existing-runs)
- [Constraints](#constraints)
- [Choosing a design](#choosing-a-design)
- [Recommend…](#recommend)
- [Evaluate page](#evaluate-page)
- [Adding single runs](#adding-single-runs)

## Using the Design page

The page has three columns.

1. **Method list.** Methods are grouped as Factorial, Screening, Response surface, Optimal, Split plot, Space filling, Mixture, Robust, Constrained and Augment. **Recommend…** above the list opens the design recommendations (see [Recommend…](#recommend)). A method that cannot be used with the current factors is greyed out. Hovering over it shows the reason. If no method is available, the page shows "Add factors on the Setup page first."
2. **Options.** The name and a short description of the selected method, followed by its options. Hovering over an option label shows a tooltip. The values entered for a method are kept while the project is open, so switching between methods does not reset them.
3. **Preview.** The notes of the design (run counts, resolution, alias structure, efficiencies), the line `Model:` with the model the design supports, and the table of runs.

Steps:

1. Select a method and set its options.
2. Press **Preview**. The program generates the runs and shows them. Any edit to an option clears the preview.
3. Optionally open the Evaluate page with source **Design preview** to check the design (see [Evaluate page](#evaluate-page)).
4. Press the apply button. The program writes the runs to the Runs sheet and switches to the Runs page.

### Apply buttons

| Control | Meaning |
|---|---|
| **Randomize run order** | Default on. The run order of the new runs is a random permutation. Runs of a blocked design are randomised within each block, and blocks stay in order. New runs follow existing runs in run order. The standard order keeps the order of the preview. When off, the run order equals the standard order. |
| **Replace runs** | Deletes all existing runs, with their results, and all stored models, and writes the previewed runs. If runs exist, a dialog "Replace runs?" asks for confirmation. **Undo** restores the previous state. |
| **Append to runs** | Keeps the existing runs and adds the previewed runs after them. Not shown for augmenting designs. |
| **Add runs** | Replaces **Replace runs** when the preview is an augmentation (optimal design with **Augment existing runs**, or a method of the Augment group). The existing runs stay and the new runs are added. |

The runs are created with status Planned. The point type column holds the kind of point (factorial, centre, axial, edge, vertex, optimal, augment and so on). Factors not set by the design (environmental factors) stay blank, except where an optimal design uses known values.

When a design has more than one block, the program creates a categorical factor named **Block** with the role Block and the levels 1, 2, and so on. An existing Block factor is reused and its levels are replaced. The methods of the Augment group instead add new blocks after the existing ones (see [Augmenting existing runs](#augmenting-existing-runs)).

The **Model** line of the preview is stored with the design. It is the default model on the Analysis and Evaluate pages. Measured environmental factors and block factors are added to it as main effects.

### Factors used

Designs set **Controlled** and **Noise** factors. **Environmental** factors are not set by a design. The preview notes list them, and their values are recorded during the experiment and used as covariates in the analysis. The only exception is the optimal design, which can plan around known or forecast values of environmental factors.

Every factor must have at least two levels. For a continuous or mixture factor, Low must be below High, and both must be finite numbers. For a mixture component, 0 <= Low < High <= the mixture total. Otherwise the program reports an error for every method.

If a factor has a condition (it applies only when another factor has a certain value), see [setup-and-data.md](setup-and-data.md). The factor is left blank in the runs where it does not apply. A full factorial contains each valid combination once per replicate and optimal designs are built with the conditions taken into account. All other designs place their points without regard to the conditions, and a note in the preview states this.

## Concepts shared by all designs

### Coded units

Designs are built in coded units. A continuous factor runs from -1 (Low) to +1 (High), with 0 at the centre. A discrete factor is coded from its lowest to its highest level. The preview table shows actual units.

### Run count

Each design type has its own run count formula, given in its section. The count shown in the preview includes centre points and replicates. A design is only useful for a model when the number of runs is at least the number of model coefficients. More runs than coefficients give residual degrees of freedom, which allow an error estimate and tests (see [Evaluate page](#evaluate-page)).

### Centre points

A centre point has all numeric factors at the middle of their range. Centre point runs:

- estimate pure error through repeated runs at one setting,
- test for curvature in two-level designs,
- add information on the quadratic terms in response surface designs.

Categorical factors cannot have a centre. Where a design has centre points and categorical factors, the centre points cycle through the levels of the categorical factors (full factorial, fractional factorial, Plackett-Burman; definitive screening designs take no categorical factors). A discrete factor with no level at the centre of its range is a problem: the program then adds no centre points.

### Replicates

A replicate repeats the whole set of runs. Replicates are available in the full factorial, fractional factorial and the two mixture designs. Replicated runs give a pure-error estimate. For other designs, repeat settings with centre points or choose a larger run count.

### Blocks

A block is a group of runs made under similar conditions (a day, a batch of material, an operator). Block effects are estimated separately from the factor effects. Blocks are created by **Block by replicate** (full factorial), **Blocks** (central composite) and the **New block** options of the Augment methods.

### Seeds

The optimal and Latin hypercube designs use random numbers. Their **Seed** option fixes the sequence, so the same inputs give the same design. A different seed can give a different design of similar quality. The random run order of **Randomize run order** has no seed option.

### Factor types by design

| Design | Continuous | Discrete | Categorical | Mixture |
|---|---|---|---|---|
| Full factorial | yes | yes, own levels | yes, any number of levels | no |
| Fractional factorial | yes | yes, lowest and highest level | exactly 2 levels | no |
| Plackett-Burman | yes | yes, lowest and highest level | exactly 2 levels | no |
| Orthogonal array | yes, 2 to 13 levels | yes, own levels | yes, own levels | no |
| Covering array | yes, 2 to 10 levels | yes, own levels | yes, own levels | no |
| Definitive screening | yes | yes, at least 3 levels with one at the centre of the range | not available | no |
| Central composite | yes | yes, nearest level | yes, crossed with the design | no |
| Box-Behnken | yes | yes, at least 3 levels | yes, crossed with the design | no |
| Optimal (custom) | yes | yes | yes | yes |
| Optimal (nonlinear model) | yes, in the formula | yes, own levels | no | no |
| Split-plot (optimal) | yes | yes | yes | no |
| Variance components | centre point | centre point | random factors (role Whole plot or Block) | no |
| Latin hypercube | yes | yes, balanced | yes, balanced | no |
| Uniform, Sobol or Halton sequence | yes | yes, level of the interval | yes, level of the interval | no |
| Fast flexible filling | yes | yes | yes | yes |
| Simplex lattice, simplex centroid | process factors only, crossed | process factors, crossed | process factors, crossed | at least 2 |
| Taguchi | yes | yes | yes | no |

## Design types

### Full factorial

Every combination of the levels of all factors.

**When to use.** Few factors (up to about 4), when all interactions matter, or with categorical factors that have more than two levels. A two-level full factorial estimates all main effects and all interactions.

**Availability.** At least one controlled or noise factor and no mixture components.

| Option | Meaning | Default |
|---|---|---|
| **Levels per continuous factor** | Number of equally spaced levels between Low and High, 2 to 7. Discrete and categorical factors use their own levels. | 2 |
| **Center points** | Centre runs added after the factorial runs, 0 to 50. Added only when at least one factor is numeric. Categorical factors cycle through their levels. | 0 |
| **Replicates** | Number of times the whole set is repeated, 1 to 20. | 1 |
| **Block by replicate** | Each replicate becomes a block. Has an effect with 2 or more replicates. | off |

**Run count.** (product of the numbers of levels) + centre points, times replicates. The limit is 100000 runs.

**Model supported.** Two-factor interactions, plus a squared term for each numeric factor that has 3 or more levels in the design.

**Example.** Four factors, two levels, 2 centre points: 16 + 2 = 18 runs.

```
 #  Type       A: Temperature  B: Pressure  C: Time  D: Catalyst
 1  factorial  150             1            10       1
 2  factorial  190             1            10       1
 3  factorial  150             3            10       1
 ...
16  factorial  190             3            30       2
17  center     170             2            20       1.5
18  center     170             2            20       1.5
```

Evaluation for the 2-factor-interaction model: D-efficiency 89.85 %, residual df 7, every standard error 0.25 σ, every VIF 1.00. All 16 factorial runs are orthogonal. The centre points are the reason the D-efficiency is below 100 %.

### Fractional factorial (2-level)

A regular 2^(k-p) fraction of the full two-level factorial: 2^(k-p) runs for k factors, with p generators.

**When to use.** Screening of 4 to about 15 factors with two levels each, when higher-order interactions can be assumed small.

**Availability.** At least 3 factors, all with two levels (continuous, discrete, or categorical with exactly 2 levels), no mixture components.

| Option | Meaning | Default |
|---|---|---|
| **Runs** | `Smallest with minimum resolution`, or a power of two from the list (each entry names the fraction, for example `8 runs (1/2 fraction)`). The list depends on the number of factors. | Smallest with minimum resolution |
| **Minimum resolution** | III, IV or V. Used only when **Runs** is automatic and no generators are given. | IV |
| **Generators** | Optional text such as `D=AB, E=AC`. When given, **Runs** and **Minimum resolution** are ignored. | empty |
| **Center points** | Centre runs, 0 to 50. | 0 |
| **Replicates** | 1 to 20. | 1 |
| **Fold over** | Adds the mirror image of the fraction (all signs reversed). | off |

**Resolution.** The resolution is the length of the shortest word in the defining relation.

| Resolution | Meaning |
|---|---|
| III | Main effects are aliased with two-factor interactions. |
| IV | Main effects are clear of two-factor interactions. Two-factor interactions are aliased with each other. |
| V | Main effects and two-factor interactions are clear of each other. Two-factor interactions are aliased with three-factor interactions. |

**Minimum aberration.** Among all fractions of the same size, the program selects the one with the fewest short words in the defining relation. Aberration is judged from the word length pattern, the number of words of each length, starting with the shortest. A fraction with minimum aberration has the least aliasing of low-order effects. For large spaces of generator choices the program uses a search, and the result is the best fraction found.

**Automatic run count.** With **Runs** automatic, the program takes the smallest number of runs 2^n, with 2^n greater than the number of factors, for which a fraction of the required resolution exists. If none exists below 65536 runs and k is at most 16, it gives the full factorial.

**User generators.** A generator has the form `target = word`. The target is a factor symbol. The word is a product of factor symbols and an optional sign.

- Symbols are those on the Setup page (case does not matter). Write them next to each other (`ABC`), separated by `*` (`A*B*C`), or both (`AB*C`). When any symbol has more than one character, `*` is required between factors, and juxtaposed input is rejected.
- Separate generators with commas, semicolons or new lines.
- A leading `-` reverses the sign of the generated column.
- The word must contain at least two factors. Each target can appear once. A word that contains another target is rewritten with the generator of that target.
- The factors that are not targets are the base factors. They form a full factorial of 2^(number of base factors) runs.
- A generator set that makes a main effect fully aliased with another main effect or with a two-factor interaction of two other factors (resolution below III) is rejected with an error.

**Defining relation and alias structure.** The preview notes show the generators, the defining relation (`I = ABD = ACE = BCDE`) and the alias structure. The alias structure lists groups of effects that cannot be told apart. In `A + BD + CE`, the estimate for A is the sum of the effects of A, BD and CE. The list covers main effects and two-factor interactions with aliases of up to three factors, and shows at most 60 groups. With more than 16 generators only the short words of the defining relation are listed. A negative word in the defining relation gives a minus sign in the alias chain.

**Fold-over.** A fold-over adds the mirror image of the fraction. The combined design has twice the runs and, for a resolution III fraction, resolution IV: the main effects are separated from the two-factor interactions. A fold-over of a resolution IV or V fraction repeats the fraction and adds no information, so the program refuses it. Replicates and centre points apply to the combined design.

**Model supported.** Main effects (linear), or main effects and two-factor interactions for resolution V.

**Run count.** 2^(k-p) (doubled with **Fold over**) + centre points, times replicates.

**Example 1.** Four factors, automatic runs. The program generates a 2^(4-1) fraction of 8 runs, resolution IV:

```
2^(4-1) fraction, 8 runs, resolution IV.
Generators: D = ABC
Defining relation: I = ABCD
Alias structure (up to three-factor interactions):
  A + BCD
  B + ACD
  C + ABD
  D + ABC
  AB + CD
  AC + BD
  AD + BC
```

Main effects are clear of two-factor interactions. The pairs AB + CD, AC + BD and AD + BC cannot be separated. Evaluated for the main-effects model: D-efficiency 100 %, 3 residual df, power 49 % at Effect / σ = 2.

**Example 2.** Five factors, **Minimum resolution** III, automatic runs: 2^(5-2), 8 runs.

```
2^(5-2) fraction, 8 runs, resolution III.
Generators: D = AB, E = AC
Defining relation: I = ABD = ACE = BCDE
Alias structure (up to three-factor interactions):
  A + BD + CE
  B + AD + CDE
  C + AE + BDE
  D + AB + BCE
  E + AC + BCD
  BC + ACD + ABE + DE
  BE + ADE + ABC + CD
```

Entering `D=AB, E=AC` in **Generators** gives the same design. With **Fold over** on, the design has 16 runs, resolution IV, and the alias list is replaced by the note that the fold-over runs separate main effects from two-factor interactions.

If the generator `E=-ABD` is entered together with `D=ABC`, E is rewritten as `-C`. This is a main effect aliased with a main effect and the program reports an error.

### Plackett-Burman

A two-level orthogonal design for main effects in a multiple of 4 runs.

**When to use.** Screening many factors in few runs when only main effects are of interest. Plackett-Burman designs exist for run counts that a regular fraction does not offer (12, 20, 24, 28, ...).

**Availability.** At least 2 factors with two levels each, no mixture components.

| Option | Meaning | Default |
|---|---|---|
| **Runs (0 = smallest)** | Number of runs, a multiple of 4 from 0 to 96. 0 selects the smallest design with at least k + 1 runs. A run count for which no design is available gives an error. | 0 |
| **Center points** | Centre runs, 0 to 50. | 0 |

**Run count.** The smallest multiple of 4 that is at least k + 1 (when **Runs** is 0), plus centre points. A design with n runs holds up to n - 1 factors.

**Aliasing.** When n is a power of two (8, 16, 32) the design is a regular fraction of resolution III: each main effect is fully aliased with two-factor interactions. For other sizes (12, 20, 24, ...) the design is non-regular: each main effect is partially aliased with many two-factor interactions, with correlation below 1. Unused columns (n - 1 - k) are not assigned to factors and are noted.

**Model supported.** Main effects.

**Example.** Three factors with **Runs** = 12 give a 12-run design in which 8 columns are unused. Six factors give 8 runs with 1 unused column:

```
Plackett-Burman design with 8 runs for 6 factors.
Main effects are fully aliased with two-factor interactions (regular design, resolution III).
1 unused columns estimate error for effect screening.
```

Evaluated for the main-effects model: 1 residual df, standard error 0.354 σ, power 17.6 % at Effect / σ = 2. Eight runs are enough to estimate the effects but give almost no power.

### Orthogonal array

A strength-2 orthogonal array for any mix of level counts: every pair of factors holds each combination of their levels equally often. The Taguchi tables are a few such arrays; this method builds one for the factors at hand.

**When to use.** Screening of categorical factors with more than two levels, or of a mix of two-, three- and four-level factors, with main effects only. Each main effect is estimated independently of the others.

**Availability.** At least 2 factors, no mixture components. The level counts must be products of the primes 2 to 13 (2, 3, 4, 5, 6, 7, 8, 9, 10, 12, …).

| Option | Meaning | Default |
|---|---|---|
| **Levels per continuous factor** | 2 to 13 equally spaced levels for continuous factors. Discrete and categorical factors keep their own levels. | 2 |
| **Replicates** | Copies of the array, 1 to 20. | 1 |

**Method.** The level count of each factor is split into prime powers; a 12-level factor, for example, combines a 4-level and a 3-level part. For each prime p, the program builds two arrays and keeps the smaller:

- a Rao-Hamming array over the Galois field GF(p^E), E the largest power of p among the factors, in which a factor with p^e levels takes e digits of a column;
- an array of p^m runs over GF(p), in which a factor with p^e levels takes an e-dimensional subspace of GF(p)^m and the subspaces of different factors meet only in 0.

For two-level factors only, a Hadamard (Plackett-Burman) array is used when it is smaller. The arrays of different primes are combined by their product: every run of one with every run of the other. The pairs of columns of each array hold every pair of levels equally often, and so does the product.

With three-level factors, the program also builds arrays of 3r runs from a difference scheme D(r, r, 3), an r × r table of the levels 0, 1, 2 in which the differences of any two columns hold each level r/3 times (r = 3, 6, 9, 12, 18, 27, 36, 54, 81, 108). Each row of the table gives 3 runs: the row plus 0, 1 and 2. Its columns hold up to r three-level factors. The other factors take an array of r runs (built in the same way), whose run i is repeated in the 3 runs of row i. This gives arrays that are not products, such as L18 (2 · 3^7), L36 (2^11 · 3^12 or 2^3 · 3^13) and L54 (2 · 3^25). The smaller of the two constructions is used.

**Run count.** The product of the array sizes of the primes, times the replicates. The limit is 100000 runs. Any strength-2 array has a multiple of s_i · s_j runs for every pair of factors with s_i and s_j levels, and at least 1 + Σ (s_i − 1) runs; the arrays in the table have the smallest count these allow.

| Factors | Runs |
|---|---|
| 11 × 2 levels | 12 |
| 13 × 3 levels | 27 |
| 5 × 4 levels | 16 |
| 1 × 4, 4 × 2 levels | 8 |
| 2 × 2, 3 × 3 levels | 36 |
| 1 × 4, 2 × 3, 2 × 2 levels | 72 |
| 1 × 2, 7 × 3 levels | 18 |
| 5 × 3, 2 × 2 levels | 36 |
| 11 × 2, 12 × 3 levels | 36 |

**Model supported.** Main effects. Interactions are partly aliased with main effects.

**Example.** Temperature and Pressure (continuous, 2 levels), Grade (X, Y, Z), Supplier (S1, S2, S3) and Line (1 to 4):

```
Orthogonal array OA(72, 4^1 3^2 2^2, 2): every pair of factors holds each combination of their levels equally often.
Continuous factors take 2 equally spaced levels.
Main effects are estimable and mutually orthogonal; interactions are partly aliased with main effects.
```

The Evaluate page shows correlation 0 between the columns of different factors.

### Covering array

Every combination of the levels of any t factors (the strength) appears in at least one run. A covering array tests interactions of up to t settings with far fewer runs than all combinations.

**When to use.** Configuration and software testing: operating systems, browsers, options, versions. Most faults that depend on the settings are caused by one or two settings together, a few by three. A covering array of strength 2 finds every fault caused by a pair of settings; strength 3 by a triple. It is not a design for estimating effects: the combinations do not appear equally often.

**Availability.** At least 2 factors, no mixture components.

| Option | Meaning | Default |
|---|---|---|
| **Strength** | t, 2 to 6, at most the number of factors. | 2 |
| **Levels per continuous factor** | 2 to 10 equally spaced levels for continuous factors. | 2 |

**Method.** IPOG (Lei, Kacker, Kuhn, Okun and Lawrence, 2007), with the factors in decreasing order of level count: the program starts from all combinations of the first t factors, then adds one factor at a time. In each existing run, the new factor takes the level that covers the most combinations not yet covered. Each combination still missing then goes into a run whose cells for its factors are free or already equal, or into a new run. Runs whose combinations all appear in other runs are removed, and cells left free take the first level. The program does this 25 times, breaking ties at random (seeded, so the result is reproducible), and keeps the smallest array.

**Run count.** At least the product of the t largest level counts. Examples: 10 two-level factors with strength 2 in 8 runs, 13 three-level factors in 19 runs, 10 four-level factors in 29 runs.

**Model supported.** Main effects, when the runs are enough.

**Constraints.** Runs that break the constraints are left out after construction, and the combinations that only they covered stay untested. The notes say so.

**Example.** Six settings of a web application: OS (3 levels), Browser (4), Locale (3), Network (2), Theme (2), Font size (3); 432 combinations in all.

```
Covering array of strength 2: each of the 119 level combinations of 2 factors appears in at least one of the 12 runs; the full factorial has 432 runs.
A covering array is for finding combinations that fail (configuration and software testing), not for estimating effects: it is not balanced.
 #  Type      A: OS    B: Browser  C: Locale  D: Network  E: Theme  F: Font size
 1  covering  Linux    Firefox     de         WiFi        Dark      Normal
 2  covering  Windows  Firefox     ja         Wired       Light     Small
 3  covering  macOS    Firefox     en         WiFi        Light     Large
 4  covering  Linux    Chrome      ja         Wired       Dark      Large
 ...
```

12 runs is the least possible for strength 2 here (Browser × OS alone has 12 combinations). Strength 3 needs 37 runs. An orthogonal array for the same settings needs 72. `field-software-config-covering-blank.sdoe` and `-data.sdoe` hold a strength-3 test of seven settings of a web service in 40 runs; in the data, every run with macOS and SQLite fails.

### Definitive screening

A three-level design (each factor at -1, 0 and +1) built from a conference matrix. Each run is paired with its mirror image, and one centre run is added.

**When to use.** Screening 4 to about 12 continuous factors when curvature or an interaction may be present. A definitive screening design (DSD) can estimate main effects, and, with few active factors, some quadratic and two-factor interaction terms.

**Properties.**

- Main effects are orthogonal to each other.
- Main effects are not aliased with any two-factor interaction or quadratic effect.
- Quadratic effects are estimable, but not independent of each other or of interactions.

**Availability.** At least 3 factors, no mixture components. Categorical factors are not allowed, because a two-level factor cannot keep its main effect orthogonal to the others. A discrete factor needs at least 3 levels, one of them at the centre of its range. The program takes the conference matrix of order m, the smallest even number not less than k for which one exists (for odd k, m = k + 1, and one column is not used).

| Option | Meaning | Default |
|---|---|---|
| **Extra center points** | Centre runs added to the one that is always present, 0 to 10. | 0 |

**Run count.** 2m + 1 + extra centre points, where m is the order of the conference matrix: 9 runs for 3 or 4 factors (m = 4), 13 for 5 or 6 factors (m = 6), 17 for 7 or 8 factors (m = 8), 25 for 9 to 12 factors (m = 12). Orders for which no matrix exists are skipped, so some k have more columns than factors.

**Special cases.**

- Discrete factors take their lowest level, their centre level and their highest level.

**Model supported.** Main effects. Use stepwise selection on the Analysis page to find active quadratic and interaction terms.

**Example.** Four factors:

```
Definitive screening design: 9 runs for 4 factors (conference matrix of order 4).
 #  Type       A: Temperature  B: Pressure  C: Time  D: Catalyst
 1  screening  170             3            30       2
 2  screening  150             2            30       1
 3  screening  150             1            20       2
 4  screening  150             3            10       1.5
 5  screening  170             1            10       1
 6  screening  190             2            10       2
 7  screening  190             3            20       1
 8  screening  190             1            30       1.5
 9  center     170             2            20       1.5
```

Evaluated for the main-effects model: D-efficiency 72.3 %, 4 residual df, all VIF 1.00, standard error of a main effect 0.408 σ. With six factors the design has 13 runs and D-efficiency 79.86 %.

### Central composite

A factorial core, axial (star) points and centre points. It supports a full quadratic model.

**When to use.** Optimisation of 2 to 6 continuous factors after screening, when the experiment can go slightly outside the range of the factors, or with face-centred or inscribed variants when it cannot.

**Availability.** At least 2 numeric factors (continuous or discrete), no mixture components. Categorical factors are allowed: the whole design is repeated for every combination of the categorical levels. A discrete factor whose snapped levels make an axial or center point coincide with a factorial point (for example a discrete factor with 2 levels) is rejected with an error recommending another design.

**Structure.**

- Factorial points at (±1, ..., ±1), from a full factorial or a resolution V fraction.
- Axial points at ±α on each axis, with the other factors at 0.
- Centre points.

| Option | Meaning | Default |
|---|---|---|
| **Axial distance** | The distance α of the axial points in coded units. Choices below. | Rotatable |
| **Inscribed (keep all points within ranges)** | Scales all points by 1/α, so the axial points are at ±1 and the factorial points at ±1/α. | off |
| **Factorial core** | `Resolution V fraction when smaller` or `Full factorial`. The fraction is used for 5 or more factors. | Resolution V fraction when smaller |
| **Center points** | Centre runs, 0 to 50. Per combination of categorical levels. | 5 for 2 factors, 6 for 3, 7 for 4, 6 for 5, 9 for 6, 10 for more |
| **Blocks** | `None`, or `Factorial / axial` (two blocks). | None |

**Axial distance.** F is the number of factorial runs, k the number of factors, n0 the number of centre points.

| Choice | α | Property |
|---|---|---|
| Rotatable | F^(1/4) | Prediction variance depends only on the distance from the centre. |
| Orthogonal | ((sqrt(F + T) - sqrt(F))^2 × F / 4)^(1/4), T = 2k + n0 | The quadratic terms are uncorrelated with the other terms (VIF 1.00 for three factors in the table below). |
| Face-centered (α = 1) | 1 | All points within the factor ranges. Three levels per factor. Quadratic terms are correlated (VIF 1.73 for three factors). |
| Spherical (α = √k) | sqrt(k) | All factorial and axial points on one sphere. |
| Practical (α = k^¼) | k^(1/4) | A compromise between face-centred and rotatable values. |

For α above 1 the axial points lie outside the factor ranges. The preview notes give the resulting actual ranges ("Axial points extend beyond the factor ranges: Temperature 136.36…203.64, ..."). Check that the equipment and the process allow those settings. Choose **Face-centered** or **Inscribed** when the ranges are hard limits. Discrete factors use the nearest available level.

**Blocks.** With **Factorial / axial**, block 1 holds the factorial points and block 2 the axial points. Centre points are split between the blocks (half rounded up in block 1). With **Rotatable** or **Orthogonal**, α is replaced by the value that makes the blocks orthogonal to the quadratic terms: α = sqrt(F × (2k + c_axial) / (2 × (F + c_factorial))), where c_factorial and c_axial are the centre points of each block. The notes give the value that was replaced. With other axial choices the notes state whether the blocks are orthogonal and give the α that would make them so.

**Run count.** F + 2k + n0, times the number of categorical level combinations. F is 2^k, or 2^(k-1) for k of 5 and more with the fraction.

**Model supported.** Full quadratic (main effects, two-factor interactions, squares).

**Example.** Three factors, default options with 6 centre points: 8 factorial, 6 axial, 6 centre = 20 runs, α = 1.682.

```
 #  Type      A: Temperature  B: Pressure  C: Time
 1  factorial 150             1            10
 ...
 8  factorial 190             3            30
 9  center    170             2            20      (6 centre rows)
...
15  axial     136.36          2            20
16  axial     203.64          2            20
17  axial     170             0.31821      20
18  axial     170             3.6818       20
19  axial     170             2            3.1821
20  axial     170             2            36.818
```

Effect of the axial distance, three factors, 6 centre points, quadratic model, 20 runs each:

| Axial distance | α | D-efficiency | G-efficiency | Average prediction variance |
|---|---|---|---|---|
| Rotatable | 1.682 | 61.58 % | 74.65 % | 0.2135 |
| Orthogonal | 1.525 | 55.05 % | 71.46 % | 0.2198 |
| Face-centered | 1 | 36.67 % | 63.04 % | 0.2953 |
| Spherical | 1.732 | 63.82 % | 75.68 % | 0.2117 |
| Practical | 1.316 | 47.28 % | 67.58 % | 0.2334 |
| Rotatable, inscribed | 1.682 | 12.95 % | 10.37 % | 0.7519 |

The efficiencies are computed in the coded cube from -1 to +1. Designs with α above 1 spread the points over a larger region, which raises the values, but the extra region is not part of the factor ranges. Compare face-centred and inscribed designs with the others with this in mind. With **Blocks** = `Factorial / axial` and the rotatable choice, α becomes 1.809 and the design keeps 20 runs.

### Box-Behnken

A three-level response surface design in which each run varies two or three factors at a time. All factors sit at their centre in the other positions. There are no corner points.

**When to use.** Optimisation of 3 to 7 continuous factors when the corners of the factor space are expensive, dangerous or infeasible, and the experiment must stay within the ranges.

**Availability.** At least 3 numeric factors, no mixture components. Discrete factors must have at least 3 levels. Categorical factors are crossed with the design.

| Option | Meaning | Default |
|---|---|---|
| **Center points** | Centre runs, 0 to 50. Per combination of categorical levels. | 5 for up to 5 factors, 6 for more |

**Run count.** Edge points + centre points. Edge points: 12 for 3 factors, 24 for 4, 40 for 5, 48 for 6, 56 for 7. For 8 or more factors every pair of factors is varied at ±1 (4 × k(k-1)/2 runs). For 6 and 7 factors the factors are varied in groups of 3.

**Model supported.** Full quadratic.

**Example.** Three factors with 5 centre points: 12 edge points + 5 = 17 runs.

```
 #  Type    A: Temperature  B: Pressure  C: Time
 1  edge    150             1            20
 2  edge    190             1            20
 3  edge    150             3            20
 4  edge    190             3            20
 5  edge    150             2            10
 ...
12  edge    170             3            30
13  center  170             2            20   (5 centre rows)
```

Evaluated for the quadratic model: D-efficiency 34.03 %, G-efficiency 43.17 %, A = 2.04, 7 residual df. Prediction at the corners has high variance because no run lies near them. The central composite design with the same factors has better D- and G-efficiency (see [Choosing a design](#choosing-a-design)) but uses points outside the ranges or at the corners.

### Optimal (custom)

A design built by an algorithm to optimise a statistical criterion for a chosen model, number of runs and factor space. It is the most flexible design.

**When to use.**

- The factor space is constrained, irregular, or mixes continuous, discrete, categorical and mixture factors.
- The number of runs is fixed by budget and does not match a classical design.
- The model is not a standard one (custom formula).
- Existing runs must be extended (augmentation).
- Environmental conditions are known in advance, for example a weather forecast or a production schedule.
- A classical design does not fit the factors.

**Availability.** At least one controlled or noise factor. Mixture components are allowed.

**Method.** The program uses coordinate exchange. It starts from random runs and replaces one coordinate of one run at a time with the candidate value that improves the criterion most, then keeps the change. It passes over all runs and coordinates until a pass gives no improvement. This is done from several random starts, and the best result is kept. Continuous factors take the 11 values -1, -0.8, ..., +1 (coded), so the settings of optimal designs for a 150 to 190 °C factor are multiples of 4 °C from 150. Mixture components move together over candidate blends: a lattice, centroids and extreme vertices of the constrained region. With [constraints](#constraints), every move keeps the run inside the region, and the mixture components and the continuous factors of linear constraints move together over candidate points that include the vertices of the region.

**Small constrained regions.** D-efficiency is relative to the full factor ranges, so constraints that leave a small region give a low value even for the best design in it: with A, B on [−1, 1], a quadratic model and `A + B <= -1.9` (a triangle of side 0.1), 12 runs at the 3 vertices and 3 edge midpoints give D-efficiency 0.009 %. When the condition number of the model matrix exceeds 10⁴, a note says that the estimates are strongly correlated and suggests factor ranges set to the feasible region (which gives the same design with sensible efficiencies) or a smaller model. When the region leaves fewer distinct settings than the model has coefficients, the preview stops with an error instead of a design that cannot estimate the model.

| Option | Meaning | Default |
|---|---|---|
| **Criterion** | `D-optimal (parameter estimation)`, `I-optimal (prediction)` or `A-optimal`. See below. | D |
| **Model** | Linear, Two-factor interactions, Quadratic, Cubic or Custom formula. | Quadratic for up to 6 factors, otherwise Two-factor interactions |
| **Custom formula** | Model formula, used when the model is Custom, for example `(A+B+C)^2 + A^2`. See [models.md](models.md). | empty |
| **Runs (0 = model terms + 6)** | Number of new runs, 0 to 1000. With 0, the count is the number of model coefficients + 6 (less the existing runs when augmenting), or the number of known environmental values. | 0 |
| **Augment existing runs** | Keeps the current runs (except excluded ones) and adds runs that complement them. | off |
| **Random starts** | Number of random starting designs, 1 to 500. More starts give a better design and take longer. | 20 |
| **Seed** | Seed of the random numbers, 0 to 1000000000. | 1 |
| **Environment × factor interactions** | Only with environmental factors. Adds interactions between environmental and designed factors to the model. | off |
| **Known values of** (factor name) | One option per environmental factor. Forecast or scheduled values, one per run, separated by commas, spaces or new lines. | empty |
| **Potential terms** | D criterion only. Formula of terms that may matter, for example `A*B + A*C` or `(A+B+C)^2`. See Bayesian D-optimal designs below. | empty |
| **Prior SD of potential terms** | D criterion only. Smaller values give the potential terms less weight. | 1 |

**Criteria.** M = X'X is the information matrix for the model matrix X, p the number of coefficients and n the number of runs.

| Criterion | Minimised quantity | Use |
|---|---|---|
| D | -log det(M), equal to a maximum det(M) | Precise estimation of all coefficients together. Suited to screening and factor selection. |
| I | Average of x'M^-1 x over the factor region (trace of W M^-1 for the moment matrix W of the region) | Precise prediction across the region. Suited to response surface use and optimisation. The region average is approximated with 4000 random points. |
| A | trace(M^-1) | Small average variance of the coefficient estimates. |

D-optimal designs tend to place runs at the edges and corners of the region. I-optimal designs put more runs in the interior and so give lower average prediction variance, at the price of less precise coefficients.

**Run count.** The model has p coefficients. The design must have at least p runs in total (existing runs included). Fewer runs give an error with the required number. With the default, the design has p + 6 runs, which leaves 6 residual degrees of freedom. A model with Quadratic for k factors has (k + 1)(k + 2)/2 coefficients: 10 for 3 factors, 15 for 4, 21 for 5.

**Augmentation.** With **Augment existing runs**, the runs on the Runs sheet stay unchanged and the program chooses the new runs to complement them. Excluded runs are not counted. Existing runs without values for all model factors are skipped, and the notes give the number. The apply button then reads **Add runs**. The evaluation of the preview includes the existing runs. Use augmentation to add axial points to a factorial, or to extend a screening design with runs that estimate the interactions found to be active.

**Planning around environmental values.** Enter known or forecast values of an environmental factor in **Known values of** (name). Entries are matched to runs in order. With fewer values than runs, the values repeat in order. The design then places the other factors for the best criterion given those values: the environmental value is part of the information matrix and is fixed. The runs of the preview show the values in the environmental column, and they are written to the Runs sheet. Without known values, environmental factors have no terms in the design model. They enter the analysis when measured. With **Environment × factor interactions** on and known values given, terms for the environmental factor and its interactions with the designed factors are included. That model has 16 coefficients in the example below, so at least 16 runs are needed.

**Model supported.** The chosen model, less terms with environmental factors without known values.

**Run table.** The point type is `optimal`, or `augment` for added runs. The notes give the efficiencies:

```
D-optimal design: 12 runs for a model with 10 coefficients.
D-efficiency 44.98%, A = 3.728.
```

**Example 1.** Three factors, quadratic model, 12 runs, three criteria:

| Criterion | D-efficiency | G-efficiency | A (trace) | Average prediction variance |
|---|---|---|---|---|
| D-optimal | 44.98 % | 55.79 % | 3.728 | 0.698 |
| I-optimal | 38.57 % | 42.07 % | 2.958 | 0.496 |
| A-optimal | 41.11 % | 43.89 % | 2.896 | 0.512 |

D-optimal has the best D-efficiency. I-optimal has the lowest average prediction variance. A-optimal has the lowest trace. With the default run count (16) the D-optimal design has D-efficiency 45.85 % and 6 residual df.

**Example 2.** Augmenting a 2^3 full factorial (8 runs) for a quadratic model with 6 new runs:

```
D-optimal design: 6 runs for a model with 10 coefficients.
Augments 8 existing runs.
D-efficiency 46.27%, A = 2.719.

 #  Type     A: Temperature  B: Pressure  C: Time
 1  augment  170             3            20
 2  augment  170             1            20     (and so on, 6 rows)
```

All 14 runs: 4 residual df, G-efficiency 82.89 %.

**Example 3.** Planning around a humidity forecast. Four controlled factors and the environmental factor Inlet air absolute humidity, with the forecast values 6 8 9 11 12 7 10 13 for the humidity. Model: two-factor interactions, **Environment × factor interactions** on, 16 runs (the 8 values repeat):

```
D-optimal design: 16 runs for a model with 16 coefficients.
D-efficiency 54.99%, A = 3.289.
Planned around the known values of Inlet air absolute humidity; the runs use them in the listed order.
 #  Type     A    B   C    D   E (humidity)
 1  optimal  170  10  400  30  6
 2  optimal  130  10  400  15  8
 3  optimal  170  4   600  30  9
 ...
```

The standard errors of the environment terms (E, A*E, ...) are 0.66 to 0.75 σ against 0.26 to 0.28 σ for the others, and the VIF is 1.5 to 2.0, because the humidity values are fixed and cannot be balanced against the other factors. A fit with 16 runs for 16 coefficients has no residual df. Add runs for an error estimate.

**Bayesian D-optimal designs.** The model terms are *primary*: they must be estimated. **Potential terms** are terms that may matter but need not be estimated, for example the two-factor interactions in a screening experiment. The design may have fewer runs than primary and potential coefficients together. The criterion is det(X'X + K) (DuMouchel and Jones, 1994), X with the primary and the potential columns and K the prior precision: 0 for the primary coefficients and 1/τ² for the potential ones, τ the **Prior SD of potential terms**. Each potential column is first adjusted for the primary columns (its least-squares regression on them over 2000 points of the region is subtracted) and scaled to a range of 2, so that τ = 1 means a potential effect about as large as the noise. The design keeps the primary terms estimable and makes the potential terms as estimable as the runs allow, and their aliasing with the primary terms small. The notes give log det(X'X + K). Potential terms already in the model are dropped.

Five continuous factors, main-effects model, 12 runs, with and without the two-factor interactions as potential terms:

```
Bayesian D-optimal design (DuMouchel and Jones): 6 primary coefficients and 10 potential ones (A*B + A*C + A*D + A*E + B*C + B*D + B*E + C*D + C*E + D*E) with prior SD 1 (scaled potential columns); log det(X'X + K) = 32.5239.
D-optimal design: 12 runs for a model with 6 coefficients.
D-efficiency 97.54%, A = 0.5269.
```

The plain D-optimal design has D-efficiency 100 % for the main effects, but each main effect has correlation 0.33 with several interactions. In the Bayesian design, the correlation of each main effect with each interaction is 0.17 (Evaluate page, two-factor interaction model, correlation map). **Recommend…** proposes such a design when the run budget is below the coefficients of the interaction model.

**Mixture components.** Efficiency numbers for mixture designs are small (1 % to 5 %) and not comparable with those of other designs, because the mixture coding is not a ±1 cube. Compare mixture designs with each other only.

### Optimal (nonlinear model)

A locally D-optimal design for a nonlinear model: the settings at which runs give the most precise estimates of the model's parameters, for best guesses of those parameters.

**When to use.** The form of the model is known from the science (a decay, a saturation, an Arrhenius rate), and the parameters are to be estimated. Designs for linear models waste runs here: the best times to sample an exponential decay are the start and one time constant later, not equally spaced times.

**Availability.** At least one continuous or discrete controlled or noise factor.

| Option | Meaning | Default |
|---|---|---|
| **Model formula** | The nonlinear model, in the syntax of [nonlinear models](models.md#nonlinear-models): factors in actual units, other names are parameters. | empty |
| **Parameter guesses** | A value for every parameter, e.g. `a = 10, k = 0.3` (commas, semicolons or new lines). | empty |
| **Runs (0 = 2 × parameters)** | Number of runs, 1 to 1000; at least the number of parameters. | 0 |
| **Random starts**, **Seed** | As for [optimal designs](#optimal-custom). | 20, 1 |

**Method.** The information matrix of the linearised model, M = Σ g gᵀ with g the derivatives of the model with respect to the parameters at the guesses (exact), is maximised in log det M. Coordinate exchange over 21 levels of each factor of the formula (the levels of a discrete factor) from random starts, then a golden-section search of each continuous coordinate; coordinates within 10⁻⁴ (coded) of each other are merged. Factors outside the formula stay at the centre point.

The design depends on the guesses: it is optimal only if they are close to the true values. With uncertain guesses, add runs at other settings, or run the design in stages and update the guesses from the first fit.

**Model supported.** The nonlinear model; set it on the Analysis page (**Model**, **Nonlinear model…**). The **Model** line of the preview is empty.

**Examples.** The design often has as many distinct points as parameters, each replicated:

| Model, range, guesses | Points |
|---|---|
| `a * exp(-k * t)`, t 0 to 10, k = 0.3 | 0 and 1/k = 3.333 |
| `a * exp(-k * h)`, h 10 to 40, k = 0.05 | 10 and 10 + 1/k = 30 |
| `V * S / (K + S)`, S 0 to 100, K = 20 | K Smax / (2K + Smax) = 14.286 and 100 |

These are the known optima (Box and Lucas, 1959). `bio-enzyme-kinetics-nonlinear-blank.sdoe` and `-data.sdoe` hold the Michaelis-Menten design for 0 to 50 mM at Km = 6: 4 runs at 4.84 mM and 4 at 50 mM.

### Split-plot (optimal)

An optimal design for experiments in which some factors are hard to change: an oven temperature, a furnace atmosphere, a reactor set-up, a field irrigation level. Resetting such a factor for every run is slow or costly, so the runs come in **whole plots**: groups of runs that share the settings of the hard-to-change factors, while the other factors change from run to run within the group.

**When to use.** One or more factors cannot be reset for every run, and running the experiment in groups at fixed settings of those factors is practical.

**Availability.** At least one controlled or noise factor marked **Hard** in the **Changes** column of the Setup page ([setup](setup-and-data.md#factors)). Mixture components are not supported.

**Options.**

| Option | Meaning | Default |
|---|---|---|
| Criterion | D, I or A, as for [optimal designs](#optimal-custom). | D |
| Model | Linear, two-factor interactions, quadratic, cubic or a custom formula. | quadratic up to 5 factors, otherwise two-factor interactions |
| Whole plots (0 = automatic) | Number of whole plots. Automatic: the larger of the whole-plot coefficients + 2 and enough plots for the model coefficients + 4 runs. | 0 |
| Runs per whole plot | Runs in each whole plot. | 4 |
| Variance ratio (whole plot / residual) | The expected ratio of the whole-plot variance to the run-to-run variance. The design depends on it only weakly; 1 suits most experiments. | 1 |
| Random starts, Seed | As for optimal designs. | 10, 1 |

**Method.** Coordinate exchange on the information matrix X'V⁻¹X of generalised least squares, with V = I + η ZZ' (η the variance ratio, Z the assignment of runs to whole plots), as in Jones and Goos (2007). Hard-to-change factors move a whole plot at a time; the other factors move run by run. Each whole plot contributes X_w'X_w − c s s' with s the sum of its model rows and c = η / (1 + mη), so a move updates one whole plot's term.

The model needs more whole plots than whole-plot coefficients (the intercept and the terms in hard-to-change factors only): their differences estimate those coefficients and the whole-plot variance. An error says so when the counts are too small.

**Result.** The runs carry a **Whole plot** factor (created when absent, role Whole plot) with the number of their whole plot. With **Randomize run order**, the whole plots come in random order and the runs of each whole plot in random order within it; the runs of a whole plot stay together. The design preview has a **Whole plot** column.

**Example.** Oven temperature and cure time hard to change, film thickness (continuous) and primer (None, Epoxy) easy to change, quadratic model, default options:

```
D-optimal split-plot design: 8 whole plots of 4 runs (32 runs) for a model with 14 coefficients, 6 of them at the whole-plot level.
Hard to change (constant within each whole plot): Oven temperature, Cure time.
Variance ratio (whole plot / residual) assumed: 1.
Easy to change (set run by run): Film thickness, Primer.
log det(X' V^-1 X) = 30.0174.
```

The analysis treats the whole plots as a random effect ([analysis](analysis.md#mixed-models-whole-plots-and-random-blocks)). `mfg-coating-splitplot-blank.sdoe` and `-data.sdoe` hold the same factors in 9 whole plots.

### Variance components

A balanced design for estimating how much of the variation comes from each of several random sources: production batches, samples within a batch, operators, measurement days, repeated tests.

**When to use.** Measurement system studies (parts and operators), assay validation (batches, vials, replicate assays), studies of the variation of a process across lots and stages.

**Availability.** At least one random factor: a categorical factor with the role **Whole plot** (or **Block**) on the Setup page. The random factors are taken in the order of the factor list, outermost first. Controlled and noise factors stay at the centre point.

| Option | Meaning | Default |
|---|---|---|
| **Structure** | `Nested (each within the one before)` or `Crossed (every combination)`. | Nested |
| **Replicates per cell** | Measurements of each innermost group (nested) or each combination (crossed), 1 to 100. | 2 |
| **(factor) groups** | One option per random factor, 1 to 1000. Nested: groups within each group of the factor before. Crossed: groups of the factor. | number of levels of the factor |

**Nested.** Each group of a factor lies within one group of the factor before: 3 vials of each batch are 3 different vials for every batch. The program numbers the groups 1, 2, … across the whole design (vials 1 to 18 for 6 batches), so that every label means one group. The mixed model of the Analysis page then estimates the variance of each factor with the factors as crossed random effects, which for these labels is the nested model.

**Crossed.** Every group of one factor meets every group of the other: each operator measures each part.

**Result.** Apply with **Replace runs**: the levels of the random factors become the group labels 1, 2, …. The point type is `random`. The notes give the degrees of freedom of the components.

**Analysis.** Fit the mean model (often the intercept only) on the Analysis page. The fit is a linear mixed model (REML) with a variance for each random factor and the residual (see [analysis](analysis.md#mixed-models-whole-plots-and-random-blocks)). Block factors are random only with **Random blocks** on.

**Example 1.** Assay validation: Batch and Vial with role Whole plot, nested, 6 batches, 3 vials of each, 2 assays of each vial:

```
Nested variance-component design: 3 Vial in each of 6 Batch, 2 replicate(s) each; 36 runs.
Degrees of freedom of the variance components: Batch 5, Vial 12, residual 18.
Apply with Replace runs: the group labels start at 1.
```

`bio-potency-variance-components-blank.sdoe` and `-data.sdoe` hold this study.

**Example 2.** Gauge study: Part and Operator, crossed, 10 parts, 3 operators, 2 measurements each:

```
Crossed variance-component design: 10 Part × 3 Operator in every combination, 2 replicate(s) each; 60 runs.
Degrees of freedom of the main components: Part 9, Operator 2; residual 48 (with the interactions).
```

### Latin hypercube

A space-filling design that places runs evenly through the factor space without an assumed model.

**When to use.** Computer experiments, simulations, or experiments in which the response is expected to be smooth but of unknown form. Not suited to estimating a specific model with few runs.

**Availability.** At least one controlled or noise factor, no mixture components.

| Option | Meaning | Default |
|---|---|---|
| **Runs** | Number of runs, 2 to 5000. | 10 × number of factors |
| **Maximin iterations** | Number of column-swap trials, 0 to 200000. 0 gives a random Latin hypercube. | 2000 |
| **Seed** | Seed of the random numbers, 0 to 1000000000. | 1 |

**Method.** Each continuous factor takes n distinct levels at the middle of n equal strata of its range, so each stratum has exactly one run. The assignment of levels to runs is then changed by swapping two values within a column. A swap is kept when the Φp criterion (the sum of the distances between all pairs of runs raised to the power -15, a smooth stand-in for maximin) decreases. Some swaps that increase it are also kept, with a probability that falls over the iterations (simulated annealing). Large Φp means that some runs are close together. Discrete and categorical factors are balanced: each level occurs about equally often. The distance between two runs counts 1 for each categorical factor with different levels, and the squared coded difference for numeric factors.

**Run count.** The number entered in **Runs**.

**Model supported.** Main effects, or the quadratic model when n is at least 3(k + 1)(k + 2)/2.

**Example.** Two continuous factors, one categorical (Grade: X, Y, Z) and one discrete (Speed: 100, 200, 400), 12 runs, seed 3:

```
Latin hypercube with 12 runs; continuous factors take 12 distinct levels.
Minimum distance between runs: 1.258 (coded units).
 #  Type          A: Temperature  B: Pressure  C: Grade  D: Speed
 1  space-filling 181.67          1.4167       X         100
 2  space-filling 155             1.5833       Z         100
 3  space-filling 151.67          1.9167       X         200
 ...
```

The main-effects model for this design has D-efficiency 53 %. Latin hypercubes are weak for parameter estimation: with three continuous factors and 20 runs the quadratic model has D-efficiency 15.9 % against 61.6 % for a rotatable central composite design.

### Uniform

A Latin hypercube with a small discrepancy: the runs cover the region evenly in every projection onto one, two or more factors.

**When to use.** Computer experiments and simulations, like the Latin hypercube. A uniform design spreads the runs evenly over the whole region; a maximin Latin hypercube keeps the runs far apart from each other.

**Availability.** At least one controlled or noise factor, no mixture components.

| Option | Meaning | Default |
|---|---|---|
| **Runs** | 2 to 2000. | 10 × number of factors |
| **Exchange steps** | 0 to 2000000 trials. 0 gives a random Latin hypercube. | 20000 |
| **Seed** | 0 to 1000000000. | 1 |

**Method.** The centred L2 discrepancy (Hickernell, 1998) measures how far the fraction of runs in each box of the unit cube differs from the volume of the box, over all boxes with a corner at a vertex of the cube and all projections. The program starts from a random Latin hypercube in the unit cube and exchanges two values within a column. An exchange that lowers the discrepancy is kept; one that raises it is kept when the rise is below a threshold that falls to 0 over the steps (threshold acceptance). Each step updates the discrepancy in O(n) operations. The best design found is used. Discrete and categorical factors take the level of the interval of their unit coordinate.

**Run count.** The number entered in **Runs**.

**Model supported.** Main effects.

**Example.** Three continuous factors, 20 runs:

```
Uniform design: Latin hypercube of 20 runs with a small centred L2 discrepancy (20000 exchange steps).
Centred L2 discrepancy (squared) 0.0027012, smallest distance between runs 0.15 (unit cube).
```

The values match `scipy.stats.qmc.discrepancy(x, method="CD")`. A Sobol sequence of 16 points has 0.0078734, the Halton sequence of 20 points 0.012876.

### Sobol or Halton sequence

Points of a low-discrepancy sequence: a fixed, deterministic sequence whose first n points fill the unit cube evenly for every n.

**When to use.** Simulations in which runs are added over time: the next points of the sequence fill the gaps left by the earlier ones. Monte Carlo integration and sensitivity analysis.

**Availability.** At least one controlled or noise factor, no mixture components. The Sobol sequence takes at most 40 factors.

| Option | Meaning | Default |
|---|---|---|
| **Sequence** | `Sobol` or `Halton`. | Sobol |
| **Runs** | 2 to 100000. A Sobol sequence is best balanced for a power of 2. | 16 |
| **Skip points** | Points left out at the start, 0 to 1000000. To continue a design, enter the number of points it has. | 0 |

**Method.** Sobol: the sequence with the direction numbers of Joe and Kuo (2008), in Gray-code order, unscrambled. Halton: the radical inverses of the run number in the bases 2, 3, 5, 7, …, unscrambled. The points match `scipy.stats.qmc.Sobol(d, scramble=False)` and `scipy.stats.qmc.Halton(d, scramble=False)`. The unit coordinate u becomes low + u (high − low); discrete and categorical factors take the level of the interval of u.

**Run count.** The number entered in **Runs**.

**Model supported.** Main effects.

**Example.** Three continuous factors, 16 Sobol points, then 16 more with **Skip points** 16:

```
Sobol sequence: points 1 to 16 in 3 dimensions, unscrambled.
Centred L2 discrepancy (squared) 0.0078734, smallest distance between runs 0.2165 (unit cube).
 #  Type      A: Temperature  B: Pressure  C: Time
 1  sequence  150             1            10
 2  sequence  170             2            20
 3  sequence  180             1.5          15
 4  sequence  160             2.5          25
 ...

Sobol sequence: points 17 to 32 in 3 dimensions, unscrambled.
 1  sequence  153.75          1.9375       19.375
 2  sequence  173.75          2.9375       29.375
 ...
```

The first point of both sequences is the low corner of the region. Use **Append to runs** for the second part.

### Fast flexible filling

Runs spread evenly over any region: constrained, with categorical factors or with mixture components.

**When to use.** A space-filling design where the Latin hypercube and the uniform design do not apply: [constraints](#constraints), mixture components, categorical factors.

**Availability.** At least one controlled or noise factor. Mixture components are allowed.

| Option | Meaning | Default |
|---|---|---|
| **Runs** | 2 to 2000. | 10 × number of factors |
| **Seed** | 0 to 1000000000. | 1 |

**Method.** After Lekivetz and Jones (2015). The program draws 100 random points of the region per run (at least 5000, at most 40000) that satisfy the constraints, and groups them into as many clusters as runs by k-means (k-means++ start). In the distance, numeric factors count the squared difference in coded units, and a categorical factor counts 1 when the levels differ. Each cluster contributes the point nearest to the cluster mean, so every run lies in the region.

**Run count.** The number entered in **Runs**.

**Model supported.** Main effects.

**Example.** Temperature and Pressure with the constraint `A + 50*B <= 280` and Grade (X, Y, Z), 12 runs:

```
Fast flexible filling design: 12 clusters of 5000 points of the region (k-means); each run is the point nearest its cluster mean.
Smallest distance between runs 0.2982 (unit cube).
 #  Type     A: Temperature  B: Pressure  C: Grade
 1  filling  178.13          1.5022       Y
 2  filling  157.01          1.3866       X
 3  filling  169.66          1.8888       Z
 4  filling  184.06          1.4573       X
 ...
```

### Simplex lattice

A mixture design: the blends are placed on a regular lattice in the space of component proportions.

**When to use.** Experiments in which the components add up to a fixed total (formulations, blends) and the response depends on the proportions.

**Availability.** At least 2 mixture components. The lower bounds of the components must sum to less than the mixture total, and the upper bounds to at least the total. Process factors are crossed with the lattice. See [setup-and-data.md](setup-and-data.md) for mixture components and bounds.

| Option | Meaning | Default |
|---|---|---|
| **Lattice degree** | The proportions are multiples of 1/degree, 1 to 6. | 2 |
| **Add overall centroid** | Adds the blend with equal proportions when the lattice does not include it. | on |
| **Add axial check blends** | Adds one blend per component, shifted towards that component. Used to check lack of fit. | off |
| **Replicates** | Repeats the set of blends, 1 to 10. | 1 |

**Run count.** For q components and degree m, C(m + q - 1, q - 1) lattice points, plus the centroid (when added and not already present) and q axial blends (when added), times replicates. When there are process factors, the blends are repeated for each combination of the process-factor levels: numeric factors (continuous and discrete) at -1 and +1, that is at their lowest and highest level, and categorical factors at all their levels.

**Bounds.** Blends are laid out in pseudo-components when lower bounds exist. A blend that exceeds a component's upper bound is left out, and a note gives the count. When too few blends remain (fewer than the number of components) the program reports an error. Use the optimal design for constrained regions.

**Model supported.** Degree 1: linear blending. Degree 2: quadratic blending (each pair of components has an interaction). Degree 3 or more: cubic blending.

**Example.** Three components with no bounds (0 to 1), degree 2: 3 vertices, 3 edge midpoints and the centroid = 7 runs.

```
 #  Type      A: Oil   B: Water  C: Surfactant
 1  vertex    1        0         0
 2  edge      0.5      0.5       0
 3  edge      0.5      0         0.5
 4  vertex    0        1         0
 5  edge      0        0.5       0.5
 6  vertex    0        0         1
 7  centroid  0.33333  0.33333   0.33333
```

The model has 6 coefficients and the design 1 residual df. The pair interactions have standard errors of 4.58 σ against 1.0 σ for the linear terms, because the interaction columns are small except near the middle of an edge.

### Simplex centroid

A mixture design with all vertices, edge midpoints, face centroids, and the overall centroid.

**When to use.** Mixture experiments with 3 or more components when interactions between 3 components may matter. The design supports the special cubic model.

**Availability.** 2 to 12 mixture components, bounds as for the simplex lattice.

| Option | Meaning | Default |
|---|---|---|
| **Add axial check blends** | Adds one axial blend per component. | off |
| **Replicates** | 1 to 10. | 1 |

**Run count.** 2^q - 1 blends for q components (7 for 3, 15 for 4, 31 for 5), plus q axial blends if added, times replicates (and times the process-factor combinations).

**Model supported.** Special cubic for 3 or more components (pair interactions and the three-component interaction). Quadratic blending for 2.

**Example.** Three components: 3 vertices, 3 edges, 1 centroid = 7 runs. The design supports 7 coefficients and has 0 residual df: the fit is exact and has no error estimate. Replicates or axial blends add residual df. With axial blends and the degree-3 lattice (13 runs), residual df is 6.

### Taguchi (robust parameter)

An inner orthogonal array for the controlled factors, crossed with an outer design for the noise factors. Each inner run is made under every outer condition.

**When to use.** Robust design. The goal is settings of the controlled factors for which the response is on target and varies little under noise factors (material lots, ambient conditions, operators).

**Availability.** At least one controlled factor, no mixture components. Noise factors are optional. Without noise factors, the program produces the inner array alone, and the notes advise replicating the runs to estimate variability.

| Option | Meaning | Default |
|---|---|---|
| **Levels per continuous factor** | 2 or 3 levels for continuous factors. Other values are rejected. | 2 |
| **Inner array** | `Smallest that fits` or a named array. | Smallest that fits |
| **Outer design** | `Full factorial when small, else array`, `Full factorial` or `Orthogonal array`. | Full factorial when small, else array |

**Arrays.** An orthogonal array has columns with a fixed number of levels. A factor with s levels requires a column with s levels.

| Array | Runs | Columns |
|---|---|---|
| L4 | 4 | 3 × 2 levels |
| L8 | 8 | 7 × 2 |
| L9 | 9 | 4 × 3 |
| L12 | 12 | 11 × 2 |
| L16 | 16 | 15 × 2 |
| L16 (4-level) | 16 | 5 × 4 |
| L18 | 18 | 1 × 2, 7 × 3 |
| L25 | 25 | 6 × 5 |
| L27 | 27 | 13 × 3 |
| L32 | 32 | 31 × 2 |

With `Smallest that fits`, the program takes the first array in the order of the table that holds all factors, and prefers arrays without dummy levels. A two-level factor may use a three-level column. Its first level is then repeated as a dummy level, and a note in the preview states this.

**Outer design.** With the automatic choice, the outer design is a full factorial when it has at most 8 conditions, otherwise the smallest orthogonal array that fits.

**Run count.** (inner array runs) × (outer conditions). The limit is 100000 runs. The point type of each run names the inner and outer rows, for example `I3·O2`.

**Model supported.** Main effects. When there are noise factors and enough runs (more than twice the number of coefficients of a model with main effects and control × noise interactions), the control × noise interactions are added.

**Analysis.** Use the signal-to-noise analysis (see [analysis.md](analysis.md)) or model the control × noise interactions.

**Example.** Four controlled factors (melt temperature, hold pressure, cooling time, mould temperature), two noise factors (resin lot with 2 levels, conditioning humidity with 2 levels). The program chooses the L8 array and a full outer factorial:

```
Inner array L8 (8 runs) for 4 controlled factors.
Outer design: full factorial in 2 noise factors (4 conditions).
 #   Type   A: Melt temperature  B: Hold pressure  C: Cooling time  D: Mould temperature  E: Resin lot  F: Conditioning humidity
 1   I1·O1  230                  400               8                50                    Lot 4471     35
 2   I1·O2  230                  400               8                50                    Lot 4471     65
 3   I1·O3  230                  400               8                50                    Lot 4518     35
 4   I1·O4  230                  400               8                50                    Lot 4518     65
 5   I2·O1  270                  400               8                90                    Lot 4471     35
 ...
```

8 × 4 = 32 runs. The model has main effects and the 8 control × noise interactions (14 terms plus the intercept, 17 residual df). D-efficiency 100 %.

## Augmenting existing runs

The methods of the **Augment** group add runs to the runs on the Runs sheet, as the next stage of a sequential study. They are available when the project has runs that are not excluded and controlled or noise factors without mixture components (**Replicate runs** also works with mixture components). Excluded runs are left out. The preview shows only the new runs; the button **Add runs** adds them after the existing runs, and the Evaluate page with source **Design preview** evaluates the existing and new runs together.

**New blocks.** With **New block** (or **Each copy as a new block**), the new runs form a new block: the categorical **Block** factor gains a level (the next number), and the new runs take it. Without a Block factor, the program creates one with the existing runs in block 1 and the new runs in block 2. A block absorbs a shift between the stages (another day, batch or operator), so that it does not bias the effects. Without the option, the new runs go into the last existing block (Fold-over, Complementary fraction, Axial and center points) or keep the blocks of the runs they copy (Replicate runs).

Two example projects show a sequential study: `mfg-coating-foldover` (a resolution III screen, then the fold-over that the Analysis page suggests) and `bio-enzyme-axial` (a factorial with center points, then axial and center points in a second block). Their blank files hold the first stage, and their notes describe the power of the plan from the Evaluate page.

The **Model** line holds the model of the combined design (linear after a fold-over, linear or two-factor interactions after a complementary fraction, quadratic after axial points), without the block factor, which the analysis adds as a main effect.

### Fold-over

Adds the mirror image of the existing runs.

| Option | Meaning | Default |
|---|---|---|
| **Fold over** | **All factors**: every numeric and two-level categorical factor takes its opposite value (coded x becomes −x, the two levels swap). A single factor: only that factor changes. Factors with more than two levels keep their settings. | All factors |
| **Center points** | Center points added to the new runs. | 0 |
| **New block** | The new runs form a new block. | on |

- In a resolution III fraction, the fold-over on all factors makes every main effect clear of two-factor interactions: the combined design has resolution IV. The words of odd length leave the defining relation.
- The fold-over on one factor makes that factor's main effect and all its two-factor interactions clear of other main effects and two-factor interactions: the words that contain the factor leave the defining relation.
- In a resolution IV fraction or a full factorial, the mirror image of all factors repeats the existing runs, and the program reports an error. Fold over a single factor or use **Complementary fraction**.
- Runs that are their own mirror image (center points) are not repeated, and a note gives their number. Discrete factors take their level nearest the mirrored value.
- It works for any existing runs, including non-regular designs such as Plackett-Burman. When the combined runs form a regular fraction, the notes give its resolution and alias structure.

**Example.** Five continuous factors in the 2^(5-2) fraction with D = AB, E = AC (8 runs, resolution III: A + BD + CE, B + AD + CDE, …). The fold-over on all factors adds 8 runs:

```
Fold-over on all factors: the mirror image of the 8 existing runs.
Together with the existing runs: 2^(5-1) fraction, 16 runs, resolution IV.
Alias structure (up to three-factor interactions):
  B + CDE
  C + BDE
  D + BCE
  E + BCD
  BC + DE
  BD + CE
  BE + CD
The new runs form block 2; the existing runs become block 1.
```

A is clear of all two-factor interactions, and every main effect is clear of the two-factor interactions.

### Complementary fraction

Adds a second fraction of the same size to an existing regular two-level fraction, so that the two together are a fraction of twice the size with the highest resolution.

| Option | Meaning | Default |
|---|---|---|
| **Resolution** | **Highest**, **At least IV** or **At least V**. With a minimum that cannot be reached, the program reports an error with the resolution that can. | Highest |
| **Center points** | Center points added to the new runs. | 0 |
| **New block** | The new runs form a new block. | on |

**Method.** The program finds the fraction in the existing runs: the runs where every controlled or noise factor is at its low or high end must form a regular 2^(k−p) fraction (replicates and center points are allowed; every factor needs two levels). It finds base factors whose settings form a full factorial and expresses every other factor as ± a product of base factors (its generator). The new fraction has the same generators with some signs changed. Changing the signs of a set S of generators removes from the defining relation of the combined design every word that is a product of an odd number of generators of S. The program tries all 2^p − 1 sets (up to 12 generators) and takes the one with the highest resolution and then the fewest short words (minimum aberration). Both fold-overs are among these sets.

**Example.** For six factors with E = ABCD and F = ABC (16 runs, I = ABCDE = ABCF = DEF, resolution III), the complementary fraction changes the sign of the generator of F. The combined 32 runs have I = ABCDE: resolution V. The fold-over on all factors would leave ABCF: resolution IV. For the minimum-aberration 2^(6-2) fraction (I = ABCE = BCDF = ADEF), every second fraction leaves a word of length 4, and **At least V** reports *one more fraction of 16 runs reaches resolution IV at most*.

### Axial and center points

Adds the axial (star) points and center points that turn a two-level factorial into a central composite design, for a quadratic model.

| Option | Meaning | Default |
|---|---|---|
| **Axial distance** | **Rotatable**: α = n_F^(1/4), with n_F the number of factorial points (per categorical combination). **Orthogonal**: with **New block**, the α that makes the block orthogonal to the squared terms; otherwise the orthogonal-design α of the [central composite design](#central-composite) with all center points. **Face-centered**: α = 1. **Spherical**: α = √k. **Practical**: α = k^(1/4). | Rotatable |
| **Center points** | Center points added with the axial points, per categorical combination. | 2 |
| **New block** | The new runs form a new block. | on |

- The factorial points are the existing runs where every numeric controlled or noise factor is at its low or high end; at least one is needed, and at least 2 numeric factors. Axial points are added for each combination of categorical levels among them.
- Orthogonal blocking: α = sqrt(n_F (2k + c_a) / (2 (n_F + c_f))), with c_f the existing center points and c_a the new ones (per categorical combination). With **New block** and another axial distance, a note gives this value.
- A note lists the factor ranges that the axial points exceed (α > 1), and another warns when the existing runs have no center points.
- Discrete factors take their level nearest the axial value; when that repeats a factorial point, the program reports an error.
- With [constraints](#constraints), an axial point outside the region moves inward along its axis to the boundary of the region (the largest feasible distance from the centre, found by bisection), and a note gives the number of such points. Example: a 2² factorial over 0 to 10 with `A + B <= 17` gets the rotatable axial point A = 12.07, B = 5 moved to A = 12.

**Example.** Five continuous factors in a full 2^5 factorial with 3 center points (35 runs). Axial and center points with **Orthogonal** and 3 center points add 13 runs: α = sqrt(32 × 13 / (2 × 35)) = 2.438. The combined 48 runs evaluated for the quadratic model: 21 coefficients, 27 residual df, 5 pure error df, D-efficiency 84.94 %, G-efficiency 97.55 %.

### Replicate runs

Adds copies of the existing runs: their controlled, noise and mixture settings (environmental factors are measured again).

| Option | Meaning | Default |
|---|---|---|
| **Copies** | Number of copies, 1 to 10. | 1 |
| **Each copy as a new block** | Each copy forms a new block. | off |

Replicates give pure-error degrees of freedom and more power (see the [power table](#power-table) and [Sample size](#sample-size)). Replicates must have equal settings of every factor, the block included, to count as pure error.

## Constraints

[Constraints](setup-and-data.md#constraints) on the Setup page (linear inequalities such as `Temperature + 4*Pressure <= 260` and excluded combinations such as `not (Catalyst = Ni and Temperature < 150)`) remove part of the region. A run satisfies them or breaks them.

| Design | With constraints |
|---|---|
| Optimal (custom) | Built inside the region (see below). |
| Extreme vertices | The vertices of the region. |
| Axial and center points | Axial points outside the region move inward to its boundary; other runs that break a constraint are left out. |
| Fold-over, complementary fraction, replicate runs, full factorial, fractional factorial, Plackett-Burman, definitive screening, central composite, Box-Behnken, Latin hypercube, simplex designs, Taguchi | The runs that break a constraint are left out. A note says *N of the M runs break the constraints and were left out, so the design loses its balance*; when no run breaks one, the note says *Every run satisfies the constraints*. When every run breaks a constraint, the program reports an error. |

The example projects `chem-sealant-constrained` (a mixture of three components with bounds and two linear constraints, crossed with a cure temperature; I-optimal) and `chem-hydrogenation-constrained` (a temperature and pressure limit and an excluded catalyst and temperature combination; D-optimal) show both kinds.

**Optimal designs inside the region.**

- Random starting runs are drawn until they satisfy the constraints. When 200 draws fail, the joint factors take random candidate points, and starts that never reach the region do not count.
- Every exchange of a coordinate or of a candidate point is skipped when the run would break a constraint.
- With linear constraints, the mixture components and the continuous factors that appear in linear constraints form one group that moves together over candidate points: the vertices of the region (bounded by the factor ranges, the mixture total and the linear constraints of these factors), the midpoints of its edges, the centroid of the vertices, and a lattice (mixture blends crossed with the levels −1, −0.5, 0, 0.5, 1 of the continuous factors, or fewer levels for many factors), filtered by the constraints. Single-coordinate moves on the 11-level grid stay available. For a first-order model the D-optimal design lies on the vertices of the region, so these candidates contain it.
- The I criterion averages over the feasible region: the moment matrix comes from random points that satisfy the constraints.
- When no design is found, the program reports *no non-singular design inside the constrained region was found*.

Example: A and B on −1 to 1 with `A + B <= 1` (a pentagon with vertices (−1, −1), (1, −1), (1, 0), (0, 1), (−1, 1)). The 6-run D-optimal design for the linear model uses only these vertices and reaches the determinant of the best of all 210 multisets of 6 vertices.

**Evaluate page.** The fraction of design space plot, the average prediction variance and G-efficiency use random points of the feasible region only (points outside it are drawn again, up to 200 000 draws), and the search for the largest prediction variance stays inside it. For A and B on −1 to 1 with `A + B <= 0` the region is a triangle, and the average prediction variance is trace(M^-1 W) with the moments of the triangle, E[(1, a, b)] = (1, −1/3, −1/3), E[a²] = E[b²] = 1/3, E[ab] = 0. A warning *Runs that break the constraints (row …)* lists the runs outside the region.

### Extreme vertices

The vertices of the region of the mixture components and continuous factors, bounded by their ranges (the component bounds and the mixture total) and the linear constraints between them, with the midpoints of the edges and the centroid.

**Availability.** At least 2 mixture components, or continuous factors with linear constraints.

| Option | Meaning | Default |
|---|---|---|
| **Edge midpoints** | Adds the midpoint of every edge of the region (point type `edge`). Needed for quadratic and Scheffé quadratic models. | on |
| **Centroid runs** | Runs at the centroid of the vertices (point type `centroid`), 0 to 10. | 1 |

**Method.** The region is a polytope in the coded units of its factors (pseudo-components for mixture components). A vertex is a point where as many bounds and constraints are tight as the region has dimensions: the program solves the linear system of every such choice of tight bounds and constraints (with the mixture total) and keeps the solutions that satisfy all bounds and constraints (point type `vertex`). Two vertices span an edge when they share all but one of their tight bounds and constraints. Discrete and categorical factors are crossed with the points: every combination of their levels gets every point. An excluded combination whose other clauses hold for a combination of levels and that leaves a single comparison on a continuous factor of the region bounds that factor for that combination: `not (Catalyst = Ni and Temperature < 150)` gives Temperature ≥ 150 in the region of the Ni runs, whose vertices then lie on that bound. Linear constraints that include a discrete factor, and excluded combinations with several comparisons, are not part of the vertices; points that break them are left out, and a note says so. Up to 300 000 linear systems are solved; a larger problem reports an error and calls for an optimal design.

The model line is quadratic with edge midpoints and linear without. An extreme vertices design for many factors has many runs; an optimal design picks a subset of such points for a given run count.

**Example.** Three mixture components with bounds 0.1 to 0.6, 0.1 to 0.6 and 0.1 to 0.5 (total 1). The region is a hexagon: two components at a bound and the third from the total give the vertices (0.1, 0.6, 0.3), (0.6, 0.1, 0.3), (0.1, 0.4, 0.5), (0.4, 0.1, 0.5), (0.6, 0.3, 0.1), (0.3, 0.6, 0.1). With the constraint `A + B <= 0.8` (so the third component is at least 0.2), the last two give way to (0.6, 0.2, 0.2) and (0.2, 0.6, 0.2). With the defaults the design has 6 vertices, 6 edge midpoints and the centroid: 13 runs.

## Choosing a design

| Situation | Design |
|---|---|
| 2 to 4 factors, interactions matter | Full factorial |
| 5 to 15 two-level factors, find the active ones | Fractional factorial, resolution IV (main effects clear of interactions) |
| Many factors, few runs, main effects only | Plackett-Burman |
| Categorical factors with 3 or more levels, or mixed level counts, main effects | Orthogonal array |
| Main effects to estimate, interactions possible, too few runs for the interaction model | Optimal (D) with the interactions as **Potential terms** |
| 6 or more continuous factors, curvature possible | Definitive screening |
| 2 to 6 continuous factors, fit a quadratic model, extension beyond the ranges allowed | Central composite, rotatable |
| Same, ranges are hard limits | Central composite, face-centred or inscribed, or Box-Behnken |
| 3 to 7 factors, corners infeasible | Box-Behnken |
| Constraints, mixed factor types, odd run budget, special model | Optimal |
| Parameters of a known nonlinear model (decay, saturation, rate law) | Optimal (nonlinear model) |
| Some factors hard to change (oven temperature, set-up) | Split-plot (optimal) |
| Bounded or constrained mixture, all corners of the region wanted | Extreme vertices |
| Existing data, add runs | Optimal with **Augment existing runs** |
| Resolution III screening, main effects confounded with interactions | Fold-over (all factors) |
| One factor or interaction confounded with others | Fold-over on one factor, or Complementary fraction |
| Two-level factorial, curvature found | Axial and center points |
| Too little power or no pure error | Replicate runs |
| Environmental conditions known in advance | Optimal with **Known values of** |
| Prediction over the region matters more than coefficients | Optimal, I criterion |
| Simulation or unknown response form | Latin hypercube or Uniform |
| Simulation, runs added over time | Sobol or Halton sequence |
| Model of a simulation or a smooth response on a space-filling design | Any space-filling design, then a [Gaussian-process model](models.md#gaussian-process-models) |
| Space filling with constraints, categorical factors or mixtures | Fast flexible filling |
| Software or configuration testing | Covering array |
| Variation of batches, samples, operators, measurements | Variance components |
| Components of a blend, fixed total | Simplex lattice or centroid; optimal when bounds constrain the region |
| Response must be insensitive to noise | Taguchi |

Guidelines:

- **Fix the model first.** A design is good for a model. Select the model (main effects, interactions, quadratic) from the questions the experiment must answer, then compare the designs on the Evaluate page with that model.
- **Sequential strategy.** Screen with a fractional factorial, Plackett-Burman or definitive screening design. Follow with a response surface design on the factors found active. Fold over or augment a screening design when an ambiguity remains: the Analysis page suggests a fold-over when significant effects are aliased. Add axial and center points to a factorial that shows curvature.
- **Budget.** The number of runs must exceed the number of model coefficients. Reserve at least 4 to 6 residual df and centre points for an error estimate. Power is low below that (see the power table and **Sample size…** on the Evaluate page).
- **Resolution.** Resolution III is enough for screening when interactions are small. Use IV or V when interactions are likely.
- **Compare numerically.** For three factors and a quadratic model, with the quadratic preset on the Evaluate page:

| Design | Runs | Residual df | D-eff. | G-eff. | Average prediction variance | Largest VIF |
|---|---|---|---|---|---|---|
| Central composite, rotatable (6 centre) | 20 | 10 | 61.58 % | 74.65 % | 0.2135 | 1.02 |
| Central composite, face-centred (6 centre) | 20 | 10 | 36.67 % | 63.04 % | 0.2953 | 1.82 |
| Box-Behnken (5 centre) | 17 | 7 | 34.03 % | 43.17 % | 0.3415 | 1.01 |
| D-optimal (default runs) | 16 | 6 | 45.85 % | 72.79 % | 0.4836 | 1.11 |
| I-optimal (16 runs) | 16 | 6 | 43.00 % | 78.55 % | 0.3397 | 1.42 |
| D-optimal, 20 runs | 20 | 10 | 46.40 % | 82.57 % | 0.4085 | 1.04 |
| Full factorial, 3 levels | 27 | 17 | 44.21 % | 72.73 % | 0.2201 | 1.0 |
| Latin hypercube, 20 runs | 20 | 10 | 15.91 % | 11.25 % | 0.6055 | 1.33 |

The central composite design has the best precision per run, and the optimal designs are close with 16 runs. The Latin hypercube is not suited to this question.

## Recommend…

**Recommend…** above the method list opens a dialog that lists candidate designs for the goal of the study and the current factors.

| Control | Meaning |
|---|---|
| Goal | Screening, interactions, optimisation, mixture, robustness, space filling, configuration testing or variance components. |
| **Runs at most** | The run budget. Empty: no budget. |

Each card gives the design name, its run count and the reason for it. **Use** selects the method with the proposed options on the Design page and shows the preview. Designs over the budget are greyed out and listed after the others. The rules follow the table of [Choosing a design](#choosing-a-design): for example, with constraints or mixture components the first candidate is an optimal design, and definitive screening is proposed for six or more numeric factors. With a budget, optimal and space-filling designs take the budget as their run count. Methods not available for the factors are left out. A note says what to add when the factors do not fit the goal (random factors, mixture components, noise factors).

Example: four continuous factors.

| Goal, budget | Candidates (runs) |
|---|---|
| Screening, none | Plackett-Burman (8), definitive screening (9), D-optimal for main effects (11) |
| Interactions, 10 | Bayesian D-optimal with the six interactions as potential terms (10); full factorial with 3 centre points (19, over budget) |
| Optimisation, 30 | Box-Behnken (29), I-optimal quadratic (30); central composite (31, over budget) |
| Space filling, 40 | Latin hypercube, uniform design, Sobol sequence (40 each) |

## Evaluate page

The Evaluate page measures how well a set of runs supports a model. It evaluates the runs before they are made (**Design preview**) or the current runs of the project (**Current runs**). The page updates when the project changes, and when a control changes.

### Controls

| Control | Meaning | Default |
|---|---|---|
| Source (**Current runs** / **Design preview**) | The runs to evaluate: those on the Runs sheet without excluded ones, or the previewed design. A preview that augments existing runs is evaluated together with them. | Current runs |
| Model (**Default model**, **Linear**, **Two-factor interactions**, **Quadratic**, **Cubic**, **Custom formula**) | The model terms. **Default model**: for a preview, the model the design supports. For current runs, the model of the last applied design with measured environmental and block factors added as main effects; without a design, quadratic when the runs allow it (at least 4 more runs than terms), otherwise two-factor interactions or linear. | Default model |
| **Model formula** | A formula, shown with **Custom formula**. Press Enter to evaluate. See [models.md](models.md). | empty |
| **Environment interactions** | Shown for the two-factor-interaction, quadratic and cubic presets. Adds interactions between environmental and designed factors. | off |
| **Evaluate** | Runs the evaluation. | |
| **Effect / σ** | The size of the effect to detect, in units of the error standard deviation σ, for the power table. | 2 |
| **α** | Significance level of the tests, above 0 and below 0.5. | 0.05 |
| **Target power** | The power to reach, for the detectable effect and the sample size. Above α and below 1. | 0.8 |
| **Half-width / σ** | Largest acceptable half-width of the 1 − α confidence interval of a predicted mean, in units of σ. Empty: no precision target. | empty |
| Distribution list | Distribution of the response for power: Normal, Binomial, Poisson, Negative binomial, Gamma (see [Power for other distributions](#power-for-other-distributions)). | Normal |
| **Baseline**, **Trials**, **θ**, **CV** | Shown for the other distributions: the expected mean (a probability for the binomial), the trials per run (binomial), the negative binomial shape, the coefficient of variation (gamma). | 0.5 or 10, 1, 1, 0.3 |
| **Whole-plot ratio** | Shown for runs in whole plots (a Whole plot factor, or a split-plot preview): the ratio of the whole-plot variance to the run-to-run variance. See [Split-plot runs](#split-plot-runs). | 1 |
| **Sample size…** | Compares designs and run counts for the model (see [Sample size](#sample-size)). Not available for runs in whole plots. | |

Runs that lack a value for a factor in the model are not counted, and a warning gives the number. If no run has all values, an error is shown. A model with environmental factors cannot be evaluated on current runs before those factors are measured: the program reports an error.

### Layout

- The model formula in text form.
- **Statistics** (list below).
- Warnings, marked with ⚠.
- A table with one row per model coefficient: **Term**, **Std. error / σ**, **VIF**.
- A table with one row per tested model term: **Term**, **df**, **Power**, **Detectable effect / σ**. Rows with power below the target are shown in a muted colour.
- A heat map **Correlation of model terms (|r|)**.
- A plot **Fraction of design space**.

### Statistics

Notation: X is the model matrix (n runs, p columns, coded units), M = X'X, and σ² the error variance. x denotes the model row of a point in the factor space.

**Runs (n).** The number of runs used.

**Model coefficients (p).** The number of columns of X, including the intercept.

**Residual df.** n minus the rank of X. Residual degrees of freedom are what remains to estimate σ. With 0, the design fits the model exactly, error cannot be estimated, tests are impossible and the power table stays empty. A warning appears. Aim for at least 4 to 6.

**Pure error df.** The degrees of freedom from replicated runs: n minus the number of distinct runs (equal settings of every factor, as for the lack-of-fit test on the Analysis page). They estimate σ without depending on the model.

**Lack-of-fit df.** Residual df minus pure error df: the degrees of freedom of the lack-of-fit test. Blank without residual df.

- Without replicated runs, a warning says that the error estimate comes from the residual alone, which contains any lack of fit, and that lack of fit cannot be tested. Centre points are the usual replicates.
- With 1 to 3 pure error df and some lack-of-fit df, a warning says that the lack-of-fit test has little power.

**D-efficiency.** 100 × det(M)^(1/p) / n.

- It measures the information on all coefficients together, per run.
- 100 % is reached by an orthogonal design with all columns at ±1 (a two-level factorial for a main-effects or interaction model).
- Models with squared terms cannot reach 100 %. Values of 40 % to 70 % are normal for second-order designs.
- It is 0 when the model has terms that cannot be estimated (aliased terms).
- Use it to compare designs for the same model and factor region. Values from different models or different regions are not comparable.
- For models with mixture components, values stay far below 100 % even for the best designs: the {3, 2} simplex lattice, the D-optimal design for the Scheffé quadratic model of three unconstrained components, has 4.17 %. A warning on the Evaluate page and a note of optimal designs say so. Compare such values only between designs for the same mixture model.

**G-efficiency.** 100 × p / (n × max over the region of x'M^-1 x).

- It relates the worst-case prediction variance to that of the ideal case, a design with a maximum scaled prediction variance of p.
- 100 % is the upper limit: the maximum of n x'M^-1 x over the region cannot be below p.
- Values of 50 % or more mean no part of the region is poorly predicted. The maximum is found by sampling and a local search.
- Blank when the model is not fully estimable.

**A (trace of (X'X)⁻¹).** The sum of the coefficient variances in units of σ². Smaller is better. It falls when runs are added. It is also the criterion minimised by an A-optimal design.

**Average prediction variance.** The mean of x'M^-1 x over the factor region, estimated from 2000 random points. It is the variance of a predicted mean response in units of σ². For example, 0.2 means that the standard error of the prediction is sqrt(0.2) σ = 0.45 σ on average. Smaller is better. It is the quantity minimised by an I-optimal design. Blank when the model is not fully estimable.

**Fraction of design space with half-width ≤ d σ.** Shown when **Half-width / σ** holds a value d. The fraction of the 2000 random points of the region where the half-width of the 1 − α confidence interval of the predicted mean, t(1 − α/2, residual df) σ sqrt(x'M^-1 x), is at most d σ. A common target is 80 % or more of the region. Blank without residual df.

### Table columns

**Std. error / σ.** The standard error of the coefficient in units of σ: sqrt of the corresponding diagonal element of M^-1. For a coded coefficient this is the standard error of half the effect (the change in response when the factor goes from 0 to +1). For a two-level orthogonal design with n runs it is 1/sqrt(n). Smaller is better. With the standard deviation of the experiment (σ) known, multiply the value by σ.

**VIF** (variance inflation factor). VIF = 1 / (1 - R²), where R² is the coefficient of determination of the regression of this column on all other non-intercept columns of the model (centred). It is 1 for an orthogonal column and larger when the column is correlated with the others. The variance of the coefficient is multiplied by the VIF compared with an orthogonal design.

| VIF | Reading |
|---|---|
| 1 | Orthogonal |
| up to 2 | Small correlation, acceptable |
| 2 to 5 | Moderate. Estimates are correlated. |
| above 5 to 10 | Strong. Coefficients are imprecise and confounded. |

The intercept has no VIF. A blank VIF means that the column could not be computed.

### Power table

The table has one row per model term with a test: the intercept and the linear blending terms of a mixture model (whose coefficients are blend responses, not effects) have none.

**df.** The numerator degrees of freedom of the term's test: the number of its estimable columns. Numeric terms have 1. A categorical factor with k levels has k − 1, and its interactions have k − 1 per numeric factor and the product of the k − 1 for several categorical factors.

**Power.** The probability that the partial F-test of the term (the test of the analysis of variance on the Analysis page) is significant at level α when the term has an effect of size **Effect / σ**. With β the coefficients of the term's columns at that effect, V the block of M^-1 for those columns, the noncentrality is λ = β' V^-1 β, and the power is P(F(df, residual df, λ) > F crit), with F crit the 1 − α quantile of the central F distribution. It is blank when there are no residual df. A power of 80 % or more is the usual target, and rows below the target are muted. Power increases with the number of runs, with the effect size, and with the residual df.

The size of the effect:

- **Numeric terms.** An effect of **Effect / σ** error standard deviations across the coded range: the coefficient is β = (Effect / σ) / 2 in units of σ, and λ = β² / (M^-1)ii. For squared terms the same coefficient is used.
- **Categorical terms.** A difference of **Effect / σ** between two levels, with the other levels midway: the effects of the levels are +(Effect / σ) / 2, −(Effect / σ) / 2 and 0. For a categorical factor in an interaction with numeric factors, the same holds for the slopes; for interactions of categorical factors, the pattern is the product of such patterns (a 2 × 2 sub-table with ±(Effect / σ) / 2). The power shown is that of the least favourable pair of levels: the smallest λ over all pairs. In a balanced design every pair gives the same λ. For a two-level factor this is the same as for a numeric term. For a product with a factor that applies on only some levels of the categorical factor ([restricted columns](models.md#conditional-factors-in-models)), the pairs are those of the levels where it applies, and the coefficients of each pattern come from least squares over those levels, since the coefficients of such columns are not the effects of single levels.

**Detectable effect / σ.** The smallest **Effect / σ** that the term's test detects with the target power: the effect at which λ reaches the noncentrality with power equal to the target. The column title gives the target. Effects of this size or larger are detected with at least the target power; smaller ones may go unnoticed. Blank without residual df.

For the example of four factors in a 2^(4-1) fraction (8 runs, 3 residual df) with Effect / σ = 2, power is 49 %. The 18-run full factorial with 2 centre points (7 residual df) reaches 92.7 % for each coefficient of the two-factor-interaction model. Set **Effect / σ** to the smallest effect that matters, in units of the run-to-run standard deviation, which comes from earlier experiments or repeated runs.

**Example.** Three continuous factors in a 2^3 factorial with 3 centre points (11 runs), evaluated for the two-factor-interaction model with Effect / σ = 2 and Half-width / σ = 1.5:

| Statistic | Value |
|---|---|
| Residual df | 4 |
| Pure error df | 2 |
| Lack-of-fit df | 2 |
| Fraction of design space with half-width ≤ 1.5 σ | 69.3 % |

Each of the six terms has 1 df, power 57.2 % and a detectable effect of 2.659 σ at 80 % power. The warning *Only 2 pure-error df from replicated runs* appears. The values agree with R: `1 - pf(qf(0.95, 1, 4), 1, 4, ncp = 8)` is 0.5716 (λ = 8 × 1² for β = 1 and (M^-1)ii = 1/8).

For a factor with three levels (a, b, c) crossed with a two-level factor and run twice (12 runs), the main effect of the categorical factor has 2 df; at Effect / σ = 2 each level has 4 runs, λ = 4 × (1² + 1²) = 8, and the power with 6 residual df is 48.6 %.

### Power for other distributions

For a response that will be analysed as a [generalised linear model](models.md#response-distributions-generalised-linear-models), power depends on the expected mean. With the distribution list set, the page assumes every run has the **Baseline** mean (effects small compared with it), so every run has the same working weight w:

| Distribution | w (default link) |
|---|---|
| Binomial (logit) | trials × p (1 − p), with p the baseline probability |
| Poisson (log) | μ, the baseline mean |
| Negative binomial (log) | μ / (1 + μ / θ) |
| Gamma (log) | 1 / CV² |

The covariance of the coefficients is then (X'X)⁻¹ / w. **Effect** is on the link scale across the coded range: for the logit link a log odds ratio, for the log link a log rate ratio (an effect of 0.5 is a ratio of e^0.5 = 1.65 from low to high). The noncentrality of a term is w times that of the normal case with σ = 1, and the power is that of the Wald chi-square test (likelihood ratio tests are close to it); for the gamma, whose dispersion is estimated, the F test with the residual df as for the normal distribution. With the chi-square test, power does not need residual df. The detectable effect is on the link scale, and **Sample size…** and **Half-width / σ** (on the link scale, with the normal quantile) use the same weight.

Example: three factors in a 2³ factorial, the linear model, a Poisson count with baseline mean 10 and Effect 0.5: λ = 0.25² × 8 × 10 = 5, power 60.9 %, detectable effect at 80 % power 0.6265 (R: `1 - pchisq(qchisq(0.95, 1), 1, ncp = 5)`). For a binomial response with baseline 0.3, 20 trials per run and Effect 1: w = 4.2, λ = 8.4, power 82.6 %.

### Sample size

**Sample size…** compares designs for the model of the page, at the **Effect / σ**, **α**, **Target power** and **Half-width / σ** of the page. The calculation can take a few seconds and can be cancelled. A dialog shows the model formula, notes, and a table with one row per design:

| Column | Meaning |
|---|---|
| **Design** | The evaluated runs (**Current runs** or **Design preview**), each available design method with its default options, and the optimal designs found by the search below. |
| **Runs** | Runs counted. |
| **Residual df** | n minus the rank of X. |
| **Lowest power** | The lowest power over the terms of the power table. Blank when terms are not estimable or there are no residual df. |
| **Runs for (target) power** | The runs needed when the design is repeated r times, as r × n, with the smallest r (up to 50) for which every term reaches the target power: the noncentrality grows by r, and the residual df become r × n − rank. `> 50 × n` when 50 repeats are not enough. |
| **Half-width ≤ d σ** | Only with a half-width target: the fraction of the design space where the confidence interval of the predicted mean is at most d σ. |
| **Note** | Terms that are not estimable (aliased), or the target the optimal design reaches. |

Rows that reach the target power are marked as good, and rows where the model is not estimable are muted.

- **Optimal (D), n runs.** The smallest run count n for which a D-optimal design (5 random starts) gives every term the target power. The search starts at the number of model coefficients plus one, doubles the excess until the target is reached, then bisects. Power does not always increase by one run for optimal designs, so a design with a slightly different run count can reach the target as well.
- **Optimal (I), n runs.** Only with a half-width target: the smallest run count for which an I-optimal design has the half-width target over 80 % of the design space, by the same search.
- The search covers designs of up to 1000 runs; a note says when no design reaches the target.
- The generated designs set only controlled and noise factors, so their rows leave out the model terms with environmental or block factors, and a note names them. The row of the evaluated runs keeps the full model.
- When the evaluated runs have no values for the model factors (for example, before any runs exist), a note says so and the other rows still appear.

**Example.** For the 11-run design above, the two-factor-interaction model, Effect / σ = 2 and Half-width / σ = 1.5 (the rows of the fractional factorial, which is the full factorial for three factors, the Latin hypercube and the Taguchi design are left out here):

| Design | Runs | Residual df | Lowest power | Runs for 80.0 % power | Half-width ≤ 1.5 σ |
|---|---|---|---|---|---|
| Design preview | 11 | 4 | 57.2 % | 22 (2 × 11) | 69.3 % |
| Full factorial | 8 | 1 | 17.6 % | 16 (2 × 8) | 0.0 % |
| Plackett-Burman | 4 | 0 | | | |
| Definitive screening | 9 | 2 | 16.6 % | 36 (4 × 9) | 0.5 % |
| Central composite | 20 | 13 | 74.4 % | 40 (2 × 20) | 99.7 % |
| Box-Behnken | 17 | 10 | 44.0 % | 51 (3 × 17) | 87.8 % |
| Optimal (D), 13 runs | 13 | 6 | 81.3 % | 13 | 94.7 % |
| Optimal (I), 12 runs | 12 | 5 | 74.3 % | 24 (2 × 12) | 92.2 % |

The Plackett-Burman design cannot estimate the interactions (*Not estimable (aliased): A\*B, A\*C, B\*C*). A 13-run D-optimal design reaches 80 % power for every term with fewer runs than the factorial with centre points repeated twice.

### Split-plot runs

When the evaluated runs are grouped in whole plots (by a Whole plot factor, or a split-plot design preview), the page uses the information of the [mixed model](analysis.md#mixed-models-whole-plots-and-random-blocks) at the **Whole-plot ratio** η:

- M = X'V⁻¹X with V = I + η ZZ', in units of the run-to-run variance σ². The standard errors, efficiencies, A, the prediction variance and the fraction of design space use this M. The VIF and the correlations stay those of the model columns.
- The statistics **Whole plots**, **Whole-plot error df** and **Subplot error df** replace the residual, pure error and lack-of-fit df. A column of the model is a whole-plot column when it is constant within every whole plot; the whole-plot error df are the whole plots minus the whole-plot columns, and the subplot error df the runs minus the whole plots minus the other columns.
- The power table has a column **Error df**: whole-plot terms are tested on the whole-plot error df, the other terms on the subplot error df. These are the exact df of a balanced split-plot design; the analysis uses Satterthwaite df, which agree with them in balanced designs.

Example: `mfg-coating-splitplot-blank.sdoe` (9 whole plots of 4 runs) with its quadratic model and Effect / σ = 2: 3 whole-plot error df and 19 subplot error df. The standard error of the oven temperature coefficient is 0.4325 σ and its power 36.2 %; film thickness has 0.1859 σ and 99.9 %. Whole-plot factors need more whole plots, not more runs per whole plot, for power.

### Correlation map

The heat map shows |r|, the absolute value of the correlation between pairs of model columns (without the intercept), including columns that cannot be estimated.

- 0 (light): the columns are orthogonal. The effects can be estimated independently.
- 1 (dark): the columns are identical or opposite. The effects are fully confounded (aliased).
- Values between 0.3 and 0.7 mean partial aliasing.

The map is the way to see the alias structure of any design, including non-regular designs like Plackett-Burman 12 runs. For regular fractions, pairs with |r| = 1 are the alias pairs listed on the Design page.

Warnings report pairs with |r| above 0.9, and pairs with |r| above 0.5 when one of the two terms involves an environmental factor ("the environmental effect is partly confounded with the factor effect"). A warning **Not estimable (aliased)** lists the terms that the runs cannot separate from other terms. These terms are removed from the table and D-efficiency is 0.

**Example.** The five-factor 2^(5-2) fraction (8 runs, resolution III) evaluated for the two-factor-interaction model has 16 coefficients and 8 runs:

```
Not estimable (aliased): A*B, A*C, A*D, A*E, B*D, C*D, C*E, D*E.
A and B*D are correlated (r = 1).
A and C*E are correlated (r = 1).
...
```

For the linear model the same runs have D-efficiency 100 %, 2 residual df, all VIF 1.00. Power at Effect / σ = 2 is 35.7 %, at Effect / σ = 1 it is 13.8 %.

### Fraction of design space plot

The plot shows the scaled prediction variance (SPV) n x'M^-1 x (vertical axis) of random points in the factor region sorted from low to high (horizontal axis, 0 to 1). A point (f, v) means that a fraction f of the region has SPV at most v.

- A flat curve means uniform prediction quality.
- A curve that rises steeply at the right means a small part of the region (usually the corners) is predicted poorly.
- A low curve is better. Compare designs with the same n, since the SPV is scaled by n.
- The maximum of the SPV is the quantity in G-efficiency: G = 100 × p / maximum. The mean of the curve divided by n is the average prediction variance.
- With a **Half-width / σ** value d, a horizontal line marks the SPV at which the half-width equals d σ: n (d / t)², with t = t(1 − α/2, residual df). The curve is below the line on the fraction of the region given in the statistics. The line is left out when it lies far above the curve.

### Reading the page

1. Check the residual df. Zero or near zero means the design cannot support the model with an error estimate.
2. Check the warnings and the correlation map for aliased terms that matter.
3. Check the VIF column: values above 5 for terms of interest are a problem.
4. Check the power table at the smallest effect of interest, or read the detectable effect for the target power.
5. Compare D- and G-efficiency and the average prediction variance with alternative designs for the same model.
6. When the power is too low, use **Sample size…** to see how many runs reach the target.

## Adding single runs

The **Next run…** button on the Runs page opens a dialog that suggests one run at a time. It takes the current values of the environmental factors, and **Suggest** gives settings for the controlled factors.

- **Most informative**: the settings with the largest prediction variance x'(X'X)^-1 x under the current runs and model, found by random starts and a local search. The run adds the most information on the model.
- **Best predicted**: the settings with the best desirability for the current environment (see [optimisation.md](optimisation.md)).

**Add as planned run** adds the run, with point type `sequential` or `best`.
