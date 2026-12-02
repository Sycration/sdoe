# Analysis page

On the Analysis page, the program fits a model to one response and displays the fit, the statistics for assessing it, diagnostic plots and prediction plots. With **All responses**, it analyses the responses together instead (see [Several responses](#several-responses)). This document explains every number and plot on the page.

Related documents:

- Model formula syntax, presets, transforms, stepwise selection and the model search: [models.md](models.md).
- Desirability and numerical optimisation of the fitted models: [optimisation.md](optimisation.md).
- Factors, responses, roles, coding and run entry: [setup-and-data.md](setup-and-data.md).
- Design types and their properties: [designs.md](designs.md).
- Developers: [../API.md](../API.md).

## Contents

1. [Page layout](#page-layout)
2. [Worked example](#worked-example)
3. [Fit statistics](#fit-statistics)
4. [ANOVA table](#anova-table)
   - [Generalised linear models](#generalised-linear-models)
   - [Mixed models: whole plots and random blocks](#mixed-models-whole-plots-and-random-blocks)
5. [Coefficient table](#coefficient-table)
6. [Warnings and highlighting](#warnings-and-highlighting)
7. [Canonical analysis](#canonical-analysis)
8. [Equation](#equation)
9. [Diagnostics tab](#diagnostics-tab)
10. [Box-Cox plot](#box-cox-plot)
11. [Effects tab: screening](#effects-tab-screening)
12. [Profiler tab](#profiler-tab)
13. [Surface tab](#surface-tab)
14. [Interaction tab](#interaction-tab)
15. [Data tab](#data-tab)
16. [Robustness tab: signal-to-noise](#robustness-tab-signal-to-noise)
17. [Environment x factor interaction note](#environment-x-factor-interaction-note)
18. [Several responses](#several-responses)
19. [Quick reference of thresholds](#quick-reference-of-thresholds)

## Page layout

The top row selects the response (or **All responses**, the last entry when the project has two or more responses), shows the model formula and holds the model controls (**Apply**, **Model**, **Hierarchical**, and the response transform box). These are described in [models.md](models.md). Everything below the top row refers to the response and model selected there.

The left pane, from top to bottom:

1. Warnings, each prefixed with a warning sign.
2. Fit statistics (a grid of name and value pairs).
3. The canonical analysis lines, when the model has quadratic terms.
4. **Coefficients (coded units)**: the coefficient table.
5. **Analysis of variance**: the ANOVA table.
6. **Equation**: the fitted equation in actual or coded units.
7. Model search output, when a search or stepwise selection was run.

The right pane has seven tabs: **Diagnostics**, **Effects**, **Profiler**, **Surface**, **Interaction**, **Data** and **Robustness**.

Every table has a context menu (right click). **Copy table** copies the table as tab-separated text. In the coefficient and ANOVA tables, **Remove term** removes the term of the clicked row from the model.

Every plot shows a tooltip with the run number and the coordinates of the data point nearest to the pointer.

### Data used in the fit

The fit uses the runs that satisfy all of the following:

- The run is not excluded.
- The run has a finite value for the response.
- The run has a value for every factor in the model (a measured environmental factor must be entered).
- The response can be transformed (for example, `Ln` is defined only for positive values).

Each skipped group of runs produces a warning that gives the count.

### Coding

The coefficient table and the canonical analysis are in coded units.

| Factor kind | Coding |
|---|---|
| Continuous, discrete | Low end of the range is -1, high end is +1, the centre is 0. |
| Categorical | Sum-to-zero (effect) coding: a factor with k levels has k-1 columns, labelled `C[X]` for level X. The last level is implied. |
| Mixture component | Pseudo-component coding from 0 to 1. A model with a linear mixture term has no intercept. See [models.md](models.md). |

Coded units make coefficients of different factors comparable and make the variance inflation factors and the effect sizes independent of the factor units. The **Equation** section converts the model to actual units.

## Worked example

The example project `reactor` (from the example menu in the application) has five factors and two responses.

| Symbol | Factor | Role | Range |
|---|---|---|---|
| A | Temperature | Controlled | 150 to 200 °C |
| B | Time | Controlled | 10 to 30 min |
| C | Catalyst | Controlled | X, Y |
| D | Stirring | Controlled | 200, 400, 600 rpm |
| E | Humidity | Environmental | 30 to 70 %RH |

The response `Yield` (%) has 26 runs. The stored model is a quadratic with environment interactions, reduced by stepwise AICc selection:

```
A + B + C + D + E + A*B + A*E + D*E + A^2 + B^2 + D^2
```

Fit statistics:

```
Runs used         26
Std. deviation    0.57218
Mean              79.685
C.V. %            0.72
R²                0.9939
Adjusted R²       0.9891
Predicted R²      0.9711
Adeq. precision   50.619
PRESS             21.681
AICc              11.21
BIC               -2.77
```

ANOVA table:

```
Source             Sum of squares  df  Mean square  F        p
Model              746.397         11  67.8543      207.255  < 0.0001
A                  215.605         1   215.605      658.546  < 0.0001
B                  162.16          1   162.16       495.306  < 0.0001
C                  73.5977         1   73.5977      224.798  < 0.0001
D                  15.2261         1   15.2261      46.507   < 0.0001
E                  53.7428         1   53.7428      164.153  < 0.0001
A*B                52.6965         1   52.6965      160.957  < 0.0001
A*E                8.09833         1   8.09833      24.736   0.0002
D*E                1.84435         1   1.84435      5.633    0.0325
A^2                44.8967         1   44.8967      137.133  < 0.0001
B^2                22.6601         1   22.6601      69.213   < 0.0001
D^2                3.09557         1   3.09557      9.455    0.0082
Residual           4.58352         14  0.327395
Total (corrected)  750.981         25
```

Coefficient table (coded units):

```
Term       Coefficient  Std. error  t         p         95% CI low  95% CI high  VIF
Intercept  86.6651      0.4919      176.177   < 0.0001  85.61       87.72
A          3.67615      0.1433      25.662    < 0.0001  3.3689      3.9834       1.32
B          2.82465      0.1269      22.255    < 0.0001  2.5524      3.0969       1.03
C[X]       1.88688      0.1258      14.993    < 0.0001  1.617       2.1568       1.25
D          1.02274      0.15        6.820     < 0.0001  0.70108     1.3444       1.44
E          -3.35409     0.2618      -12.812   < 0.0001  -3.9156     -2.7926      1.37
A*B        1.82689      0.144       12.687    < 0.0001  1.518       2.1357       1.08
A*E        -1.6256      0.3269      -4.973    0.0002    -2.3266     -0.92457     1.92
D*E        0.716564     0.3019      2.373     0.0325    0.069044    1.3641       1.71
A^2        -3.73274     0.3188      -11.710   < 0.0001  -4.4164     -3.0491      1.23
B^2        -2.89284     0.3477      -8.319    < 0.0001  -3.6386     -2.1471      1.49
D^2        -0.957348    0.3113      -3.075    0.0082    -1.6251     -0.28959     1.20
```

Canonical analysis lines:

```
Stationary point (maximum, inside the factor ranges): Temperature = 191.58, Time = 26.976, Stirring = 600
Predicted response there: 91.029
Eigenvalues: -0.9573, -2.307, -4.318
```

Reading the output:

- R² and adjusted R² are close to 1 and predicted R² is within 0.03 of adjusted R². The model explains the data and predicts left-out runs well.
- Adequate precision is far above 4. The fitted values span many standard deviations of noise.
- All p-values are below 0.05, so every term has bold emphasis. D*E (p = 0.0325) is the weakest.
- All VIF values are below 2. The estimates are nearly independent.
- The humidity terms E, A*E and D*E are significant. The optimum temperature depends on the humidity measured on the day.
- All three eigenvalues are negative, so the stationary point is a maximum.

### Removing the environment interactions

If the same response is fitted with `A + B + C + D + E + A*B + A^2 + B^2 + D^2`, the output changes:

```
Std. deviation    1.0133
R²                0.9781
Adjusted R²       0.9658
Predicted R²      0.9384
Adeq. precision   31.863
AICc              28.92

Warning: Environment × factor interactions are significant (p = 0.0004): the best settings
depend on Humidity. Add them with Model ▸ Include environment × factor interactions, then
choose a preset or run stepwise selection.

Stationary point (maximum, outside the factor ranges): Temperature = 197.61, Time = 32.306, Stirring = 600
```

The residual standard deviation almost doubles (0.57 to 1.01), AICc rises from 11.2 to 28.9, and the stationary point moves outside the Time range. The warning is explained in [Environment x factor interaction note](#environment-x-factor-interaction-note).

## Fit statistics

The statistics grid at the top of the left pane. With a response transform, every statistic in this grid (including R², predicted R², PRESS, Mean and C.V. %) refers to the transformed response, except the last row, **Predicted R² (original scale)**, which appears only with a transform. Predictions in the Profiler tab and in the Equation section are returned to the original scale.

Notation: n is the number of runs used, p is the number of estimated coefficients (the rank of the model matrix, aliased columns excluded), y is the response, ŷ the fitted value, e = y - ŷ the residual, h the leverage of a run (the diagonal of the hat matrix).

SSE = sum(e²), SST = sum((y - mean(y))²), residual df = n - p, MSE = SSE / (n - p).

| Statistic | Definition | How to read it | Pitfalls |
|---|---|---|---|
| Runs used | n | Compare with the number of runs in the table. Differences are explained by warnings. | A run with a missing value is absent from the fit. |
| Std. deviation | s = sqrt(MSE), the residual standard deviation (RMSE). | Typical size of the unexplained variation in the response units. Compare with the response tolerance or the size of the effects. | Requires residual df > 0. Inflated by an inadequate model as well as by noise. |
| Mean | mean(y) | Centre of the data. | Not a size reference after a Ln or Inverse transform. |
| C.V. % | 100 · s / abs(mean(y)) | Noise as a percentage of the mean. Values below 10 % are typical of a well-controlled process. | Misleading when the mean is near 0, when the response has an arbitrary origin (temperature in °C), or with a transform (the mean of ln y can be near 0). |
| R² | 1 - SSE / SST | Fraction of the variation in the response explained by the model. | Never decreases when a term is added. A value near 1 with few residual df is not evidence of a good model. Blank when SST = 0. |
| Adjusted R² | 1 - (SSE / (n - p)) / (SST / (n - 1)) | R² corrected for the number of terms. Decreases when a term does not reduce MSE. | Can be below 0. Blank without residual df. |
| Predicted R² | 1 - PRESS / SST | Estimates the explained fraction for new runs. A value close to adjusted R² (within 0.2) indicates the model is not over-fitted. | A much lower value than adjusted R² indicates too many terms, an influential run, or a missing transform. Can be negative. |
| Adeq. precision | (max(ŷ) - min(ŷ)) / sqrt(p · MSE / n) | Signal-to-noise ratio of the fitted surface over the runs. A value above 4 indicates the model can be used to navigate the design space. | Computed on the fitted values at the runs, so it depends on how the runs spread. |
| PRESS | sum((e / (1 - h))²) | Sum of squared leave-one-out prediction errors. Lower is better. | Blank when a run has leverage 1 (the run alone determines a coefficient). |
| AICc | n · ln(SSE / n) + 2k + 2k(k + 1) / (n - k - 1), with k = p + 1 | Lower is better. Balances fit against the number of terms, with a small-sample correction. Differences below 2 are not meaningful, differences above 10 are decisive. | Valid only between models fitted to the same runs and the same transform. Blank when n - k - 1 <= 0. |
| BIC | n · ln(SSE / n) + k · ln(n) | Lower is better. Penalises terms more strongly than AIC for larger n. | Same restrictions as AICc. |
| Predicted R² (original scale) | 1 - PRESS_orig / SST_orig, where PRESS_orig sums the squared differences between each measured response and its back-transformed leave-one-out prediction. Shown only with a transform. | Predictive quality on the scale in which the response is measured. This is the value that ranks the candidates of the automatic model search (see [models.md](models.md)). Comparable between transforms. | Can be much lower than predicted R² on the transformed scale when back-transformed predictions are poor for a few runs. |

An SSE below 1e-24 times the sum of squares of the response is treated as rounding noise for AICc and BIC. Several perfect fits then tie, and the penalty term determines the order.

### Validation statistics

At the end of the grid, for every kind of model (normal, GLM, mixed), come the errors of predicting runs that a fit did not see, on the scale in which the response is measured (for a binomial response, the proportion):

| Statistic | Definition |
|---|---|
| RMSE (leave-one-out) | sqrt(mean((y_i - ŷ_(-i))²)), with ŷ_(-i) the prediction of run i by the model fitted without it. For a linear model this is the back-transformed leave-one-out prediction of PRESS; for a GLM each run is refitted. With random effects the row reads **RMSE (leave one *group* out)**: the runs of a whole plot (or block) are left out together, since a run whose whole plot stays in the fit would be predicted with the help of its whole plot, and the prediction is that of a new whole plot. |
| RMSE (5-fold) | The same with 5 folds: the runs (or whole plots) are dealt to 5 folds in a random order of a fixed seed, each fold is predicted by the model fitted to the other 4. With fewer than 5 runs or groups, each is a fold. |
| Validation runs, Validation RMSE, Validation R² | Number of runs with the status Validation that the model can predict, the RMSE of the predictions and 1 - SSE / SST about their mean. See [setup-and-data.md](setup-and-data.md#validation-and-test-runs). |
| Test runs, Test RMSE, Test R² | The same for runs with the status Test. |

RMSE is comparable between transforms and with the residual standard deviation (for a model without a transform): a cross-validated RMSE much larger than the residual standard deviation indicates over-fitting or an influential run. The cross-validated values are left out when there are fewer than 3 runs (or groups), when a run has leverage 1 (leave-one-out), or when the fit of some fold cannot estimate every coefficient of the full fit (a fold that removes all runs that a term needs): the prediction of that fold is then not defined. A validation or test R² can be negative: the predictions are then worse than the mean of the runs.

Example, `bio-bread-ccd-data.sdoe`, Loaf volume, model `A + B + C + D + E + A*B + A^2 + C^2`, 19 runs: Std. deviation 30.356, RMSE (leave-one-out) 50.133, RMSE (5-fold) 52.494. With **Validation split…** at 20 % validation and 10 % test runs, 13 runs remain for the fit: Validation runs 4, Validation RMSE 33.871, Validation R² 0.7461; Test runs 2, Test RMSE 79.509, Test R² -2.9511 (two runs are too few for an R²).

Typical thresholds:

| Statistic | Acceptable | Concern |
|---|---|---|
| Adjusted R² - predicted R² | below 0.2 | above 0.2 (the program warns) |
| Adeq. precision | above 4 | below 4 (the program warns) |
| C.V. % | depends on the process | no fixed limit |
| R² | depends on the noise level of the process | a high value does not replace the lack-of-fit and residual checks |

## ANOVA table

The table decomposes the variation of the (transformed) response. Columns:

| Column | Meaning |
|---|---|
| Source | Row name. |
| Sum of squares | Variation attributed to the row (SS). |
| df | Degrees of freedom of the row. |
| Mean square | SS / df (MS). |
| F | MS of the row divided by the residual MS, except for lack of fit. |
| p | Probability of an F at least this large if the row has no effect. |

### Rows

| Row | SS | df | F and p |
|---|---|---|---|
| Model | SST - SSE | p - 1 (rank minus one) | F = MS_model / MSE, with df (p - 1, n - p). Tests whether any term has an effect. |
| Each term (A, A*B, A^2, ...) | Partial SS: the increase in SSE if the term is removed and the model is refitted. | Number of columns of the term (1 for a numeric term, k-1 for a categorical factor with k levels). | F = MS_term / MSE, df (df_term, n - p). |
| Residual | SSE | n - p | No F or p. MS is MSE = s². |
| Lack of fit | SSE - SS_pure error | df_resid - df_pure error | F = MS_lack of fit / MS_pure error. |
| Pure error | Variation within groups of replicate runs. | n - (number of distinct design points) | No F or p. |
| Total (corrected) | SST | n - 1 | |

Notes:

- The term rows are marginal: each term is tested as if entered last, so the order of terms does not matter. Their sums of squares add up to the model sum of squares only for orthogonal designs.
- For a single-column term, the term F equals the square of the t statistic of the same coefficient in the coefficient table, and the two p-values are equal. In the example, A has t = 25.662 and F = 658.546 = 25.662².
- A term whose columns are all aliased shows df 0 and has no F or p.
- A model with a linear mixture group shows one **Linear mixture** row for the group of linear blending terms, tested against an intercept-only replacement. See [models.md](models.md).
- Without residual df (n = p) there is no Residual MS, so F and p are blank. The warning "No residual degrees of freedom" is shown. Use the half-normal plot instead (see [Effects tab](#effects-tab-screening)).

### Lack of fit and pure error

Lack of fit tests whether the residual variation is larger than the replicate variation. A significant result indicates that the model form is wrong (missing curvature or interactions) or that there are outliers.

How the program forms the test:

1. Runs with identical settings of every factor are grouped into design points. All factors count, including factors that are not in the model and measured environmental factors. Numeric settings are compared in coded units rounded to 1e-7. An inactive conditional factor counts as a fixed marker.
2. SS_pure error is the sum over groups of the squared deviations from the group mean. df_pure error = n - (number of groups).
3. df_lack of fit = df_resid - df_pure error and SS_lack of fit = SSE - SS_pure error.
4. F = (SS_lack of fit / df_lack of fit) / (SS_pure error / df_pure error), with p from the F distribution with (df_lack of fit, df_pure error).

The two rows appear only when df_pure error > 0 and df_lack of fit > 0. They are absent when:

- No design point is replicated (all runs are distinct). This is common when a measured environmental factor varies between runs, as in `reactor`.
- The model has as many terms as there are distinct design points, so df_lack of fit = 0.

How to read the result:

- p below 0.05 (the **Lack of fit** row is shown in the error colour): the model does not describe the mean response adequately. The program adds the warning "Significant lack of fit".
- p above 0.05: no evidence of lack of fit.

Example 1: `bio-bread-ccd-data.sdoe`, response `Loaf volume`, a face-centred central composite design with replicated centre points.

```
Source             Sum of squares  df  Mean square  F       p
Model              229901          8   28737.6      31.187  < 0.0001
Residual           9214.66         10  921.466
Lack of fit        7098            7   1014         1.437   0.4166
Pure error         2116.67         3   705.556
Total (corrected)  239116          18
```

Lack of fit is not significant (p = 0.42). The residual variation is of the same size as the replicate variation.

Example 2: `chem-suzuki-screening-data.sdoe`, response `Yield`, a screening fraction followed by extra runs, with a linear model in six factors plus the interactions A*B and A*E.

```
Source             Sum of squares  df  Mean square  F       p
Model              2604.9          7   372.128      88.796  < 0.0001
Residual           41.9084         10  4.19084
Lack of fit        41.7284         9   4.63649      25.758  0.1518
Pure error         0.18            1   0.18
Total (corrected)  2646.8          17
```

The lack of fit holds 99.6 % of the residual SS and its F is large (25.8), but p = 0.15 because the pure error has only 1 df. The pure error is small (0.18), so the test has little power: the result neither shows lack of fit nor demonstrates fit. More replicates would settle it.

Pitfalls:

- With few pure-error df (1 to 3) the test has little power. A non-significant result then does not demonstrate fit.
- A very small pure error makes the test significant for a deviation of no practical importance. Compare the lack-of-fit MS with the size of the effects.
- Replicates that are not independent (repeated measurements of one run) understate the pure error.
- A model that omits a factor treats runs that differ only in that factor as non-replicates, so they do not contribute to pure error.

## Generalised linear models

With a distribution other than normal ([models](models.md#response-distributions-generalised-linear-models)), the page shows the results of a generalised linear model. They differ from least squares as follows.

**Fit statistics.**

| Statistic | Meaning |
|---|---|
| Runs used | Runs in the fit. |
| Distribution | Distribution and link, with `Firth` or `quasi-likelihood` when set. |
| Mean | Mean of the response (of the proportions for the binomial). |
| Deviance | 2 × (log-likelihood of the saturated model − log-likelihood of the model), weighted by the trials for the binomial. The least-squares counterpart is the residual sum of squares. |
| Null deviance | Deviance of the model with the intercept only. |
| Theta | Negative binomial only: the shape θ (variance mean + mean² / θ). |
| Dispersion | 1 for the binomial, Poisson and negative binomial; for the gamma and with an estimated dispersion, the Pearson chi-square divided by the residual df. |
| Deviance R² | 1 − deviance / null deviance. |
| Adjusted deviance R² | 1 − (deviance / residual df) / (null deviance / (n − 1)). |
| Pearson chi-square | Sum of the squared Pearson residuals (y − mean) / sqrt(variance). Near the residual df when the distribution fits; far above it with overdispersion. |
| AICc, BIC | From the log-likelihood with all constants. The parameters are the coefficients, plus θ (negative binomial) or the dispersion (gamma). Blank with an estimated dispersion. |

Predicted R², PRESS, C.V. and adequate precision do not apply and are not shown.

**Analysis of deviance** (in place of the ANOVA table). Columns: Source, Deviance, df, Chi-square (or F), p.

- **Model**: the null deviance minus the deviance, with df = coefficients − 1.
- **Term rows**: partial tests. Each term is removed and the model refitted; the deviance rises by the value shown. With a fixed dispersion the rise is a likelihood-ratio chi-square statistic with the df of the term. With an estimated dispersion (gamma, quasi-likelihood), F = (rise / df) / (deviance / residual df), as R's `drop1(test = "F")`. The negative binomial holds θ at its estimate for these refits.
- **Residual**: the deviance and the residual df. **Null**: the null deviance with n − 1 df.
- There is no lack-of-fit test.

**Coefficient table.** The coefficients are on the link scale (for the logit link, log odds ratios per coded unit). The standard errors come from the information matrix, multiplied by the root of the dispersion. The column **z** (fixed dispersion: normal p-values and 95% intervals with the normal quantile 1.96) becomes **t** with an estimated dispersion (t with the residual df). The intervals are Wald intervals.

**Warnings** specific to GLMs: values the distribution cannot take; complete or quasi-complete separation (fitted probabilities numerically 0 or 1: use **Firth** or remove terms); a fit that did not converge; overdispersion (Pearson chi-square above 2 times the residual df).

**Diagnostics.** The residual plots use R's likelihood residuals (`rstudent.glm`), divided by the root of the dispersion when it is estimated, against the linear predictor or the run order; outliers are flagged at |residual| > 3.5. Cook's distance uses the Pearson residuals, (r / (1 − h))² h / (dispersion × p), with the leverage h of the weighted fit. Predicted vs actual compares the fitted means with the observed values (proportions for the binomial). The Box-Cox plot applies to the normal distribution only.

**Example.** `bio-germination-binomial-data.sdoe`, response `Germinated` (binomial, logit link, trials `Seeds sown`):

```
Deviance 9.55811   Null deviance 136.932   Deviance R² 0.9302   Pearson chi-square 9.40032   AICc 104.04

Source     Deviance   df   Chi-square   p
Model       127.374    5      127.374   < 0.0001
A           13.7967    1       13.797   0.0002
B           39.9315    1       39.932   < 0.0001
C           10.6434    1       10.643   0.0011
B*C         5.77364    1        5.774   0.0163
A^2         56.6172    1       56.617   < 0.0001
Residual    9.55811   12
Null        136.932   17
```

The Pearson chi-square (9.4) is close to its 12 residual df: no sign of overdispersion. The R script repeats these numbers with `glm()` ([R script](setup-and-data.md#r-script)).

## Mixed models: whole plots and random blocks

Runs of a [split-plot design](designs.md#split-plot-optimal) share the settings of the hard-to-change factors within each whole plot, so runs of the same whole plot are more alike than runs of different whole plots. The page then fits a linear mixed model: the fixed terms of the formula, plus a random intercept for each whole plot. The same applies to blocks when **Random blocks** is checked ([models](models.md#random-effects)): the blocks then count as a sample of possible blocks, with a variance, instead of one fixed effect per block.

The model is y = Xβ + Σ Z_k u_k + e, with u_k the effects of the groups of random factor k (whole plots, blocks), normal with variance σ_k², and e the run-to-run error with variance σ². The program fits it as follows:

- **Variances** by restricted maximum likelihood (REML), which allows for the coefficients estimated from the same data. A variance estimated as 0 (on the boundary) stays 0, and a warning says so.
- **Coefficients** by generalised least squares at the REML variances, with covariance σ² (X'Ṽ⁻¹X)⁻¹, Ṽ = I + Σ (σ_k² / σ²) Z_k Z_k'.
- **Degrees of freedom** by Satterthwaite's method for every coefficient, test and prediction. Terms of hard-to-change factors are estimated from the differences between whole plots and get few degrees of freedom; terms of the other factors come from differences within whole plots and get many. In a balanced design, the values are the classical split-plot df (whole plots minus whole-plot coefficients, and runs minus whole plots minus subplot coefficients). This is the method of R's lmerTest package, with exact instead of numeric derivatives of the REML criterion.
- **Predicted random effects** (best linear unbiased predictions) for each group.

A factor with the role Whole plot, or Block when blocks are random, groups the runs when it has at least two groups and fewer groups than runs; otherwise a warning says it is left out. The normal distribution is required (with another distribution the page shows an error), and transforms apply as usual.

**Fit statistics.**

| Statistic | Meaning |
|---|---|
| Runs used | Runs in the fit. |
| *Factor* groups | Number of groups of each random factor (whole plots, blocks). |
| *Factor* variance | REML estimate of σ_k². |
| Residual variance, Std. deviation | σ² and σ, the run-to-run variation within groups. |
| Mean | Mean of the response. |
| REML criterion | −2 times the restricted log-likelihood at the estimates (as R's lme4 reports it; nlme adds log det X'X). |
| AICc, BIC | From the likelihood at the REML variance ratios. The parameters are the coefficients, σ² and each variance that is not 0. Stepwise selection and **Find best model and transform** rank models by AICc. |

R², predicted R², PRESS, C.V. and adequate precision do not apply and are not shown.

**F tests** (in place of the ANOVA table). Columns: Source, Num df, Den df, F, p. Each term is tested on its coefficients given the other terms (Wald F test), with the Satterthwaite denominator df: one df per eigenvector of the covariance of the term's coefficients, combined as in lmerTest for terms with several df. **Model** tests every coefficient but the intercept. There are no sums of squares and no lack-of-fit test.

**Coefficient table.** A column **df** gives the Satterthwaite df of each coefficient; the p values and the 95% intervals use the t distribution with that df.

**Diagnostics.** The residuals are the conditional residuals (y minus the fixed part minus the predicted group effects) divided by σ, labelled *Scaled residual*. In place of Cook's distance, **Residuals by** *factor* plots them by group of the first random factor; in place of the Box-Cox plot, a normal plot of the predicted effects of its groups, with the line of slope 1 / σ_k. A group that falls far from the line is an unusual whole plot or block.

**Predictions.** The confidence interval of a predicted mean uses the Satterthwaite df of its variance; the prediction interval is for a new run in a new whole plot (and block), so its variance adds every variance component.

**Warnings** specific to mixed models: a random factor that does not group the runs; a variance estimated as 0; fewer than 5 groups (the variance and the tests that depend on it are poorly determined); Satterthwaite df that could not be computed.

**Example.** `mfg-coating-splitplot-data.sdoe`, response `Impact resistance`: 9 oven loads of 4 panels, oven temperature (A) and cure time (B) hard to change.

```
Oven load groups 9   Oven load variance 6.4375   Residual variance 3.9119   REML criterion 149.778   AICc 189.25

Source   Num df   Den df       F        p
Model         7     5.24   51.357   0.0002
A             1    3.977   28.297   0.0061
B             1    3.977    7.919   0.0484
C             1    24.17  207.330   < 0.0001
D             1    23.99   78.197   < 0.0001
C*D           1    24.14   23.478   < 0.0001
A^2           1    3.973    5.457   0.0802
B^2           1    3.973    6.143   0.0687
```

The oven temperature and cure time terms have about 4 denominator df (9 loads − 5 load-level coefficients), the film thickness and primer terms about 24. An ordinary least-squares fit would test A and B against the run-to-run variance with 28 df, and overstate their significance. The R script repeats these numbers with `nlme::lme()` ([R script](setup-and-data.md#r-script)).

## Variance models

With a [variance model](models.md#variance-models) the left pane changes:

- **Statistics**: Runs used, Mean, **Std. deviation (runs)** (the smallest and largest predicted standard deviation of the fitted runs), REML criterion (-2 log of the restricted likelihood), AICc and BIC (from the likelihood at the estimates, counting the coefficients of both models), and the validation statistics. R², predicted R², PRESS, C.V. and adequate precision do not apply and are not shown.
- **Wald tests of the mean** replace the ANOVA table: for the model and each term, the chi-square statistic b' C^-1 b of its coefficients b with covariance C, its df (number of coefficients) and p. There are no sums of squares and no lack-of-fit test.
- The **coefficient table** has z statistics and normal 95% intervals.
- Below it, **Variance model: log σ² = …** lists the coefficients of the variance model (on the log of the variance: a coefficient of 0.69 doubles the variance, multiplies the standard deviation by 1.41, per coded unit) with z, p and 95% intervals, and its Wald tests.

Diagnostics: the residual plots use residuals standardised by the variance of each run, e / sqrt(σ²_i (1 - h_i)), with h the leverage of the weighted fit. The Box-Cox plot is replaced by **Residual size vs predicted SD**: |e| · sqrt(π / 2) of each run against its predicted standard deviation. For normal errors |e| · sqrt(π / 2) has the mean σ, so the points scatter around the diagonal; points that rise more steeply than the diagonal indicate a variance model that is too flat.

The [profiler](#profiler-tab) adds a plot of the predicted **Run SD** along each factor of the variance model, with a 95% confidence band from the interval of log σ²; the heading gains the run SD at the current setting. The prediction interval of a setting uses its own variance: ŷ ± z · sqrt(SE_fit² + σ²(x)).

Example, `mfg-tablet-press-variance-data.sdoe`, Tablet weight, mean model `A + B + C + A*B`, variance model `A + B`:

```
Variance model: log σ² = A + B
Term       Coefficient  Std. error  z       p       95% CI low  95% CI high
Intercept  1.08701      0.2022      5.377   < 0.0001  0.69075   1.4833
A          0.948847     0.2541      3.734   0.0002    0.45082   1.4469
B          -0.657105    0.2547      -2.580  0.0099    -1.1563   -0.15787
```

The predicted standard deviation of a tablet ranges from 0.77 mg (slow turret, fast feed frame) to 3.84 mg (fast turret, slow feed frame) over the runs. The data were simulated with log σ² = 1.4 + 0.9 A - 0.7 B.

## Coefficient table

The table is titled **Coefficients (coded units)**. One row per model column; the intercept is first.

| Column | Definition |
|---|---|
| Term | Column label. Categorical columns appear as `C[X]`, products as `A*B`, squares as `A^2`. |
| Coefficient | Least-squares estimate b in coded units. |
| Std. error | SE = sqrt(MSE · v), v the diagonal element of (X'X)^-1 for the column. |
| t | b / SE. |
| p | Two-sided p-value of t with n - p df. Tests whether the coefficient is 0 with all other terms in the model. |
| 95% CI low, 95% CI high | b -/+ t(0.975, n - p) · SE. The level is fixed at 95 %. |
| VIF | Variance inflation factor (below). Blank for the intercept. |

### Reading coefficients

- Main effect of a numeric factor: with coded units from -1 to +1, the coefficient is half of the change in the response from the low to the high setting, with the other factors at 0. The change over the full range is twice the coefficient.
- Square term `A^2`: the curvature. The mean of the responses at the low and high ends of A differs from the response at the centre by the coefficient. A negative coefficient indicates a maximum in A, a positive coefficient a minimum.
- Interaction `A*B`: the effect of A (change from low to high) at B = +1 minus the effect of A at B = -1 equals four times the coefficient. The interaction plot shows it.
- Categorical `C[X]`: the deviation of level X from the average over the levels. For two levels X and Y, `C[X]` = 1.887 means X is 1.887 above the average and Y is 1.887 below, so X is higher than Y by 3.774.
- Intercept: the prediction at the centre of the design (all coded numeric factors 0, categorical factors at the average over the levels). It equals the mean of the data only for a balanced design with a linear model.

A significant coefficient does not imply a large effect. Compare the coefficient with the response spread, not only the p-value.

### Confidence interval

The interval contains the true coefficient with 95 % confidence under the model assumptions. An interval that includes 0 corresponds to p above 0.05. A wide interval indicates an imprecise estimate: few runs, large noise, or a high VIF.

### VIF

For a column j, VIF_j = 1 / (1 - R²_j), where R²_j is the R² of regressing column j on the other predictor columns. In the program it is computed from the centred columns (not centred without an intercept). The variance of the estimate is VIF_j times larger than with orthogonal columns.

| VIF | Reading |
|---|---|
| 1 | Orthogonal: the estimate is independent of the other terms. |
| 1 to 5 | Normal for designs with squares and interactions (the example has 1.03 to 1.92). |
| 5 to 10 | Noticeable correlation. Check the design or the model. |
| above 10 | The estimate is strongly correlated with others. The program adds a warning for each such column. |

Typical causes: a constrained region (mixtures, formulation constraints), a run set that does not support the model, a measured environmental factor correlated with a designed factor, and runs lost from a design. In `chem-wood-coating-mixture-data.sdoe` (response `Gloss 60°`, four mixture components in a constrained region), 17 of the 20 model columns have a VIF above 10, and the VIF of D is 2014. Removing a term or adding runs lowers VIF. Individual coefficients with a high VIF should not be interpreted separately.

### Aliased columns

When columns of the model matrix are linearly dependent (tolerance 1e-8), the later column is aliased. It shows **aliased** in the Coefficient column, blank statistics and muted emphasis, and a warning lists it. The cause is a design that cannot separate the effects (a fractional factorial, or too few runs). Remove the term or add runs.

## Warnings and highlighting

### Emphasis

Tables carry an emphasis for each row.

| Emphasis | Appearance | Where and trigger |
|---|---|---|
| strong | Bold text | ANOVA rows **Model** and **Total (corrected)**. |
| good | Bold text | Coefficient rows (not the intercept) with p < 0.05; ANOVA term rows with p < 0.05. |
| muted | Grey text | Coefficient rows (not the intercept) with p > 0.10; ANOVA term rows with p > 0.10; aliased coefficient rows. |
| bad | Error colour (red) | ANOVA row **Lack of fit** when p < 0.05. |
| none | Normal text | Everything else, including terms with 0.05 <= p <= 0.10, the intercept, Residual and Pure error. |

The emphasis is a visual aid at fixed thresholds. It does not replace a judgement of the effect size.

### Warnings

Warnings appear at the top of the left pane. The exact triggers:

| Warning | Trigger |
|---|---|
| N excluded runs are left out. | N runs have the status excluded. |
| N runs without a value for this response are left out. | Missing or non-finite response. |
| N runs lack values for model factors and are left out. | Missing factor value; the text adds "(enter the measured environmental values)" when the factor is environmental. |
| N runs have values the transform cannot handle. | For example Ln of 0 or a negative value. |
| Aliased (not estimable with these runs): ... | Aliased columns exist. |
| No residual degrees of freedom: ... | n - p is 0 or less. |
| Predicted R² is much lower than adjusted R²: ... | Adjusted R² - predicted R² > 0.2. |
| Significant lack of fit: ... | Lack-of-fit p < 0.05. |
| Adequate precision below 4: ... | Adequate precision < 4 and residual df > 0. |
| X has VIF v: its estimate is correlated with other terms. | VIF > 10 for a term column. |
| Possible outliers (\|externally studentized residual\| > 3.5) at run N. | Absolute externally studentised residual > 3.5. The run numbers are run orders. |
| Environment × factor interactions are significant ... | See [below](#environment-x-factor-interaction-note). |

**Fold-over suggestion.** When the runs used in the fit form a regular two-level fraction and significant effects are aliased, a line below the warnings names the aliases and the fold-over that separates them, with a button **Preview fold-over** that opens the Design page with that preview (see [Fold-over](designs.md#fold-over)). Significant effects are the main effects and two-factor interactions whose standardised effect exceeds the reference line of the [Pareto chart](#pareto-chart-of-standardised-effects) (t at α = 0.05, or Lenth's margin of error without residual df). Their aliases are the main effects and two-factor interactions they are confounded with. The program tries the fold-over on all factors and on each single factor, and suggests the one that separates the most aliases, then the one whose combined design has the highest resolution. For example, in a 2^(4-1) fraction with D = ABC and a significant A\*B effect, the line reads *Significant effects are aliased in this fraction (A\*B = C\*D). A fold-over on A separates them.* (with the name of factor A); the fold-over gives the full 2^4 factorial.

## Canonical analysis

For a model with squared terms, the canonical analysis lines appear under the statistics. They describe the stationary point of the fitted surface: the factor setting where the slope is 0.

Method. The program takes the numeric factors that have a square term in the model. It writes the quadratic part as

```
y = b0 + x'b + x'Bx
```

where x holds the coded values of these factors, b the linear coefficients, and B the symmetric matrix with the square coefficients on the diagonal and half of each interaction coefficient off the diagonal. Terms involving other factors are ignored, and those factors are held at their centre (categorical factors at the first level).

- Stationary point: x_s = -(1/2) B^-1 b, shown in actual units.
- Eigenvalues of B: the curvature along the principal axes of the surface, in coded units.

| Eigenvalues | Kind |
|---|---|
| All negative | maximum |
| All positive | minimum |
| Mixed signs | saddle point |

The first line states the kind and whether the point is inside (every coded coordinate between -1 and +1) or outside the factor ranges. The second line gives the predicted response at the stationary point (original scale, all other factors at their centre). The third line lists the eigenvalues.

How to read it:

- A maximum or minimum inside the ranges is a candidate optimum for a response with the matching goal.
- A point outside the ranges is an extrapolation. The model is not validated there. Use the Surface tab and the optimisation page ([optimisation.md](optimisation.md)) to find the best point inside the ranges.
- A saddle point is not an optimum. The response rises along some axes and falls along others, and the optimum lies on the boundary of the region.
- An eigenvalue near 0 compared with the others indicates a ridge: the response changes little along that axis, and the stationary point is poorly determined. If B is singular, the program prints "The quadratic part is singular: the surface has a ridge."
- Larger eigenvalue magnitude means sharper curvature.

Pitfalls: the analysis uses only the factors with a square term. A factor without a square term, or a measured environmental factor with an interaction, is held at the centre. For `reactor` the stationary point is computed with Humidity at 50 %RH and the catalyst at X, and it moves when the humidity changes.

## Equation

The **Equation** section prints the fitted model. Two selectors set **Actual units** or **Coded units**, and the text syntax (plain text, LaTeX, Excel, Python, C). **Copy** copies the text.

- Coded units: one equation with the coefficient table values. A note appears for conditional factors.
- Actual units: one equation per combination of categorical levels (at most 64) and per region of conditional factors.
- With a response transform, the plain and LaTeX output show the equation on the transformed scale and the solved form for the response itself.

## Diagnostics tab

The tab shows six plots. Residual plots use the **externally studentised residual** (also called deleted or RStudent residual) of each run. For run i, with internally studentised residual r_i = e_i / (s · sqrt(1 - h_i)):

```
t_i = r_i · sqrt((n - p - 1) / (n - p - r_i²))
```

This is the residual divided by an estimate of its standard deviation computed without run i. If the model is adequate, t_i follows a t distribution with n - p - 1 df, so most values lie between -2 and +2 and nearly all between -3 and +3. A value is blank when the residual df are too few (n - p <= 1).

The residuals, leverages and the other per-run statistics are not listed in a table. Leverage and DFFITS are not output. Leverage enters the studentised residuals, PRESS and Cook's distance.

If the response has a transform, all residual plots are on the transformed scale.

### Predicted vs actual

| Item | Content |
|---|---|
| x | Actual response of each run (original scale). |
| y | Fitted value (back-transformed to the original scale). |
| Line | The diagonal y = x. |
| Points **Validation**, **Test** | Runs with the status Validation or Test (other colours), at their predicted values. The fitted runs are then named **Fitted**. |

Points near the line indicate a good fit. Systematic curvature around the line indicates a missing term or a wrong transform. A point far from the line is a poorly fitted run. The plot restates R²: it does not show over-fitting.

### Normal plot of residuals

| Item | Content |
|---|---|
| x | Externally studentised residual. |
| y | Normal quantile of the rank of the residual, at (i - 0.375) / (m + 0.25) (Blom plotting position). |
| Line | The diagonal. |

Points on the line indicate normally distributed errors. Typical departures:

- S-shape: heavier or lighter tails than a normal distribution.
- A bend (one side stretched): skewed errors. Consider a transform (see the Box-Cox plot).
- One or two isolated end points: outliers.

With fewer than about 10 runs the plot has little diagnostic power.

### Residuals vs predicted

| Item | Content |
|---|---|
| x | Fitted value (transformed scale when a transform is active; the axis label then reads "Predicted (transformed)"). |
| y | Externally studentised residual. |
| Lines | Solid at 0, dashed at -3.5 and +3.5. |

A random band around 0 with a constant width indicates a good model. Patterns:

- Funnel (width grows with the fit): the variance depends on the level. Use a transform (Ln or square root, or the Box-Cox recommendation).
- Curve (U or arch): the model misses curvature or an interaction.
- Points beyond the dashed lines: possible outliers.

### Residuals vs run order

| Item | Content |
|---|---|
| x | Run order number. |
| y | Externally studentised residual. |
| Lines | Solid at 0, dashed at -3.5 and +3.5; a thin line joins the runs in order. |

A random scatter indicates that nothing changed over the experiment. A trend, a step, or runs of same-sign residuals indicate drift (tool wear, ambient changes, operator or batch change) that is not in the model. Consider including a measured environmental factor or blocking. This plot is the only check of independence.

### Cook's distance

| Item | Content |
|---|---|
| Bars | Cook's distance of each run (x is the run order). |
| Line | Dashed at 4 / n. |

For run i, with r_i internally studentised and p the number of coefficients:

```
D_i = r_i² · h_i / (p · (1 - h_i))
```

D_i measures how much all fitted values change if run i is left out. A bar above the dashed line (4 / n) marks an influential run. Check that run: confirm the measurement, and refit with the run excluded (see [setup-and-data.md](setup-and-data.md)) to see how the model changes. A run should not be removed only because it is influential.

In a design with few runs, every run has a high leverage, and D_i above 4 / n can occur for several runs.

### Outlier limits

The outlier warning and the dashed lines of the residual plots use the same limit: 3.5 on the absolute externally studentised residual. A point beyond a dashed line is named in the warning.

## Box-Cox plot

The sixth plot of the Diagnostics tab helps choose a power transform of the response. The transformed response is

```
y(λ) = (y^λ - 1) / (λ · g^(λ - 1))   for λ not 0
y(λ) = g · ln(y)                     for λ = 0
```

with g the geometric mean of y. The scaling by g makes the residual sums of squares comparable between values of λ.

The program refits the current model structure to y(λ) for λ from -3 to 3 in steps of 0.05 and plots ln(SSE) against λ.

| Element | Meaning |
|---|---|
| Curve **ln(SSE)** | Residual sum of squares of the model for each λ. The lowest point is the best λ. |
| Dashed horizontal line | The confidence threshold: min ln(SSE) + ln(1 + t² / df), with t the 97.5 % quantile of t with the residual df. |
| Dashed vertical lines **95% CI** | The smallest and largest λ whose curve value lies below the threshold. |
| Vertical line **Current** | The λ of the current transform: 1 for None, 0 for Ln and Log10, 0.5 for Square root, -1 for Inverse, the exponent for a Power transform. |
| Vertical line **Best** | λ at the minimum of the curve. |
| Note | "Best λ = x, 95% CI a to b. Recommended: T." |

Recommended transform. If λ = 1 is inside the interval, the recommendation is None (no transform is needed). Otherwise the program takes the standard λ values inside the interval (0.5, 0, -0.5, -1, 2, -2, 3, -3) and recommends the one closest to the best λ. Without a standard value inside the interval, it recommends the best λ as a power. Every standard recommendation is in the transform list of the Analysis page; a recommendation of another power can only be set through the engine API (see [../API.md](../API.md)).

| λ | Transform |
|---|---|
| 1 | None |
| 0.5 | Square root |
| 0 | Ln |
| -1 | Inverse |
| other | Power λ |

The transform is applied in the transform box in the top row (see [models.md](models.md)).

Example (`reactor`, Yield): "Best λ = 1.55, 95% CI -0.25 to 3. Recommended: None." The interval includes 1, so no transform is needed.

Example (`chem-suzuki-screening-data.sdoe`, Homocoupling impurity): "Best λ = -0.1, 95% CI -0.2 to 0.05. Recommended: Ln." The interval excludes 1 and includes 0, so the logarithm is the natural transform. The stored model of this response already uses a logarithm (Log10).

Pitfalls:

- All response values must be positive. Otherwise the plot is replaced by the message "Box-Cox requires all response values to be positive".
- Residual df are required.
- The curve depends on the model structure. With a wrong structure (lack of fit), the Box-Cox result is not reliable. Fix the model first.
- A wide interval (common with few runs) means the data do not determine λ. Prefer λ = 1, or the simplest transform inside the interval.
- A best λ at -3 or +3 indicates that the data do not locate a minimum within the grid.
- Transforms change the meaning of R², PRESS, AICc and C.V. %. They cannot be compared between transforms.
- The interval is the range between the smallest and largest grid value below the threshold. A curve with two separate minima would still give one range.

## Effects tab: screening

The tab shows two plots for ranking the effects in the model. They are used mainly for screening designs, where the model is saturated or nearly saturated and the ANOVA has few or no residual df.

### Effects and PSE

The program takes every non-aliased, non-intercept column of the model and computes its effect:

effect = coefficient · (highest value of the column − lowest value of the column), over the coded region. The effect is the change in the fitted response when the column goes from its lowest to its highest value:

- Main effects of numeric factors, interactions, and categorical columns (coded -1 to +1): effect = 2 · coefficient. For a two-level categorical factor this is the difference between the two levels.
- Squares (coded 0 to 1): effect = coefficient.
- Mixture components (pseudo-components 0 to 1): effect = coefficient.

Standardised effect:

- With residual df: the t statistic of the coefficient.
- Without residual df: effect / PSE.

Lenth's method estimates the standard error of the effects without residual df, assuming that most effects are 0 (effect sparsity). For m effects c_1 to c_m:

```
s0  = 1.5 · median(|c|)
PSE = 1.5 · median(|c| for |c| < 2.5 · s0)       (pseudo standard error)
d   = m / 3
ME  = t(1 - α/2, d) · PSE                         (margin of error)
SME = t(γ, d) · PSE, γ = (1 + (1 - α)^(1/m)) / 2  (simultaneous margin of error)
```

with α = 0.05. An effect larger than ME in absolute value is likely active. SME corrects for the number of effects inspected and is conservative: an effect above SME is active with strong confidence. The plots use ME. PSE and SME are computed but not displayed.

### Pareto chart of standardised effects

| Item | Content |
|---|---|
| Bars | Absolute standardised effect of each term, sorted from largest at the top. A bar of the second series colour marks a negative effect. |
| x axis | **\|t\|** when there are residual df; **\|effect\| / PSE** when there are none. |
| Dashed vertical line | **t (α = 0.05)**: t(0.975, residual df). Without residual df, the line is **Lenth ME** (ME / PSE). |

A bar beyond the dashed line indicates a significant effect. With residual df, the bars repeat the t values of the coefficient table in sorted form, which makes them easy to compare.

### Half-normal plot of effects

| Item | Content |
|---|---|
| Points | Absolute effect (x) against the half-normal quantile of its rank (y): Φ^-1(0.5 + 0.5 · (i - 0.5) / m). |
| Labels | The terms with an effect above ME and the three largest effects. |
| Diagonal line | The line through the origin with slope 1 / PSE. Effects from pure noise lie on it. |
| Dashed vertical line **ME** | Lenth's margin of error. |

How to read it: inactive effects form a straight line through the origin along the diagonal. Active effects fall to the right of the line, away from it. Terms clearly right of the line and beyond ME are the effects worth keeping.

Example (`chem-esterification-factorial-data.sdoe`, Ether impurity, stored model of 9 terms, Ln transform, 15 residual df). The effects are on the Ln scale. Lenth values: PSE 0.0710, ME 0.2258, SME 0.5058.

```
Term  |Effect|  Beyond ME
A     0.881      yes
C     0.550      yes
A*C   0.260      yes
B     0.119      no
A^2   0.049      no
D     0.047      no
A*B   0.047      no
C^2   0.020      no
B^2   0.009      no
```

The Pareto chart for the same model uses t, because residual df exist: the |t| values are 22.552 (A), 14.636 (C), 5.765 (A*C), 3.275 (B) and below 1.6 for the rest, with the reference at 2.131. Four effects are active by t, three by Lenth's margin: B is small but estimated precisely, since the residual df give a smaller standard error than the PSE.

Pitfalls:

- Lenth's method assumes effect sparsity. With many active effects the PSE is inflated and active effects are missed.
- It assumes effects of equal precision. Effects of different columns have the same standard error only in orthogonal designs.
- With few effects (m below 8) the margin is poorly estimated.
- For a categorical factor with more than two levels, each column compares one level with the average of all levels, so its effect is not the difference between two levels.
- Squares and interactions are screened together with the main effects. Under the hierarchy principle, keep the main effect of any active interaction.

## Profiler tab

The profiler shows how the prediction changes along each factor. It has one plot per factor in the model.

Controls:

- Each plot has a value box under it. The value box holds the **current** setting of the factor in actual units (a drop-down for categorical factors). The other factors in each plot are held at their current values.
- A click in a plot sets the current value of that factor to the clicked position.
- **Center** resets all factors to their centre (first level for categorical factors, the centre point for mixtures).
- **Model average** replaces the model by the average of the models of the model search with the same transform (and distribution), weighted by AICc. See [Model averaging](models.md#model-averaging). The tooltip gives the number of models.
- The drop-down next to it chooses the band around the curves: **95% confidence band** (the default), **95% prediction band** or **No band**. A GLM has no prediction interval, so its prediction band is empty.

The heading line above the plots reads

```
Prediction 88.5519    95% CI 87.442 to 89.662   95% PI 86.897 to 90.207
```

(`reactor`, Yield, all factors at their centre.)

| Item | Meaning |
|---|---|
| Prediction | The fitted response at the current settings (original scale). |
| 95% CI | Confidence interval of the **mean** response at this setting: ŷ ± t(0.975, n - p) · SE_fit, with SE_fit² = MSE · x'(X'X)^-1 x. It reflects the uncertainty of the fitted surface. |
| 95% PI | Prediction interval for one **new run** at this setting: ŷ ± t(0.975, n - p) · sqrt(SE_fit² + MSE). It is wider than the CI because it adds the run-to-run noise. |

With a transform, the intervals are computed on the transformed scale and mapped back, so they are asymmetric. For Inverse and negative powers, an interval that contains 0 on the transformed scale maps to an unbounded interval.

In each plot:

| Item | Content |
|---|---|
| Line **Prediction** | The prediction along the factor (41 points; levels for discrete and categorical factors). |
| Band or error bars **95% CI** or **95% PI** | The confidence interval of the mean response, or the prediction interval of a new run (a band for continuous factors, error bars for discrete and categorical ones). The shared axis includes the band. |
| Dashed vertical line **Current** | The current value of the factor. |

All plots share one vertical axis, so the slopes are comparable: a steep line indicates a large effect over the range of the factor, a flat line a small effect. Curvature indicates squared terms, and a plot whose shape changes when another factor is moved indicates an interaction.

Use the profiler to explore settings, to see the interval of a candidate setting, and to compare it with a specification. The prediction interval is the one that applies to individual runs. The probability that a run meets the goals, and a simulation of factor variation around a setting, are on the Optimize page ([optimisation.md](optimisation.md#uncertainty-at-a-solution)).

Pitfalls:

- The intervals assume the model is correct. They do not include model-selection uncertainty.
- Predictions outside the design region (extrapolation) are not validated. The intervals widen there, but the widening underestimates the real error.
- The interval of the mean (CI) applies to the average of many runs. For a single batch use the PI.
- Environmental factors appear as plots. Set them to the expected conditions of use.

## Surface tab

The tab shows the response over two numeric factors, with all other factors at their current values from the Profiler tab.

Controls:

- Two selectors choose the factors for the x and y axes (labelled with symbol and name). Both lists contain only numeric factors that are in the model. The factors must differ.
- **3D** switches between the contour plot and the 3D surface.

### Contour plot

- A colour map of the predicted response over a 61 by 61 grid, with labelled contour lines at round values.
- The runs are drawn as points. Hover to see the run number. All runs are shown in the plane of the two factors, whatever the other factors are. They can lie away from the plotted slice.
- Parallel straight contours indicate no interaction between the two factors. Curved or elliptical contours indicate curvature. A saddle shows crossing contours. A rising ridge shows contours stretched in one direction.

### 3D surface

- A projected surface on a 31 by 31 grid. Drag with the pointer to rotate (azimuth and elevation).
- It shows the same prediction as the contour plot, with the shape easier to see and the numbers harder to read.

For mixture factors, the other components are rescaled in proportion so that the total stays 1. For two mixture components, the grid is limited to the region where the two proportions do not exceed 1.

Pitfalls:

- The surface is a slice. Changing the other factors in the Profiler tab moves it.
- The runs plotted on the contour plot are not at the height of the slice.
- A surface that is well defined between the runs is not necessarily accurate in corners without runs.

## Interaction tab

The tab shows the model prediction for one factor at two levels of another. The two selectors choose the **x** factor (swept over its range) and the **y** factor (one line per level). Other factors are held at the current profiler values.

- Numeric y factor: two lines, at the low and the high settings (coded -1 and +1). For a mixture component the lines are at 0 and 1 of its pseudo-component.
- Categorical y factor: one line per level.
- The legend entries read "Name = value".

How to read it:

- Parallel lines: no interaction between the two factors in the model. The effect of the x factor is the same at both levels.
- Lines with different slopes: interaction. The more they differ, the stronger the interaction.
- Crossing lines: a strong interaction where the best level of one factor depends on the other. This is the main reason to study the factors together.

The lines come from the fitted model, not from the data. If the model has no `A*B` term, the lines for A and B are parallel by construction (unless a square term or a third factor interaction acts). A strong interaction in the data that is not in the model appears in the residuals instead.

The y factor shows only the two extremes. Curvature in the y factor is not visible. Use the Profiler or Surface tab for that.

## Data tab

The tab shows the raw response against one factor, chosen with the selector. It does not depend on a model, and the selector lists the factors that are not in the model.

- Points are the runs (hover for the run number). Excluded runs and runs where a conditional factor does not apply are omitted.
- For a numeric factor, a dashed least-squares line is drawn and the legend gives the correlation, `r = ...`.
- For a categorical factor, the points are placed at the levels.

Use it to inspect the data before and after fitting: outliers, clusters, gaps, and non-linear relationships. The correlation is a marginal one. In a non-orthogonal design it can differ from the model coefficient of the same factor, because the other factors are not held constant.

## Robustness tab: signal-to-noise

The tab analyses a response for robustness. The classic use is a Taguchi design with controlled factors in an inner array and noise factors in an outer array ([designs.md](designs.md)). The aim is to find controlled settings that give a response that is both on target and insensitive to noise.

Control: the selector **Nominal is best**, **Larger is better**, **Smaller is better** selects the signal-to-noise (S/N) ratio. The text beside it reads "Highest S/N: ..." and lists the best level of each factor.

### Grouping

1. Each run is assigned to a group by its settings of the **controlled** factors only. Noise factors, environmental factors and replicates therefore vary inside a group.
2. Excluded runs and runs without a value are omitted.
3. For each group the table lists the number of runs (n), the mean, the standard deviation (n - 1 divisor) and the S/N ratio.
4. Groups with too few runs are omitted: nominal is best requires at least 2 runs per group, the other two types at least 1. At least two usable groups are required, otherwise the tab shows the message "signal-to-noise analysis needs repeated observations at the same controlled settings (crossed noise conditions or replicates)".

If the project has no controlled factors, the tab shows "no controlled factors".

### S/N ratios

For a group of runs y_1 to y_n, in decibels:

| Type | Formula | Use when | Larger S/N means |
|---|---|---|---|
| Larger is better | S/N = -10 · log10( (1/n) · sum(1 / y_i²) ) | The response has no upper limit and a higher value is wanted (strength, yield). | A high response with little variation. |
| Smaller is better | S/N = -10 · log10( (1/n) · sum(y_i²) ) | The response should be as small as possible, with 0 as ideal (defects, shrinkage, noise level). | A low response with little variation. |
| Nominal is best | S/N = 10 · log10( mean² / s² ), s² the sample variance | The response has a target and variation around the mean must be small (a dimension). | A small coefficient of variation: mean large compared with the spread. |

Notes:

- The larger-is-better ratio is defined only for responses that are not 0. Zero values give a ratio that is not finite. Such levels are never chosen as best.
- A model-based alternative: a [variance model](models.md#variance-models) for the response, with the controlled factors in it, estimates how each factor changes the spread, with tests and intervals, from all runs at once (replicates or not), and the optimiser can then [maximise the probability](optimisation.md#search-criterion) of meeting the goals.
- The nominal-is-best ratio measures the **spread relative to the mean** only. It does not measure how close the mean is to the target. After choosing the factors that raise this ratio, adjust the mean with a factor that moves the mean but not the ratio (the mean plots show this). The program does not choose such a factor.
- A 1 dB gain in S/N corresponds to about a 12 % change in the root mean square (smaller or larger is better) or in the coefficient of variation (nominal is best): 10^(1/20) = 1.12.
- The S/N is a statistic of the group. It has no confidence interval. A difference of less than 1 dB between levels is hardly meaningful with 3 to 4 runs per group.

### Plots and the best levels

For each controlled factor with 2 to 9 levels, the tab draws two plots:

- **Mean S/N (dB)**: the average of the S/N ratios of the groups at each level. All S/N plots share the vertical scale.
- **Mean response**: the average of the group means at each level.

The "Highest S/N" text lists, for each factor, the level with the highest mean S/N. Levels are chosen factor by factor, which assumes that the effects of the factors on the S/N are additive. The choice does not use the model, and it does not test for interactions.

A factor with a large range of mean S/N over its levels influences the robustness. A factor that changes the mean response plot but not the S/N plot is an adjustment factor: use it to move the mean to the target.

Example (`mfg-injection-molding-robust-data.sdoe`, response `Shrinkage`, factors A to D controlled, noise factors resin lot and conditioning humidity, 2 runs per group). The nominal-is-best table:

```
A    B    C   D   n  Mean    Std. dev.  S/N
230  400  16  50  2  1.2345  0.03323    31.398
270  400  16  90  2  1.446   0.08768    24.345
230  400  16  90  2  1.346   0.1358     19.925
270  400  8   50  2  1.374   0.004243   50.207
...
```

Check of the first row: 10 · log10(1.2345² / 0.03323²) = 20 · log10(37.15) = 31.40. The best levels are:

```
Highest S/N: Melt temperature = 230, Hold pressure = 700, Cooling time = 8, Mould temperature = 90
```

With **Smaller is better** the same data give S/N values between about -4 and +0.5 dB and different best levels (`Cooling time = 16`, `Mould temperature = 50`). The two ratios answer different questions. Choose the one that matches the response goal.

## Environment x factor interaction note

A measured environmental factor (such as the humidity in `reactor`) cannot be set. If the response depends on it through interactions with the controlled factors, the best settings depend on its value. The note warns when such interactions are missing from the model.

Test:

1. The program takes the environmental factors and the designed (non-mixture) factors that appear as main effects in the model.
2. It forms all products of an environmental and a designed factor that are not yet in the model, and fits the model with these terms added.
3. It compares the two models with the extra-sum-of-squares F test:

```
F = ((SSE_model - SSE_larger) / (p_larger - p_model)) / MSE_larger
```

4. If p < 0.05, the warning is shown.

Message:

```
Environment × factor interactions are significant (p = 0.0004): the best settings depend on Humidity.
Add them with Model ▸ Include environment × factor interactions, then choose a preset or run stepwise selection.
```

The message names the environmental factors that are in the model. The **Model** button has the checkable item **Include environment × factor interactions**. When it is checked, the presets (Linear, Two-factor interactions, Quadratic, Cubic) also contain these products. Stepwise selection can then remove the products that are not needed.

No note appears when:

- No environmental factor is in the model as a main effect (add it first).
- All the products are already in the model.
- The enlarged model has no residual df.
- p >= 0.05.

The test considers all products together, so it has several df. It can be significant even if no single product is. The note does not identify which product is needed. Check the individual terms after adding them.

In the `reactor` example, the stored model contains A*E and D*E. Without them (see the [worked example](#removing-the-environment-interactions)) the note appears with p = 0.0004.

## Several responses

Experiments usually measure several responses on the same runs, and the responses are often related: a harder biscuit is also crisper, a purer product comes with a lower yield. **All responses**, the last entry of the response list, replaces the page with four tabs that look at the responses together. Selecting a single response in the same list returns to the usual page.

The analyses of the last three tabs use the runs that have a value for every chosen response and for every factor of the model, on the original scale of the responses (no transform). Excluded, validation and test runs are left out, as in a single fit. The checkboxes next to the list choose the responses, at least two. The formula field above the tabs sets the model terms of **PLS** and **MANOVA**. When it is empty, they use the terms of the stored models of the chosen responses (each term once).

The example is `food-biscuit-multiresponse-data.sdoe`: a biscuit recipe with butter (A, 40 to 80 g), sugar (B, 30 to 70 g) and baking time (C, 9 to 15 min) on a face-centred central composite design with 4 centre points (18 batches), and four responses: hardness (N), crispness (panel score), spread (mm) and liking (panel score). Each response has a quadratic model.

### Summary tab

The first table has one row per response: its model, transform, runs used, R², adjusted R², predicted R², residual standard deviation and the p value of the whole model. Statistics that a kind of model does not have (R² of a generalised linear or mixed model) show —. A response whose model cannot be fitted shows the reason in the Model column.

The second table has one row per model term and one column per response, with the p value of the term in the ANOVA of that response (empty when the term is not in the model). The plot **p values of the model terms** shows the same table in colour: -log10(p), from p = 1 (dark) to p = 0.0001 or below (bright). A term that matters for several responses shows as a bright row. The correlation map below shows the Pearson correlation of each pair of responses over the runs that have both.

In the example, hardness and crispness correlate with r = 0.92, crispness and liking with r = 0.72, and spread with none of the others (|r| < 0.25).

### Principal components tab

Principal component analysis replaces the responses by uncorrelated combinations of them, the principal components, ordered by the share of the variation they carry. Two or three components often describe four or more responses, and the loadings show which responses move together.

| Control | Meaning |
|---|---|
| **Standardise** | On (default): each response is divided by its standard deviation, so that every response counts equally (correlation matrix). Off: the responses keep their units, and a response with a large spread dominates (covariance matrix). |
| Component list, **Save as response** | Adds the chosen component as a derived response (see [setup-and-data.md](setup-and-data.md)) named PC1, PC2, …. Its formula is the sum of the loadings times the centred (and standardised) responses, so its values follow the data, and it can be modelled and optimised like any response. |

**Method.** The responses are centred (and standardised), and the eigenvalues and eigenvectors of their covariance matrix (divisor n − 1) are computed. The eigenvectors are the loadings, the scores are the centred data times the loadings, and the eigenvalues are the variances of the scores. Each loading vector has its largest element positive. The results agree with R's `prcomp(Y, scale. = TRUE)` (loadings up to sign).

| Table or plot | Content |
|---|---|
| Components | Eigenvalue, standard deviation, % of variance and cumulative %. With **Standardise**, components with an eigenvalue of at least 1 (more than one response's worth of variation) are bold. |
| Loadings | One row per response, one column per component. Responses with large loadings of the same sign on a component move together. |
| Scree plot | % of variance per component (bars) and cumulative % (line). |
| Biplot | Scores of the runs on the first two components (points, labelled with the run number) and the loadings of the responses (lines from the origin, scaled to the scores). Runs lie towards the responses in which they are high. |

In the example:

```
Component | Eigenvalue | % of variance | Cumulative %
PC1       | 2.5148     | 62.87         | 62.87
PC2       | 1.058      | 26.45         | 89.32
PC3       | 0.37162    |  9.29         | 98.61
Response  | PC1     | PC2
Hardness  |  0.5873 | -0.1049
Crispness |  0.6153 |  0.01053
Spread    | -0.1439 |  0.9224
Liking    |  0.5057 |  0.3715
```

PC1 is a texture component (hardness, crispness and liking together) and PC2 is spread: two components carry 89 % of the variation of the four responses.

### PLS tab

Partial least squares regression models all responses at once from the model terms. It finds a few components, combinations of the model columns, that explain the responses well, and regresses the responses on them. It suits correlated responses and models with many terms relative to the runs, and it gives one ranking of the terms for all responses (VIP).

| Control | Meaning |
|---|---|
| **Components** | **Auto** (0, default) chooses the number by cross-validation (below); 1 or more fixes it. |
| **Standardise responses** | On (default): each response is divided by its standard deviation, so that every response counts equally. |

**Method.** PLS2 by the NIPALS algorithm with orthogonal scores, as `pls::plsr(method = "oscorespls")` in R, on the centred model columns (coded units, intercept left out) and the centred responses. The coefficients are converted back to the original scale of the responses, with an intercept. With **Auto**, the program fits 1 to m components, m = the smaller of the number of model columns, n − 2 and 10, and computes the leave-one-out prediction error sum of squares (PRESS) of each. Each leave-one-out fit divides the responses by the standard deviations of all runs, as `pls` does with a scaled response matrix. The total PRESS adds the responses on the standardised scale. The program takes the fewest components whose total PRESS is at most the smallest PRESS plus its standard error (√n times the standard deviation of the runs' contributions to it): the one-standard-error rule, which avoids components that improve the prediction only by chance.

| Table or plot | Content |
|---|---|
| Notes | The number of components and how it was chosen, the runs and the model columns. |
| Statistics | Per response: R² of the PLS fit, Q² (1 − PRESS / total sum of squares), RMSE and the leave-one-out RMSE. |
| Variance | Per number of components: % of the X (model columns) and Y (responses) sums of squares explained by each component and cumulated, and the leave-one-out RMSE of each response. The chosen row is bold. |
| Coefficients | Per model column, the coefficient for each response (coded units) and the VIP. |
| Predicted vs actual | All responses, standardised when **Standardise responses** is on, with the line y = x. |
| Cross-validation | Total PRESS against the number of components; the dashed line marks the chosen number. |
| Variable importance (VIP) | VIP_k = √(p Σ_a SSY_a w_ka² / ‖w_a‖² / Σ_a SSY_a), with p model columns, w_a the weights and SSY_a the response sum of squares explained by component a. Its mean square over the columns is 1; columns with VIP > 1 (bold) matter most, those below 0.8 (muted) little. |

In the example (quadratic model, 9 model columns), **Auto** chooses 4 components of 9:

```
Response  | R²     | Q² (LOO) | RMSE   | RMSE (LOO)
Hardness  | 0.9436 | 0.7539   | 1.479  | 3.09
Crispness | 0.9319 | 0.7937   | 0.2745 | 0.4776
Spread    | 0.9696 | 0.7581   | 0.5593 | 1.578
Liking    | 0.9591 | 0.7570   | 0.1827 | 0.4455
```

The VIP is 1.41 for butter, 1.56 for sugar and 1.68 for baking time, and below 0.85 for every interaction and square.

### MANOVA tab

Multivariate analysis of variance tests each model term on all chosen responses together. A term can be significant jointly although no single response shows it clearly, and the joint test keeps the overall error rate of one test per term instead of one per term and response.

**Method.** E is the matrix of residual sums of squares and products of the full model. For each term, H is the increase of that matrix when the term's columns are removed, so each term is adjusted for all other terms, as in the ANOVA tables of the program; the **Model** row removes all columns but the intercept. The tests use the eigenvalues λ of E⁻¹H:

| Test | Statistic |
|---|---|
| Pillai's trace (default) | Σ λ/(1 + λ) |
| Wilks' lambda | Π 1/(1 + λ) |
| Hotelling-Lawley trace | Σ λ |
| Roy's largest root | max λ |

Each statistic is converted to an approximate F with the formulas of R's `summary.manova()`; for a term with one degree of freedom, all four give the same exact F test. Pillai's trace is the most robust when the assumptions (normal errors with a common covariance matrix) are doubtful. The residual df must be at least the number of responses. The results agree with `summary(manova(Y ~ others + term))` in R, with the term entered last.

In the example, with the quadratic model (residual df 8):

```
Source | df | Pillai's trace | Approx. F | Num df | Den df | p
Model  | 9  | 3.3675         | 4.7324    | 36     | 32     | < 0.0001
A      | 1  | 0.96524        | 34.709    | 4      | 5      | 0.0008
B      | 1  | 0.96343        | 32.934    | 4      | 5      | 0.0009
C      | 1  | 0.95525        | 26.683    | 4      | 5      | 0.0014
A*B    | 1  | 0.63183        | 2.1451    | 4      | 5      | 0.2122
B^2    | 1  | 0.91412        | 13.306    | 4      | 5      | 0.0071
C^2    | 1  | 0.89245        | 10.373    | 4      | 5      | 0.0123
```

(the rows A*C, B*C and A^2 have p from 0.23 to 0.25). The interactions are not significant jointly, while the squares of sugar and baking time are: the recipe has an optimum inside the ranges of those two factors.

## Quick reference of thresholds

| Quantity | Threshold | Effect in the program |
|---|---|---|
| Coefficient or term p | < 0.05 | bold row |
| Coefficient or term p | > 0.10 | muted row |
| Lack-of-fit p | < 0.05 | error colour and a warning |
| Adjusted R² - predicted R² | > 0.2 | warning |
| Adequate precision | < 4 | warning |
| VIF | > 10 | warning |
| Absolute externally studentised residual | > 3.5 | outlier warning and outside the dashed lines in the residual plots |
| Cook's distance | > 4 / n | above the dashed line |
| Environment × factor interactions | p < 0.05 | warning with a hint |
| Confidence and prediction intervals | 95 % | fixed |
| Lenth's α | 0.05 | fixed |
| Box-Cox grid | λ from -3 to 3, step 0.05 | fixed |
