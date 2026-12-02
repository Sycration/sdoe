# Models

This page describes how a model is specified and selected for a response, how coding and transforms work, and how a fitted model is written out as an equation. The Analysis page holds all model controls. Setting up factors and entering data are covered in [setup-and-data.md](setup-and-data.md), design generation in [designs.md](designs.md), the ANOVA and coefficient tables, diagnostics and plots in [analysis.md](analysis.md), and the use of a model for optimisation in [optimisation.md](optimisation.md).

Each response has its own model: a list of terms and a response transform. The terms are fitted by least squares, and the intercept is estimated unless the model is a mixture model.

## Contents

- [Controls on the Analysis page](#controls-on-the-analysis-page)
- [The default model](#the-default-model)
- [Formula language](#formula-language)
- [Model presets](#model-presets)
- [Hierarchy](#hierarchy)
- [Coded and actual units](#coded-and-actual-units)
- [Response transforms](#response-transforms)
- [Response distributions (generalised linear models)](#response-distributions-generalised-linear-models)
- [Variance models](#variance-models)
- [Nonlinear models](#nonlinear-models)
- [Gaussian-process models](#gaussian-process-models)
- [Model selection](#model-selection)
- [Automatic model and transform search](#automatic-model-and-transform-search)
- [Comparing models](#comparing-models)
- [Model averaging](#model-averaging)
- [Equations](#equations)
- [Environmental factors in models](#environmental-factors-in-models)
- [Conditional factors in models](#conditional-factors-in-models)

## Controls on the Analysis page

The row at the top of the Analysis page holds the model controls.

| Control | Meaning |
|---|---|
| Response list | Selects the response. Every other control on the page applies to this response. |
| Formula field | Shows the model formula. The placeholder reads `Model formula, e.g. A + B + A*B + A^2`. Press Enter or click **Apply** to set the formula. |
| **Apply** | Parses the formula and replaces the terms of the model. The transform stays. |
| **Model** menu | Presets, selection and the automatic search (see below). |
| **Hierarchical** | When checked (default), **Apply** adds every missing lower-order term. See [Hierarchy](#hierarchy). |
| Distribution list | Sets the distribution of the response: `Normal` (default; least squares), `Binomial`, `Poisson`, `Negative binomial`, `Gamma`. See [Response distributions](#response-distributions-generalised-linear-models). |
| Link list | Binomial only: `Logit` (default), `Probit`, `Complementary log-log`. |
| Trials list | Binomial only: `1 trial per run` (responses from 0 to 1, such as pass/fail) or the response that holds the number of trials of each run (the response then counts the successes). |
| **Estimated dispersion** | Binomial and Poisson: estimates the dispersion from the data (quasi-likelihood). |
| **Firth** | Binomial with the logit link, and Poisson: Firth's bias-reducing correction. |
| **Random blocks** | Shown when the project has a block factor: treats the blocks as random (a variance component) instead of fixed effects. See [Random effects](#random-effects). |
| Transform list | Normal distribution only. Sets the response transform: `None`, `Ln`, `Log10`, `Square root`, `Inverse`. |

Items of the **Model** menu:

| Item | Effect |
|---|---|
| **Linear** | Replaces the terms with the linear preset. |
| **Two-factor interactions** | Replaces the terms with the two-factor interaction preset. |
| **Quadratic** | Replaces the terms with the quadratic preset. |
| **Cubic** | Replaces the terms with the cubic preset. |
| **Include environment × factor interactions** | Check box. When checked, the four presets above and the pool of **Find best model and transform** also contain environment × factor interactions. Default: unchecked. |
| **Stepwise selection (AICc)** | Stepwise term selection by AICc. |
| **Backward elimination (p > 0.10)** | Backward elimination by p-value with a threshold of 0.10. |
| **Find best model and transform** | Automatic search over transforms and terms, ranked by predicted R² (for other distributions: over terms, ranked by AICc). |
| **Compare models…** | Table of the current model and every candidate of the search, side by side; one of them can replace the current model. See [Comparing models](#comparing-models). |

Every change refits the model at once. The fit statistics, tables, equation and plots on the page show the new model. **Edit > Undo** reverts a model change.

In the coefficient and ANOVA tables, the row action **Remove term** deletes one term from the model. A term that is part of a higher-order term in the model (for example `A` when `A*B` is present) cannot be removed until the higher-order term is removed.

## The default model

A response without a stored model uses:

1. The model of the last applied design (see [designs.md](designs.md)), plus a main effect for every environmental and block factor.
2. If no design was applied: the largest of Quadratic, Two-factor interactions and Linear that leaves at least 4 more runs than terms. Linear applies regardless of the number of runs.

## Formula language

A formula is a sum of terms. The intercept is not written: it is part of every model that is not a mixture model.

| Syntax | Meaning | Example | Terms produced |
|---|---|---|---|
| `A + B` | Terms are joined with `+`. | `A + B + C` | `A`, `B`, `C` |
| `A*B` | Product (interaction). `:`, `×` and `·` are accepted in place of `*`. | `A*B` | `A*B` |
| `A*B*C` | Product of three or more factors. | `A*B*C` | `A*B*C` |
| `A^2` | Power of one factor. The exponent is a positive integer up to 10. `A²` and `A³` are accepted. | `A^2` | `A^2` |
| `A*A` | Same as `A^2`: powers of a shared factor add. | `A*A` | `A^2` |
| `(A+B)*C` | Distribution over a group. | `(A+B)*C` | `A*C`, `B*C` |
| `(A+B+C)^2` | All products of up to 2 distinct terms of the group. No squares. | `(A+B+C)^2` | `A`, `B`, `C`, `A*B`, `A*C`, `B*C` |
| `(A+B+C)^3` | All products of up to 3 distinct terms of the group. | `(A+B+C)^3` | the six above and `A*B*C` |
| `- B*C` | Removes the term from the formula, wherever the formula adds it. | `(A+B+C)^2 - B*C` | `A`, `B`, `C`, `A*B`, `A*C` |
| `1` | Intercept. Accepted and ignored. A formula cannot remove the intercept. | `1 + A` | `A` |
| `` `Feed rate` `` or `"Feed rate"` | Factor by quoted name. Required for names with spaces or operators. | `` `Print speed` + C `` | `C`, `D` (in the example below `Print speed` has the symbol `D`) |

Rules:

- A factor is found by symbol (exact, then ignoring case), then by name (exact, then ignoring case). `c + d` and `C + D` are equal.
- `A^2*B` is one term: the square of `A` multiplied by `B`.
- `(A+B)^2` is not the same as `A^2 + B^2`. The group power builds interactions. Write squares explicitly.
- A minus sign removes the terms that follow it up to the next `+` or `-`. The position does not matter: `A*B + C - A` and `- A + A*B + C` both leave `A*B` and `C`.
- Terms are listed by degree: main effects first, then two-factor terms, and so on.
- Parentheses nest at most 64 deep. A formula expands to at most 10000 terms.
- An empty formula and a formula whose terms all cancel are errors: a model must contain at least one term.

### Rules by factor type

| Factor type | Terms allowed |
|---|---|
| Continuous | Powers up to 10 and all products. |
| Discrete | Powers up to the number of levels minus 1. A factor with 4 levels supports `A^3`, not `A^4`. |
| Categorical | Main effect and products only. No powers. A categorical term adds one column per level except the last (see [Coded and actual units](#coded-and-actual-units)). |
| Mixture component | Linear blending terms and products (Scheffé terms). No powers. |

Examples on a project with the factors `A` Layer height (4 levels), `B` Material (categorical), `C` Nozzle temperature offset, `D` Print speed:

```
formula                    terms in the model
A*C                        A*C
(A+C+D)^2                  A + C + D + A*C + A*D + C*D
(A+C+D)^3                  A + C + D + A*C + A*D + C*D + A*C*D
(A + C)*D                  A*D + C*D
`Print speed` + C          C + D
B*C*D - B                  B*C*D
(A+B)^2 - A*B              A + B
A^3                        A^3
B^2                        error: B is categorical and has no powers
A^4                        error: A has 4 levels, which supports powers up to 3
Q                          error: unknown factor 'Q'
```

A mixture model has no intercept. A model has no intercept when any term is a single mixture component (`A`, with `A` a component).

## Model presets

A preset replaces the terms of the model and keeps the transform. Designed factors are the controlled and noise factors that are not mixture components.

| Preset | Designed factors | Mixture components | Environmental and block factors |
|---|---|---|---|
| Linear | Main effects. | Linear blending terms. | Main effects. |
| Two-factor interactions | Main effects and all two-factor products. | Linear terms and all two-component products. | Main effects. |
| Quadratic | As two-factor interactions, plus the square of each factor that supports powers (continuous, and discrete with at least 3 levels). | As two-factor interactions. | Main effects. |
| Cubic | As quadratic, plus all three-factor products, cubes, and the products `A^2*B` of a square with another factor (where the factor supports the power). | Linear terms, products of two and of three components. | Main effects. |

Notes:

- Categorical factors have main effects and products, never powers.
- With mixture components and process factors, Two-factor interactions, Quadratic and Cubic contain the products of each process factor with every component except the last, for example `D + A*D + B*D` for components `A`, `B`, `C` and process factor `D`. The components sum to the mixture total, so `D` equals `A*D + B*D + C*D` in coded units: the preset terms give the same fitted surface as the three products, and `D` stays in the model as the lower-order term of `A*D` and `B*D`. Adding `C*D` as well makes one of the terms aliased.
- With **Include environment × factor interactions** checked, Two-factor interactions, Quadratic and Cubic also contain every product of an environmental factor with a designed factor. Quadratic and Cubic add the squares of environmental factors. See [Environmental factors in models](#environmental-factors-in-models).
- Block factors enter as main effects only.
- Where a conditional factor applies only for a single value of a parent factor, the preset leaves out the product of the two (see [Conditional factors in models](#conditional-factors-in-models)).

Example: response `Ester yield` of the esterification example. Factors `A` Temperature, `B` Reaction time and `C` Catalyst loading are controlled. Factor `D` Feedstock water is environmental.

```
preset                              environment interactions   formula
Linear                              either                     A + B + C + D
Two-factor interactions             unchecked                  A + B + C + D + A*B + A*C + B*C
Two-factor interactions             checked                    A + B + C + D + A*B + A*C + A*D + B*C + B*D + C*D
Quadratic                           unchecked                  A + B + C + D + A*B + A*C + B*C + A^2 + B^2 + C^2
Quadratic                           checked                    A + B + C + D + A*B + A*C + A*D + B*C + B*D + C*D + A^2 + B^2 + C^2 + D^2
Cubic                               unchecked                  A + B + C + D + A*B + A*C + B*C + A^2 + B^2 + C^2
                                                               + A*B*C + A*B^2 + A^2*B + A*C^2 + A^2*C + B*C^2 + B^2*C
                                                               + A^3 + B^3 + C^3
```

The cubic formula is one line in the application. A full cubic model has many terms. A fit with more coefficients than runs leaves some columns aliased (see [analysis.md](analysis.md)).

## Hierarchy

A model is hierarchical when every lower-order term that makes up a higher-order term is also in the model. `A*B` requires `A` and `B`. `A^2` requires `A`. `A^2*B` requires `A*B`, `A^2`, `A` and `B`.

| Where | Behaviour |
|---|---|
| **Hierarchical** check box | When checked, **Apply** adds the missing lower-order terms to the parsed formula. When unchecked, the formula is used as typed. The check box has no effect on presets, selection or the automatic search. |
| Presets | The presets are hierarchical. |
| Stepwise, backward elimination, automatic search | These methods keep the model hierarchical: a term is added together with its missing lower-order terms, and a term is not removed while a higher-order term in the model contains it. |
| **Remove term** | Refuses to remove a term that is part of a higher-order term in the model. |

Example. With the factors `A`, `B` and `C` of the previous section:

```
formula        Hierarchical   terms in the model
A*C            unchecked      A*C
A*C            checked        A + C + A*C
C^2*D          checked        C + D + C*D + C^2 + C^2*D
```

A model without the main effects of an interaction has coefficients that depend on the position of the origin of the coded scale. Use it only when a physical reason excludes the main effects.

## Coded and actual units

The program fits every model in coded units. The coefficient table on the Analysis page is in coded units. Equations can be written in either units (see [Equations](#equations)).

### How each factor type is coded

| Factor type | Coded value | Range of the coded value |
|---|---|---|
| Continuous | `(x - centre) / half-range`. Centre = (low + high) / 2. Half-range = (high - low) / 2. | Low is -1, high is +1, centre is 0. |
| Discrete | The same formula, with the lowest and highest level in place of low and high. | Lowest level -1, highest +1. Levels in between take fractional values. |
| Mixture component | Pseudo-component: `(x - low) / (total - sum of all lows)`. The total is the mixture total of the project. | 0 to 1. The coded values of all components add to 1. |
| Categorical | Effect (sum-to-zero) coding, one column per level except the last. | See below. |

Environmental, noise and block factors are coded by their type in the same way.

Example for a discrete factor `Layer height` with levels 0.1, 0.15, 0.2 and 0.3. Centre = 0.2, half-range = 0.1.

```
actual   0.1   0.15   0.2   0.3
coded    -1    -0.5    0     1
```

Example for a mixture: components `A`, `B`, `C` with lows 72, 2 and 1, and a mixture total of 85. The sum of the lows is 75, so the span is 10. `A` = 77 gives the coded value 0.5.

### Categorical contrasts

A categorical factor with `k` levels has `k - 1` columns. The column of level `j` is 1 for level `j`, -1 for the last level and 0 for every other level. The columns are labelled `symbol[level]`.

For `Material` with levels PLA, PETG and ABS:

```
level   B[PLA]   B[PETG]
PLA       1        0
PETG      0        1
ABS      -1       -1
```

The coefficient of `B[PLA]` is the difference between PLA and the average of the three levels. The last level has no coefficient of its own. Its effect is minus the sum of the others. In a product term such as `B*C` the columns of `B` multiply the coded values of `C`, so the term has `k - 1` columns too.

Example. Response `Tensile strength` with the model `A + B + C + B*C` (the fused deposition example), coded units:

```
Tensile strength = 44.3523 - 3.52632 * A + 7.41143 * B[PLA] + 0.758736 * B[PETG] + 4.17846 * C + 0.824123 * B[PLA] * C - 0.0768396 * B[PETG] * C
```

For ABS the contrast of the main effect is -(7.41143 + 0.758736) = -8.17017.

### Coded to actual units

The program substitutes the coded value `(x - centre) / half-range` of each factor and expands the polynomial. The equation in actual units is equivalent to the coded one. The same model gives one equation per combination of categorical levels. The example above in actual units:

```
Material = PLA:
Tensile strength = 58.8164 - 35.2632 * [Layer height] + 0.333505 * [Nozzle temperature offset]

Material = PETG:
Tensile strength = 52.1637 - 35.2632 * [Layer height] + 0.273441 * [Nozzle temperature offset]

Material = ABS:
Tensile strength = 43.2348 - 35.2632 * [Layer height] + 0.228745 * [Nozzle temperature offset]
```

Check for ABS: the intercept in coded units is 44.3523 - 8.17017 = 36.18213. The term -3.52632 * A with A = (x - 0.2) / 0.1 becomes -35.2632 * x + 7.05264. The sum 36.18213 + 7.05264 is 43.2348.

## Response transforms

A transform is applied to the response before the model is fitted. The transform list of the Analysis page offers the following.

| Transform | Fitted quantity | Back-transform of a prediction | Valid response values |
|---|---|---|---|
| `None` | y | z | all |
| `Ln` | ln(y) | exp(z) | y > 0 |
| `Log10` | log10(y) | 10^z | y > 0 |
| `Square root` | sqrt(y) | z^2 (0 if z < 0) | y >= 0 |
| `Inverse` | 1/y | 1/z | y > 0 |
| `Power <λ>` | y^λ (ln(y) for λ = 0) | z^(1/λ) | y > 0; for λ > 0 also y = 0, and for an odd integer λ > 0 also y < 0 |

`Power <λ>` is a plain power, not the scaled Box-Cox form. The list offers `Power -0.5`, `Power 2`, `Power -2`, `Power 3` and `Power -3`: together with `None`, `Square root`, `Ln` and `Inverse`, these are all the powers that the Box-Cox plot recommends. Other powers can be set through the engine API (see [../API.md](../API.md)) or read from a project file. The list shows such a power as the current transform.

`Inverse` and negative powers apply to positive responses only: across 0, 1/y would put large positive and large negative values side by side. A run whose response value is outside the valid range of the transform is left out of the fit. The warning `N runs have values the transform cannot handle (e.g. ln of 0)` names the number of runs.

### Which transform to use

A transform is useful when the residuals grow with the fitted values (a funnel in the residual plot), when the response spans more than a factor of 10 between its smallest and largest value, or when the response is a rate or a time. The Box-Cox plot on the Diagnostics tab (see [analysis.md](analysis.md)) shows the effect of the transform power λ on the residual sum of squares.

How to read the plot for the choice of a transform:

- λ is the power of the transform. λ = 1 is `None`, λ = 0.5 is `Square root`, λ = 0 is `Ln` and λ = -1 is `Inverse`.
- The plot shows the best λ and a 95% confidence interval for λ.
- When the interval contains 1, the data give no reason for a transform.
- When 1 is outside the interval, the plot recommends the standard λ in the interval: the one closest to the best λ among 1, 0.5, 0, -0.5, -1, 2, -2, 3 and -3. `1` is preferred when it is in the interval.
- The Box-Cox profile is calculated for the current model terms and is available only when all response values are positive.

Example: response `Spindle power` of the face milling example. The note on the plot reads `Best λ = 0.15, 95% CI 0 to 0.3. Recommended: Ln.` The stored model uses `Ln`. For `Ester yield` in the esterification example the note reads `Best λ = 0.2, 95% CI -3 to 3. Recommended: None.` The interval is as wide as the search range. No transform is favoured.

## Response distributions (generalised linear models)

By default a response is modelled with the normal distribution and least squares. Pass/fail results, proportions of successes and counts of defects follow other distributions: their variance depends on the mean and their values are bounded. A generalised linear model (GLM) describes such a response with a distribution and a link function: the link of the mean is the linear model, `g(mean) = b0 + b1 A + …`. The formula language, coding, presets, hierarchy and term selection are the same as for the normal distribution.

| Distribution | Response | Variance | Links | Use for |
|---|---|---|---|---|
| Binomial | Proportion of successes from 0 to 1, or the number of successes with a trials response | mean (1 − mean) / trials | Logit (default), Probit, Complementary log-log | Pass/fail, germinated seeds out of those sown, defective parts out of a batch |
| Poisson | Count, 0 or more | mean | Log | Defects per part, events per period |
| Negative binomial | Count, 0 or more | mean + mean² / θ | Log | Counts that vary more than the Poisson allows |
| Gamma | Value above 0 | dispersion × mean² | Log | Times, strengths or concentrations whose spread grows with the mean |

- **Trials.** For the binomial, the trials list names the response that holds the number of trials of each run (for example `Seeds sown`); the response counts the successes (for example `Germinated`), and the model describes the proportion. Without a trials response each run is one trial, and the response must lie between 0 and 1.
- **Values the distribution cannot take** are left out with a warning: successes outside 0 to the trials, trials of 0 or less, negative counts, gamma values of 0 or less.
- **Estimated dispersion** (quasi-likelihood). The binomial and Poisson distributions fix the variance by the mean. When the data vary more (the Pearson chi-square well above its residual df; the Analysis page warns above 2 times), the option estimates a dispersion factor from the Pearson statistic: the estimates stay, the standard errors grow by its square root, and the tests use t and F. There is no likelihood, so AICc and BIC are blank. For counts, the negative binomial distribution is the alternative with a likelihood.
- **Firth correction.** With a binary response, a factor can separate the outcomes completely (every run at one level passes, every run at the other fails). The estimates then grow without bound and a warning appears. The Firth correction maximises the penalised likelihood l(β) + ½ log det(X'WX), which gives finite estimates; it also reduces the bias of small samples. For the binomial with the logit link and for the Poisson.
- **Transforms** apply to the normal distribution only; choosing another distribution sets the transform to None.

**Fitting.** Iteratively reweighted least squares, as R's `glm()`; the negative binomial shape θ by maximum likelihood, alternating with the fit, as `MASS::glm.nb()`. Columns that the runs cannot estimate are aliased as for least squares. Stepwise selection uses the AICc of the likelihood (θ of the negative binomial and the dispersion of the gamma count as parameters), backward elimination the likelihood ratio test (or F with an estimated dispersion), and the automatic search ranks candidates by AICc without transforms. The [Analysis page](analysis.md#generalised-linear-models) describes the results.

**Predictions.** The fitted value is the inverse link of the linear predictor: a probability for the binomial, a mean count or value otherwise. The 95% confidence interval of the mean is formed on the link scale (normal quantile, or t with an estimated dispersion) and mapped through the inverse link, so it stays within the range of the response. A GLM has no prediction interval for a single new run. The profiler, contour and surface plots, the optimiser and **Next run** use the mean on the response scale.

**Equations** give the link-scale form and the solved form, for example `logit(Germinated) = …` and `Germinated = 1/(1 + exp(-(…)))`; code syntaxes (Python, C, Excel) give the solved form.

**Example.** The project `bio-germination-binomial-data.sdoe` counts germinated seeds out of 40 to 60 seeds per tray. With the distribution Binomial, the trials `Seeds sown` and the model `A + B + C + B*C + A^2`, in coded units:

```
logit(Germinated) = 0.730836 + 0.369797 * A + 0.626317 * B + 0.323047 * C + 0.270779 * B * C - 1.08801 * A^2
Germinated = 1/(1 + exp(-(0.730836 + 0.369797 * A + 0.626317 * B + 0.323047 * C + 0.270779 * B * C - 1.08801 * A^2)))
```

At the centre point the germination probability is 0.675 (95% CI 0.627 to 0.720). The project `mfg-solder-defects-counts-data.sdoe` holds defect counts: with the Poisson distribution the Analysis page warns of overdispersion (Pearson chi-square 2.70 times its residual df), and the stored model uses the negative binomial.

### Predictions and statistics under a transform

- The coefficients, standard errors, ANOVA, mean, C.V., R², adjusted R², predicted R², PRESS, AICc and BIC are on the transformed scale.
- A prediction is back-transformed: the predicted value is the inverse transform of the fitted value. No bias correction is applied. For `Ln` the back-transformed prediction is the median, not the mean, of the response.
- The 95% confidence and prediction intervals are calculated on the transformed scale. The program back-transforms the end points. For `Inverse` and negative powers, the responses are positive and y grows without bound as z falls to 0, so a value z ≤ 0 lies beyond every response: its back-transform is ∞. An interval that contains 0 on the transformed scale therefore has no upper end: z in [a, b] with a ≤ 0 < b gives [1/b, ∞) for `Inverse`. The same holds for a prediction, a goal probability and a simulated run.
- The Predicted vs actual plot and the model search table use the original scale.
- With a transform, the statistics block shows both **Predicted R²** (transformed scale) and **Predicted R² (original scale)**. The second is the value that ranks the candidates of the model search. Example: `Ester yield` with `Inverse` and the model `A + B + C + A*B + A^2 + B^2` gives 0.7297 on the transformed scale and 0.7281 on the original scale.

Example. The model `A + B` for `Ester yield` under each transform, in coded units, as plain text:

```
Ln            ln(Ester yield) = 4.49386 + 0.0228191 * A + 0.0202725 * B
              Ester yield = exp(4.49386 + 0.0228191 * A + 0.0202725 * B)
Log10         log10(Ester yield) = 1.95166 + 0.00991021 * A + 0.00880425 * B
              Ester yield = 10^(1.95166 + 0.00991021 * A + 0.00880425 * B)
Square root   sqrt(Ester yield) = 9.45988 + 0.107286 * A + 0.0956103 * B
              Ester yield = (9.45988 + 0.107286 * A + 0.0956103 * B)^2
Power 0.5     Ester yield^0.5 = 9.45988 + 0.107286 * A + 0.0956103 * B
              Ester yield = (9.45988 + 0.107286 * A + 0.0956103 * B)^(1/0.5)
```

The prediction at the centre of the design is 89.4663 for `Ln` with a 95% prediction interval of 85.547 to 93.565.

## Variance models

A normal model assumes that every run varies by the same amount around its mean. Often the spread depends on the settings: tablets vary more in weight at a high press speed, a coating is more uneven at a low viscosity. A variance model describes this: the log of the variance of a run is a linear model of the factors,

```
y = x'β + e,   e normal with variance σ²(x),   log σ²(x) = γ0 + γ1 A + …
```

(a double generalised linear model). Robust design aims at settings with a small σ²(x) and a mean on target; the variance model gives both from one experiment, with tests and intervals, where the Taguchi signal-to-noise ratios ([analysis.md](analysis.md#robustness-tab-signal-to-noise)) give a statistic per group of runs.

Enter the terms in the **Variance model (log σ²)** field of the Analysis page, next to the transform, and press Enter. The formula language is that of the mean model; the intercept is always included, and an empty field (or `1`) is a constant variance, the ordinary model. With **Hierarchical** checked, lower-order terms are added as for the mean model. Restrictions:

- Normal responses only (with any transform: the variance model then describes the transformed response). Choosing another distribution clears the variance model.
- No block or whole-plot factors in the variance model, and no random effects (whole plots, random blocks) in the same model.

Fitting, as in Smyth's `statmod::remlscore` (R):

- The mean coefficients are weighted least squares estimates with the weight 1 / σ²(x) of each run.
- The variance coefficients are restricted maximum likelihood (REML) estimates, which allow for the mean coefficients estimated from the same data: Fisher scoring on the REML score with its exact information, damped by Levenberg's method, then undamped steps to the zero of the score.
- Standard errors: (X'WX)^-1 for the mean coefficients, the inverse of the REML information for the variance coefficients. Tests and intervals use the normal distribution (z): the variances count as known.

Replicated runs make the variance model much better determined, but it also works from the residuals of unreplicated runs, as long as the mean model is adequate: a missing mean term inflates the residuals where it matters and shows up as a spurious variance effect. Fit the mean model first, then add the variance terms, and check the residual plots. About 6 to 10 runs per variance coefficient give usable estimates; a variance effect needs a larger experiment than a mean effect of the same importance.

The Analysis page then shows the [variance model results](analysis.md#variance-models), the profiler adds the predicted standard deviation of single runs, and predictions, prediction intervals, the [probability of meeting the goals](optimisation.md#probability-of-meeting-the-goals) and the simulation use the variance of each point. The optimiser can [maximise the probability](optimisation.md#search-criterion) that a run meets every goal, which weighs the mean against the spread.

## Nonlinear models

A nonlinear model is a formula that the user writes, with parameters that enter it nonlinearly: a rise to a plateau `c + a * (1 - exp(-k * Time))`, an enzyme rate `Vmax * S / (Km + S)`, an Arrhenius rate `A * exp(-E / (8.314 * (T + 273.15)))`. Such models often follow from the science of the process, need fewer parameters than a polynomial, and their parameters have a meaning (a maximum rate, a time constant).

**Model**, **Nonlinear model…** on the Analysis page opens the dialog:

| Control | Meaning |
|---|---|
| Formula | The model. Factors by symbol or name, in actual units (names with spaces in double quotes: `"Fin height"`); every other name is a parameter. Operators `+ - * / ^` and parentheses; functions `exp`, `ln` (or `log`), `log10`, `sqrt`, `abs`, `sin`, `cos`, `tan`, `atan`, `tanh`; the constant `pi`. Categorical factors cannot enter. |
| Start | Starting value of each parameter (default 1). The fit can only find the optimum near a sensible start: use rough values from the data or the science (a plateau near the largest response, a time constant near the time of half the rise). |
| Lower bound, Upper bound | Optional limits, for example 0 for a rate constant. |

**OK** stores the model for the response, in place of its terms; the formula field of the page then edits the nonlinear formula. **Model** with a preset, or a linear formula, returns to a linear model. The model is saved with the project.

**Method.** Least squares by the Levenberg-Marquardt method, with the steps kept inside the bounds (a parameter at a bound whose gradient points outward is held for that step). The derivatives with respect to the parameters are exact (forward-mode automatic differentiation of the formula). For p parameters and n runs:

| Quantity | Formula |
|---|---|
| Residual SD s | √(SSE / (n − p)) |
| Standard errors | √diag(s² (J'J)⁻¹), J the derivatives of the model at the runs |
| t, p | estimate / SE, t distribution with n − p df |
| 95% CI | estimate ± t(0.975, n − p) SE (Wald) |
| Profile interval | the values of the parameter where the residual sum of squares, with that parameter held and the others refitted, reaches SSE (1 + t² / (n − p)) |
| R², adjusted R² | 1 − SSE / SST and 1 − (SSE / (n − p)) / (SST / (n − 1)) |
| Predicted R², PRESS | from n refits, each without one run |
| AICc, BIC | from the normal log-likelihood with p + 1 parameters |

The profile interval follows the shape of the sum of squares and is more accurate than the Wald interval when the model is strongly nonlinear in a parameter: it can be asymmetric, and it shows — when the data do not limit the parameter on one side within its bounds. The estimates, standard errors and profile intervals agree with R's `nls()` (and `nls(algorithm = "port")` with bounds).

**Warnings about poorly determined parameters.** Runs that cover only part of the curve (for example substrate concentrations far below K of a Michaelis–Menten model, where the data show only a straight line of slope V/K) leave parameters that trade off against each other. The fit then warns when:

- a standard error exceeds its estimate;
- two estimates have a correlation above 0.99 in absolute value (named in the warning);
- J'J is singular: the model has redundant parameters (such as `a * b * A`, where one coefficient would do), or the runs cannot separate them; no standard errors or profile intervals are given;
- a profile interval has an open end (—): the profile search stops at the parameter bounds, at 10⁴ (|estimate| + SE) from the estimate, or where the refit with the parameter held does not converge;
- a parameter is at a bound.

With any of the first three, the warnings point to runs over a wider factor range placed where the parameters act: the design method [Optimal (nonlinear model)](designs.md#optimal-nonlinear-model), with the factor range wide enough to reach them (for Michaelis–Menten, beyond K).

The parameter table replaces the coefficient table, and the page has no analysis of variance. Predictions have a confidence interval from the delta method (gᵀ Cov g, g the derivatives at the point) and a prediction interval that adds s². The profiler, contour and surface plots, the optimiser, the simulation and **Next run** use the fitted model; the Pareto chart, half-normal plot, Box-Cox plot and the equation in coded units apply to linear models only. The **Equation** shows the formula and the estimates. Validation and test runs are scored as for linear models.

**Example.** `bio-enzyme-kinetics-nonlinear-data.sdoe`: initial rate against substrate concentration (0 to 50 mM), 8 runs of a locally optimal design (see [designs.md](designs.md#optimal-nonlinear-model)), model `Vmax * Substrate / (Km + Substrate)` with both parameters at least 0:

```
Parameter | Estimate | Std. error | t      | 95% CI low | 95% CI high | Profile low | Profile high
Vmax      | 12.937   | 0.1509     | 85.736 | 12.5678    | 13.3062     | 12.5731     | 13.3121
Km        | 6.75356  | 0.29       | 23.289 | 6.04399    | 7.46314     | 6.07913     | 7.50242
```

The profile interval of Km lies slightly to the right of the Wald interval: the sum of squares rises more slowly for large Km than for small.

## Gaussian-process models

A Gaussian-process (kriging) model predicts the response at new settings from the runs nearby, without an assumed form: it suits computer experiments (deterministic simulations) and smooth responses measured on space-filling designs. The prediction passes through the runs unless the model has a nugget. Without a nugget, runs at identical settings (replicates) make the correlation matrix singular: the fit stops with an error that asks for the nugget. Runs very close together (for example 10⁻⁴ apart in coded units) with slightly different responses pull the ranges down to explain the difference as a rough process; a nugget treats it as noise instead.

**Model**, **Gaussian process** on the Analysis page, then **Gaussian correlation** or **Matérn 5/2 correlation**, stores the model; **Estimate a nugget (noise)** adds a noise variance (for measured, not simulated, responses). The factors of the model are those of its current terms (for example `A + B + C`); categorical factors cannot enter.

**Model.** y(x) = μ + Z(x), with Z a Gaussian process of variance σ² and correlation Π_k r(h_k; θ_k) over the coded factors (h_k the difference of factor k between two settings), as `DiceKriging::km()` with a constant trend:

| Correlation | r(h; θ) |
|---|---|
| Gaussian | exp(−h² / (2θ²)) |
| Matérn 5/2 | (1 + √5 \|h\|/θ + 5h²/(3θ²)) exp(−√5 \|h\|/θ) |

The Gaussian correlation gives very smooth predictions; Matérn 5/2 allows more local variation and is often more robust. A large range θ_k means the response changes smoothly along factor k; a small one, that it changes quickly. With a nugget, the runs have an independent error of variance τ², and α = σ² / (σ² + τ²) is estimated.

**Method.** Maximum likelihood with μ and σ² concentrated out: the program minimises n ln σ̂² + ln det R over the ranges θ_k (from 0.001 to 2 times the span of factor k in the runs, coded units) and α (0.01 to 1 − 10⁻⁸, with 1 − α on a log scale so that small nuggets are resolved), by BFGS with exact gradients from 12 starting points (the centre and Halton points), with a nugget 8 more (small and large nuggets). The prediction at x is the universal-kriging mean μ̂ + r(x)ᵀR⁻¹(y − μ̂1) with the standard deviation σ̂ √(1 − rᵀR⁻¹r + (1 − 1ᵀR⁻¹r)² / 1ᵀR⁻¹1) (without the nugget); the 95% confidence interval uses the normal quantile, and the prediction interval adds τ². The likelihood, predictions and leave-one-out values agree with DiceKriging (whose standard deviation includes τ²).

| Output | Content |
|---|---|
| Statistics | Runs, correlation, mean μ̂, process SD σ̂, nugget SD τ̂, log-likelihood, predicted R² and RMSE from the leave-one-out predictions, AICc and BIC. |
| Parameters | The mean, the variances and the range of each factor with its bounds. A range at a bound is grey, with a warning: at the upper bound the response is close to a low-order polynomial along that factor; at the lower bound the runs are not correlated along it. |
| Diagnostics | Predicted vs actual and the residual plots show the leave-one-out predictions (closed form with the trend re-estimated), standardised by their standard deviations: an interpolating model would otherwise show zero residuals. |

The profiler, contour and 3D surface plots, the optimiser and the simulation use the predictor. The Effects tab, Box-Cox and Cook's distance apply to linear models only, and there is no closed-form equation.

**Example.** `field-heat-sink-gp-data.sdoe`: peak temperature of a simulated heat sink against fin height, fin spacing and air velocity on a uniform design of 24 runs, Matérn 5/2 correlation:

```
Mean 104.509, Process SD 42.987, Log-likelihood -70.512
Predicted R² 0.9697, RMSE (leave-one-out) 2.2926
Range A (coded) 3.8333 (at its upper bound), Range B 2.2132, Range C 2.8469
```

The range of fin height is at its upper bound: the temperature falls smoothly with fin height. The contour plot of fin height and spacing shows the lowest temperatures at tall fins with a spacing of about 4 mm.

## Random effects

A factor with the role **Whole plot** ([setup](setup-and-data.md#roles)) groups the runs of a [split-plot design](designs.md#split-plot-optimal). It is not a model term: formulas that contain it are rejected, and the presets leave it out. Instead, every model of the project includes a random intercept for each whole plot, and the Analysis page fits a [mixed model](analysis.md#mixed-models-whole-plots-and-random-blocks).

Block factors are fixed model terms by default (a separate effect for each block). With **Random blocks** checked for a response, the block terms leave its model and the blocks enter as a random intercept instead. Random blocks suit blocks that are a sample of many possible blocks (days, batches of raw material) when there are enough of them (5 or more) to estimate their variance; fixed blocks suit few blocks, or blocks whose effects are of interest.

Model selection with random effects holds the variance ratios of the starting model and compares the fixed terms by AICc on the generalised least-squares fit.

## Model selection

Selection removes terms that do not improve the model, or adds terms that do. Two methods are available from the **Model** menu. Both work within the terms of the current formula. To search a larger set of terms, apply a larger preset first (for example **Quadratic**) and then run the selection. Both keep the model hierarchical, keep every block factor main effect and keep the linear terms of mixture components. A selection that removes every term is an error.

The program writes a log of the steps under the tables on the Analysis page. The log disappears when a formula is applied.

### Stepwise selection (AICc)

Stepwise selection starts from the main effects (linear terms) that are in the current formula. Each step evaluates every term that can be added or removed:

- An absent term is added together with those of its lower-order terms that are absent. The log then reads, for example, `Add A^2*B with A, B, A*B, A^2`. A term can therefore enter after its main effect was removed.
- A present term can be removed when no higher-order term in the model contains it.

The step that lowers AICc the most is taken. The selection stops when no step lowers AICc. A step must lower AICc by more than 1e-9, and the number of steps is limited to 500. Terms that were added can be removed later and removed terms can be added again.

The log shows the AICc of the start model and the AICc after each step.

Example: response `Surface roughness Ra` of the face milling example, after **Model > Quadratic** (15 terms, factor `E` Flank wear is environmental):

```
Start (criterion -135.99)
Add A^2 (-145.66)
Remove C (-149.52)
```

The model after selection is `A + B + D + E + A^2`. The statistics block reports R² 0.9083, adjusted R² 0.8884, predicted R² 0.8288 and AICc -149.52.

#### AICc

AICc is Akaike's information criterion with a correction for small samples:

```
AICc = n * ln(SSE / n) + 2k + 2k(k + 1) / (n - k - 1)
```

`n` is the number of runs, `SSE` the residual sum of squares and `k` the number of estimated coefficients plus 1 (for the error variance). The criterion is infinite when `n - k - 1` is not positive.

- Lower is better.
- The first term measures the fit, the others penalise the number of coefficients. The correction is large when `k` is close to `n`.
- The absolute value has no meaning. Compare AICc values only for the same response, the same runs and the same transform.
- An SSE below 1e-24 times the sum of squares of the response is treated as rounding noise of a perfect fit. Such fits tie, and the penalty term determines the order.

BIC, shown in the statistics block, uses the penalty `k * ln(n)` in place of the AICc penalty and favours smaller models.

### Backward elimination (p > 0.10)

Backward elimination starts from every term of the current formula. Each step performs a partial F-test for each term that can be removed (terms that are not part of a higher-order term in the model). The term with the largest p-value is removed when its p-value is above the threshold. The elimination stops when every remaining term has a p-value at or below the threshold.

| Option | Meaning | Default |
|---|---|---|
| Threshold (alpha) | A term is removed when its p-value is above this value. | 0.10 |

The **Backward elimination (p > 0.10)** menu item uses the threshold 0.10. The engine accepts other thresholds (see [../API.md](../API.md)).

The log shows each removed term with its p-value. If the model has no residual degrees of freedom, p-values do not exist. The program then removes the term whose removal increases the residual sum of squares the least, until a residual remains. The log shows an empty value in the parentheses of those steps.

Example, same response and starting point as above:

```
Remove B*D (0.96795)
Remove B^2 (0.52642)
Remove B*C (0.43743)
Remove D^2 (0.40605)
Remove C^2 (0.3562)
Remove A*D (0.13073)
Remove C*D (0.12723)
```

The model after elimination is `A + B + C + D + E + A*B + A*C + A^2`. The statistics block reports R² 0.9337, adjusted R² 0.9072, predicted R² 0.8079 and AICc -146.05. The same data give a smaller model with stepwise selection (5 terms, AICc -149.52) than with backward elimination (8 terms, AICc -146.05).

### Choosing between the methods

| Method | Criterion | Tends to give |
|---|---|---|
| Stepwise (AICc) | Information criterion. Adds and removes terms. | Smaller models that predict well. |
| Backward elimination | p-value of a partial F-test. Removes terms only. | Models with terms that are significant at the chosen level. |

Neither method replaces a check of the diagnostics. A model chosen from many candidate terms fits the data better than it will fit new runs. The predicted R² (see below) is the measure to watch.

### Predicted R² and PRESS

PRESS (prediction error sum of squares) measures how well the model predicts a run that it was not fitted to:

```
PRESS = sum over runs of ( e_i / (1 - h_i) )^2
Predicted R² = 1 - PRESS / SS_total
```

`e_i` is the residual of run `i` and `h_i` its leverage. The ratio `e_i / (1 - h_i)` is the error of the prediction for run `i` when the model is refitted without run `i`. `SS_total` is the total sum of squares about the mean of the response.

- Predicted R² is at most 1 and can be negative. A negative value means that the model predicts new runs worse than the mean of the response does.
- Adjusted R² counts the terms. Predicted R² tests the model against single runs.
- A gap of more than 0.2 between adjusted and predicted R² produces a warning on the Analysis page. The usual causes are too many terms, a single influential run, or a response that requires a transform.
- Predicted R² is not defined (shown empty) when a run has leverage 1.

## Automatic model and transform search

**Model > Find best model and transform** searches transforms and terms and sets the best candidate as the model of the response, with its transform. The previous model and transform are replaced. **Edit > Undo** restores them.

The search:

1. Chooses the candidate transforms from the response values: `None` always, and `Ln`, `Square root` and `Inverse` when every value is above 0. When the smallest value is exactly 0, only `None` and `Square root`. `Log10` and `Power` are not searched.
2. Chooses the pool of terms: the Quadratic preset, or the Cubic preset when the number of runs is at least twice the number of cubic terms plus 4. With **Include environment × factor interactions** checked, the pool also contains the environment × factor interactions of the preset.
3. For each transform, runs stepwise AICc selection from the linear terms over the pool, and backward elimination by p-value (α = 0.10) from the linear terms. Every model on the stepwise path is a candidate, as well as the backward result. The current model is not used. In small designs the AICc minimum alone often drops real effects, because the small-sample correction of AICc grows quickly as the number of terms approaches the number of runs.
4. Fits each candidate and calculates its predicted R² on the original scale. Candidates other than the AICc minimum need at least max(3, runs / 4) residual degrees of freedom; nearly saturated models are left out because their PRESS is unreliable.
5. Keeps the best candidate of each transform and sorts these by predicted R² on the original scale, highest first. The first candidate is set as the model.

The predicted R² on the original scale is calculated from the leave-one-out predictions of the PRESS calculation. Each leave-one-out prediction is back-transformed to the original scale. The ranking value is `1 - PRESS_original / SS_total_original`, where `PRESS_original` sums the squared differences between the measured responses and the back-transformed leave-one-out predictions. This allows models under different transforms to be compared on the scale in which the response is measured. A candidate with an undefined value is placed last.

### The model search table

The table appears under the equation on the Analysis page with the title **Model search**. The first row, the chosen candidate, is highlighted.

| Column | Meaning |
|---|---|
| Transform | The response transform of the candidate. |
| Terms | The number of terms in the model, without the intercept. |
| Predicted R² (original scale) | The ranking value. Higher is better. |
| Adjusted R² | Adjusted R² on the transformed scale. |
| AICc | AICc on the transformed scale. |

The rows are sorted by `Predicted R² (original scale)`. Adjusted R² and AICc are calculated on the transformed response, so values in different rows are not comparable. The AICc of a model under `Inverse` can be hundreds of units below that of the model under `None` without the first model being better.

Example, response `Spindle power` of the face milling example, with **Include environment × factor interactions** checked (factor `E` Flank wear is environmental):

```
Transform     Terms   Predicted R² (original scale)   Adjusted R²   AICc
Square root    10     0.9834                          0.9896        -182.72
None           11     0.9765                          0.9922        -135.96
Ln              8     0.9575                          0.9846        -139.94
Inverse         6     -4.6418                         0.8762         -72.26
```

The program sets `A + B + C + D + E + A*C + A*D + C*D + C^2 + D^2` with `Square root`. The predicted R² under `Inverse` is negative: the back-transformed leave-one-out predictions are worse than the mean, while adjusted R² on the transformed scale is 0.88.

Example, response `Surface roughness Ra`, same project and setting:

```
Transform     Terms   Predicted R² (original scale)   Adjusted R²   AICc
Square root     9     0.9564                          0.9748        -208.46
Ln              8     0.9469                          0.9672        -151.25
None            9     0.9447                          0.9717        -176.62
Inverse         6     0.8881                          0.9101         -97.95
```

The first three candidates are close. The difference of 0.002 between `Ln` and `None` is small. Check the plots of the leading candidates (see [analysis.md](analysis.md)) before accepting a transform.

The search ranks a fixed set of candidates. The result depends on the pool of terms and on the greedy path of the selection. Run **Stepwise selection (AICc)** or edit the formula afterwards to adjust the chosen model.

## Comparing models

**Model > Compare models…** opens a table of candidate models for the selected response: the current model and every candidate of the automatic search (all models on the stepwise paths and the backward results, of every transform, not only the best of each). It changes nothing until **Use model** is pressed.

| Column | Meaning |
|---|---|
| `#` | Rank by the criterion of **Rank by**. |
| Transform | Response transform. |
| Terms | Number of terms without the intercept. |
| Adjusted R², Predicted R² | As in the statistics grid; predicted R² on the original scale (it is not defined for GLMs and mixed models, and when a run has leverage 1: `—`). |
| AICc, BIC | On the scale of the model. Comparable only between models with the same transform and distribution. |
| RMSE (5-fold) | Cross-validated RMSE on the original scale ([analysis.md](analysis.md#validation-statistics)). Comparable between all candidates. |
| Validation RMSE | RMSE of the runs with the status Validation. Only with validation runs. |
| Model | The formula. |

The current model is in bold. **Rank by** chooses the order: **Automatic** (the default) ranks by validation RMSE when there are validation runs, otherwise by 5-fold RMSE; the others rank by the column of that name (smaller RMSE, AICc, BIC first; larger R² first). Undefined values come last. Ranking by validation RMSE needs validation runs.

Select a row and press **Use model** to make it the model of the response, with its transform. **Edit > Undo** restores the previous model.

Example, `bio-bread-ccd-data.sdoe`, Loaf volume:

```
#  Transform    Terms  Adjusted R²  Predicted R²  AICc     BIC      RMSE (5-fold)  Model
1  None         8      0.9306       0.8003        165.00   146.94   52.494         A + B + C + D + E + A*B + A^2 + C^2
2  Square root  8      0.9280       0.7822        -4.94    -23.00   54.662         A + B + C + D + E + A*B + A^2 + C^2
3  None         7      0.8926       0.7761        165.62   154.12   60.828         A + B + C + D + E + A^2 + C^2
4  Square root  7      0.8904       0.7690        -4.64    -16.14   62.016         A + B + C + D + E + A^2 + C^2
```

The current model (row 1) also has the smallest cross-validated error. The AICc of the Square root models is not comparable with that of the untransformed ones; the 5-fold RMSE is.

Cross-validated errors favour models that predict well, but with the few runs of a designed experiment the differences between the first rows are often within their noise. Prefer the simpler model when the errors are close, and check the residual plots of the chosen one.

## Model averaging

When several models fit about equally well, a prediction from one of them understates the uncertainty of the choice. The **Model average** check box of the [profiler](analysis.md#profiler-tab) replaces the model by an average:

- The models are the current model and the candidates of the automatic search (with environment × factor interactions in the pool) that have the current transform and distribution, so that their predictions are on one scale.
- Each model gets the Akaike weight w_i = exp(-Δ_i / 2) / Σ exp(-Δ_j / 2), with Δ_i the AICc of model i minus the smallest AICc. Models with Δ above about 10 get a negligible weight.
- The prediction is Σ w_i ŷ_i on the scale of the models (transformed, or the link scale of a GLM), back-transformed.
- The intervals are Burnham and Anderson's unconditional intervals: half-width Σ w_i sqrt(h_i² + z² (ŷ_i - ŷ)²), with h_i the half-width of the interval of model i (t-based) and z the normal quantile. They include the spread of the models' predictions, so they are at least as wide as the weighted intervals of the single models.

Example, `bio-bread-ccd-data.sdoe`, Loaf volume at the centre: the current model predicts 2127.77 (95% CI 2091.3 to 2164.2). The average of 5 models with weights 0.537 (current model), 0.393 (without A*B), 0.067, 0.002 and 0.000 predicts 2126.51 (95% CI 2084.1 to 2168.9, 95% PI 2038.9 to 2214.1).

The average applies to the profiler of the Analysis page. The optimiser, the equation and the other plots use the current model.

## Equations

The **Equation** section of the Analysis page shows the fitted model as an equation. It has three controls.

| Control | Options | Default |
|---|---|---|
| Units list | `Actual units`, `Coded units` | `Actual units` |
| Syntax list | `Plain text`, `LaTeX`, `Excel`, `Python`, `C / C++ / Rust` | `Plain text` |
| **Copy** | Copies the equation text to the clipboard. | |

Rules for all syntaxes:

- Coefficients have 6 significant digits.
- Aliased terms (not estimable with the runs available) are left out.
- In actual units, a coefficient smaller than 1e-13 times the largest coefficient in its equation is dropped.
- With a transform, `Plain text` and `LaTeX` give two lines: the equation on the transformed scale and the equation solved for the response. `Excel`, `Python` and `C / C++ / Rust` give the solved equation only.
- Where the model has categorical factors, the actual-unit output has one equation per combination of levels, each labelled with the levels. At most 64 equations are written. A larger number gives the message `Too many categorical level combinations for actual-unit equations; use coded units.`
- Coded units give one equation. The categorical columns appear as `B[PLA]`.

### Variable names

| Syntax | Coded units | Actual units | Response |
|---|---|---|---|
| Plain text | Factor symbol (`A`). Mixture components use pseudo-component values. Categorical columns as `B[PLA]`. | Factor name. A name with characters other than letters, digits and `_` is written in brackets: `[Reaction time]`. | Response name. |
| LaTeX | Symbol. Categorical columns as `B_{[\text{PLA}]}`. | `\text{Factor name}`. | `\text{Response name}`. |
| Excel | Symbol. | Factor name with other characters replaced by `_`: `Reaction_time`. | Not used. |
| Python, C | Symbol. | Factor name as in Excel. | Name as in Excel: `Ester_yield`. |

### Operators by syntax

| Item | Plain text | LaTeX | Excel | Python | C / C++ / Rust |
|---|---|---|---|---|---|
| Multiplication | ` * ` | ` \cdot ` | `*` | `*` | `*` |
| Power | `A^2` | `A^{2}` | `A^2` | `A**2` | `A*A` |
| Start of line | `Name =` | `Name =` | `=` | `Name =` | `Name =` |
| End of line | none | none | none | none | `;` |
| Square root back-transform | `(z)^2` | `\left(z\right)^{2}` | `(z)^2` | `(z)**2` | `(z)*(z)` |
| Ln back-transform | `exp(z)` | `e^{z}` | `EXP(z)` | `math.exp(z)` | `exp(z)` |
| Log10 back-transform | `10^(z)` | `10^{z}` | `10^(z)` | `10**(z)` | `pow(10.0, z)` |
| Inverse back-transform | `1/(z)` | `\frac{1}{z}` | `1/(z)` | `1/(z)` | `1/(z)` |

The `Python` output uses `math.exp` for `Ln` and then starts with the line `import math`. In `Python`, `C / C++ / Rust` and `LaTeX`, the line that names the categorical levels of an equation is a comment (`#`, `//`, `%`). The `C / C++ / Rust` output uses `exp` and `pow` of the C maths library. The `Excel` output is a formula that starts with `=`. The variable names in the formula must be defined as names in the workbook or replaced by cell references.

### Examples

All examples use `Ester yield` from the esterification example with the formula `A + B + A*B + A^2`. In this example `A` is Temperature (80 to 100 °C, centre 90, half-range 10) and `B` is Reaction time (2 to 6 h, centre 4, half-range 2).

#### Coded units

Plain text:

```
Ester yield = 90.3444 + 2.03066 * A + 1.79156 * B - 0.604321 * A * B - 1.23601 * A^2
```

LaTeX:

```
\text{Ester yield} = 90.3444 + 2.03066 \cdot A + 1.79156 \cdot B - 0.604321 \cdot A \cdot B - 1.23601 \cdot A^{2}
```

Excel:

```
=90.3444 + 2.03066*A + 1.79156*B - 0.604321*A*B - 1.23601*A^2
```

Python:

```
Ester_yield = 90.3444 + 2.03066*A + 1.79156*B - 0.604321*A*B - 1.23601*A**2
```

C / C++ / Rust:

```
Ester_yield = 90.3444 + 2.03066*A + 1.79156*B - 0.604321*A*B - 1.23601*A*A;
```

#### Actual units

Plain text:

```
Ester yield = -42.5091 + 2.54874 * Temperature + 3.61523 * [Reaction time] - 0.030216 * Temperature * [Reaction time] - 0.0123601 * Temperature^2
```

LaTeX:

```
\text{Ester yield} = -42.5091 + 2.54874 \cdot \text{Temperature} + 3.61523 \cdot \text{Reaction time} - 0.030216 \cdot \text{Temperature} \cdot \text{Reaction time} - 0.0123601 \cdot \text{Temperature}^{2}
```

Excel:

```
=-42.5091 + 2.54874*Temperature + 3.61523*Reaction_time - 0.030216*Temperature*Reaction_time - 0.0123601*Temperature^2
```

Python:

```
Ester_yield = -42.5091 + 2.54874*Temperature + 3.61523*Reaction_time - 0.030216*Temperature*Reaction_time - 0.0123601*Temperature**2
```

C / C++ / Rust:

```
Ester_yield = -42.5091 + 2.54874*Temperature + 3.61523*Reaction_time - 0.030216*Temperature*Reaction_time - 0.0123601*Temperature*Temperature;
```

Check of the actual-unit coefficient of `Temperature^2`: -1.23601 / 10^2 = -0.0123601.

#### With a transform

The model `A + B + C + A*B + A^2 + B^2` of the same response under `Inverse`, plain text, coded units:

```
1/Ester yield = 0.0111014 - 0.000275474 * A - 0.000210799 * B - 0.000189018 * C + 0.000110125 * A * B + 0.000148131 * A^2 - 4.26629e-5 * B^2
Ester yield = 1/(0.0111014 - 0.000275474 * A - 0.000210799 * B - 0.000189018 * C + 0.000110125 * A * B + 0.000148131 * A^2 - 4.26629e-5 * B^2)
```

In `LaTeX`, a coefficient written in exponent form appears as `4.26629 \times 10^{-5}`.

#### Mixture model

For the tablet formulation example (mixture components `A`, `B`, `C` with a total of 85, factor `D` Compression force), response `Hardness`, formula `A + B + C + A*B + D`. The coded equation has no intercept:

```
Hardness = 81.4191 * A + 144.548 * B + 63.9751 * C + 26.2526 * D + 58.7985 * A * B
```

`A`, `B` and `C` are pseudo-component values between 0 and 1. In actual units the equation has an intercept, because the components add to a constant total:

```
Hardness = -598.111 + 6.96594 * [Microcrystalline cellulose] - 27.8802 * [Povidone K30] + 6.39751 * [Croscarmellose sodium] + 4.37544 * [Compression force] + 0.587985 * [Microcrystalline cellulose] * [Povidone K30]
```

## Environmental factors in models

An environmental factor is measured at every run and cannot be set. In a model it acts as a covariate: it removes the variation that it causes from the residual and shows whether the best settings of the controlled factors depend on it. Setting the role of a factor is described in [setup-and-data.md](setup-and-data.md). The use of environmental values in optimisation is described in [optimisation.md](optimisation.md).

What the program does with an environmental factor in the model:

- The factor is coded by its type like any other factor (see [Coded and actual units](#coded-and-actual-units)).
- Presets and the default model contain its main effect.
- A run without a value for an environmental factor in the model is left out of the fit. The warning `N runs lack values for model factors and are left out (enter the measured environmental values)` names the number of runs.
- Products of an environmental factor with designed factors, and squares of the environmental factor, are in the model only when the formula contains them or when a preset is applied with **Include environment × factor interactions** checked.
- The check box applies to the presets and to the automatic search. Stepwise and backward selection search the terms of the current formula, so the interactions must be in the formula first.
- Selection can remove the main effect of an environmental factor when its removal lowers the criterion.

When the interactions of the environmental factors with the designed main effects are jointly significant (partial F-test, p < 0.05), the Analysis page shows a warning of the form `Environment × factor interactions are significant (p = ...): the best settings depend on ...`.

Example: response `Electricity` of the heat pump example, with the transform set to `None`. Factors `A` Supply temperature, `B` Fan speed and `C` Preheat start are controlled. Factors `D` Outdoor temperature and `E` Solar irradiation are environmental.

```
Quadratic, unchecked:  A + B + C + D + E + A*B + A*C + B*C + A^2 + B^2 + C^2
                       R² 0.9801   adjusted R² 0.9645   predicted R² 0.9325   AICc 165.12
                       Warning: Environment × factor interactions are significant (p = 0.0097): ...

Quadratic, checked:    A + B + C + D + E + A*B + A*C + A*D + A*E + B*C + B*D + B*E + C*D + C*E
                       + A^2 + B^2 + C^2 + D^2 + E^2
                       R² 0.9976   adjusted R² 0.9900   predicted R² 0.9077   AICc 326.95
                       Warning: A has VIF 32.7 ...
```

The checked model has 19 terms for 26 runs, and its AICc is higher. Stepwise selection (AICc) on it gives:

```
Start (criterion 136.86)
Add A*D (129.61)
Add B^2 (127.05)
Add D^2 (123.51)
Remove E (120.9)
```

The result is `A + B + C + D + A*D + B^2 + D^2`: the controlled factor `A` interacts with the outdoor temperature `D`. The solar irradiation `E` leaves the model. The AICc falls from 165.12 for the quadratic model without interactions to 120.90.

A categorical environmental factor, such as a lot, has one coefficient per level except the last. A factor with many levels uses many degrees of freedom and, in products, many columns. Check the predicted R² after adding it.

## Conditional factors in models

A conditional factor applies only when a parent factor meets a condition (see [setup-and-data.md](setup-and-data.md)). In a formula it is written like any other factor. The model matrix handles it as follows:

- Every column that contains the factor is 0 where the factor does not apply: the coded centre for a numeric factor, no contrast for a categorical factor. The effects of the factor are estimated from the runs where it applies.
- A run where the factor does not apply has no value for it.
- Presets leave out the product of a conditional factor with a parent (or an ancestor) that takes a single value wherever the factor applies. The column would repeat the main effect of the conditional factor. More generally, when the factor applies only where a discrete or categorical parent takes s values, presets leave out the products with that parent to a power of s or more (a polynomial of degree s on s points repeats lower powers): for `F` with condition `N <= 2` and the discrete levels 1, 2, 3, 4 of `N`, the cubic preset has `N*F` but not `N^2*F`.
- When the factor applies on several, but not all, levels of a categorical parent (or ancestor), the product of the factor with that parent has one column fewer than the levels where the factor applies, instead of one column fewer than all levels. Only those levels matter in the product, and together with the main effect of the factor they allow that many separate slopes. The columns are those of the allowed levels except the last one in the level list, so the model has no aliased columns and fits the same values as the full coding would. This holds when the term without the parent (for example the main effect of the factor) is in the model, as presets and the hierarchy option ensure.

  Example: `Flow` applies when `Gas != Air`, with `Gas` levels Air, N2 and Ar. Of the term `Gas*Flow`, only the column `Gas[N2]*Flow` remains (Air is not allowed, and Ar is the last allowed level). Where Flow applies, the slope of Flow is the coefficient of `Flow` plus or minus the coefficient of `Gas[N2]*Flow` for N2 and Ar. In the [R script](setup-and-data.md#r-script), the matrix variable `Gas_Flow` holds the kept columns of `Gas` for this term. Power for such a term uses pairs of allowed levels (see [designs](designs.md#power-table)).
- Equations in actual units have one equation per region, labelled with the condition.
- The coded equation begins with a note that terms with the factor are 0 where the factor does not apply. The note is a comment in `Python` (`#`), `C / C++ / Rust` (`//`) and `LaTeX` (`%`) output, plain text in `Plain text` output, and left out of `Excel` output.

Example: a project with the continuous factor `T` Temperature (-20 to 20) and the categorical factor `D` Defrosting (Air, Water) with the condition `T < 0`. The response is `Texture`. The preset **Two-factor interactions** gives `T + D + T*D`. Coded units:

```
Terms with D are 0 where the factor does not apply.
Texture = 10.2037 + 3.44524 * T - 0.637185 * D[Air] + 0.155484 * T * D[Air]
```

Actual units:

```
Temperature >= 0:
Texture = 10.2037 + 0.172262 * Temperature

Defrosting = Air, Temperature < 0:
Texture = 9.56654 + 0.180036 * Temperature

Defrosting = Water, Temperature < 0:
Texture = 10.8409 + 0.164488 * Temperature
```

For `T >= 0` the equation has no defrosting term. For `T < 0` there is one equation per level of `D`.
