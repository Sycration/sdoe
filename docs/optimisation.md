# Optimisation

On the Optimize page, the program searches the factor space for the settings that give the best compromise between all response goals, based on the models fitted on the Analysis page and the goals set on the Responses sheet. It also shows how certain the result is: the intervals of the predictions, the probability that a run at a solution meets the goals, and a simulation of runs around it. This page also covers the Pareto front of the goals, environmental and noise factors, adjustment laws, and the Next run dialog on the Runs page, with Bayesian optimisation by expected improvement.

Related pages:

- Goals, limits, weights and importances are entered on the Responses sheet: [setup-and-data.md](setup-and-data.md).
- Model terms, transformations and fit statistics: [models.md](models.md) and [analysis.md](analysis.md).
- Factor roles and design construction: [designs.md](designs.md).
- The JSON method names behind the page are listed in [../API.md](../API.md#optimisation).

## Requirements

- At least one response has a goal other than `None`.
- Each response with a goal has a fitted model. A response without a model is skipped and the Solutions tab shows a note.
- Hold values lie inside the factor range. A value outside it is rejected with an error message.

The program predicts every response on the original scale. If a response model uses a transformation, the prediction is transformed back before the desirability is computed. With block factors, the prediction is the average over all block levels.

Responses with a [distribution](models.md#response-distributions-generalised-linear-models) other than normal are optimised on the response scale: the predicted probability of a binomial response, the mean count of a Poisson or negative binomial response. For a binomial response the lower and upper limits of the goal are proportions, and when they are empty the program takes the observed range of the proportions.

## Goals and desirability

Each response with a goal is converted to an individual desirability `d` between 0 (unacceptable) and 1 (fully acceptable). The overall desirability `D` combines them. The method is the one of Derringer and Suich.

### Goal settings

These columns are set on the Responses sheet. The Goals list at the top of the Optimize page shows them read-only, as `name: goal [lower - upper]`, with `-> target` for goal Target.

| Option | Meaning | Default |
|---|---|---|
| Goal | `None`, `Maximize`, `Minimize`, `Target` or `In range`. | `None` |
| Lower | Lower limit of acceptable values. | Smallest observed value of the response |
| Target | Ideal value. Used by goal `Target` only. | Midpoint of Lower and Upper |
| Upper | Upper limit of acceptable values. | Largest observed value of the response |
| Weight | Shape exponent `w` of the desirability curve, 0.1 to 10. Below 1 the curve is lenient, above 1 it is strict. | 1 |
| Importance | Relative importance of the response in `D`, 1 to 5. | 3 |

Lower, Target and Upper must be in ascending order. Weight must be positive.

### Individual desirability

`y` is the predicted response. `L`, `T`, `U` are Lower, Target, Upper. `w` is Weight.

| Goal | Formula |
|---|---|
| `Maximize` | `d = 0` for `y <= L`; `d = ((y - L) / (U - L))^w` for `L < y < U`; `d = 1` for `y >= U` |
| `Minimize` | `d = 1` for `y <= L`; `d = ((U - y) / (U - L))^w` for `L < y < U`; `d = 0` for `y >= U` |
| `Target` | `d = 0` for `y < L` or `y > U`; `d = ((y - L) / (T - L))^w` for `L <= y <= T`; `d = ((U - y) / (U - T))^w` for `T < y <= U`; `d = 1` at `y = T` |
| `In range` | `d = 1` for `L <= y <= U`; `d = 0` outside |
| `None` | The response does not enter `D`. Its prediction is still shown in the result table. |

The weight bends the curve between the limits:

- `w = 1`: `d` rises linearly.
- `w > 1`: `d` stays low until `y` is close to the goal. A response must be near its target to score well.
- `w < 1`: `d` rises quickly. A response far from the goal still scores acceptably.

Example, goal `Minimize`, `L = 50`, `U = 250`, `y = 150`:

```
w = 1:   d = (250 - 150) / 200        = 0.50
w = 2:   d = 0.50^2                   = 0.25
w = 0.5: d = 0.50^0.5                 = 0.71
```

Limits that are too narrow make `d` zero for most of the factor space. Limits left at the observed range make the best observed value the only point with `d = 1` for goals `Maximize` and `Minimize`. Set Lower and Upper to the values that are acceptable in practice.

### Overall desirability

`D` is the weighted geometric mean of the individual desirabilities, taken over the responses with a goal:

```
D = d1^(I1/S) * d2^(I2/S) * ... * dk^(Ik/S),   S = I1 + I2 + ... + Ik
```

`Ii` is the Importance of response `i`. The exponents add up to 1, so `D` lies between 0 and 1.

- `D = 0` as soon as one response has `d = 0`. A single unacceptable response makes the whole setting unacceptable.
- A response with higher Importance has a larger exponent, so its `d` has more influence on `D`.
- `D = 1` only if every response is fully acceptable.

Worked example (project `field-heat-pump-sequential-data.sdoe`). Electricity: `Minimize`, `L = 50`, `U = 250`, Importance 3. Discomfort: `Minimize`, `L = 0`, `U = 6`, Importance 4. At the point with Electricity 242.4 and Discomfort 3.0697:

```
d(Electricity) = (250 - 242.4) / 200  = 0.0380
d(Discomfort)  = (6 - 3.0697) / 6     = 0.4884
D = 0.0380^(3/7) * 0.4884^(4/7)       = 0.1635
```

The program reports `D = 0.1634` for this point. The small difference comes from the rounding of the two values shown.

## The Optimize page

The page has a settings panel on the left and the results on the right.

### Settings panel

| Control | Meaning |
|---|---|
| Goals | Read-only list of the goals and limits of every response. Goals set to `None` are greyed. |
| Environment and noise | One entry per environmental and noise factor. See [Environmental and noise factors](#environmental-and-noise-factors). |
| Hold factors | One check box per controlled factor. When checked, the factor is held at the value in its field and is not searched. When unchecked, the factor is free within its range. |
| Optimize | Runs the search. |
| Adjustment law | Factor list and the Compute button. See [Adjustment law](#adjustment-law). Shown only when the project has a numeric environmental factor. |

Hold factors:

- A numeric factor takes a value inside its range. A categorical factor takes one of its levels.
- Mixture components can be held. The held components reduce the sum that the free components must reach. The program reports an error if the held components leave no valid blend within the component bounds.
- Settings in the panel are stored with the project when Optimize or Compute is pressed.

### Search criterion

The drop-down above Optimize chooses what the search maximises:

- **Maximize desirability** (the default): the overall desirability `D` of the predicted means.
- **Maximize probability of meeting all goals**: P(all goals), the probability that a new run lies within the limits of every goal ([Probability of meeting the goals](#probability-of-meeting-the-goals)), with `D` as a tie-breaker (the score is P + 0.0001 × the desirability rank). It weighs the mean against the spread of single runs: it prefers settings where the prediction is certain and, with a [variance model](models.md#variance-models), where runs vary little. Without a distribution of single runs (estimated dispersion), the search falls back on `D`.

A note above the table names the probability criterion when it is used. The choice is saved with the other settings.

Example, `mfg-tablet-press-variance-data.sdoe` (Tablet weight on target 250 mg within 247 to 253 mg, with a variance model; Hardness maximised from 80 N):

```
Criterion     Desirability  P(all goals)  Turret speed  Feed frame speed  Compression force  Tablet weight  Tablet weight run SD  Hardness
Desirability  0.8064        0.8146        36.537        10                16                 250            2.203                 106.01
Probability   0.4040        0.9556        33.04         29.176            9.1566             250.6          1.332                 88.146
```

The desirability rewards hardness up to 120 N and pushes the compression force to its maximum; the mean weight is then on target only with the slowest feed frame, where tablets vary most (SD 2.2 mg): 19 % of them miss a goal. The probability criterion accepts a hardness of 88 N (within its goal) for a fast feed frame and a low force, where the tablets vary less (SD 1.3 mg): 4 % miss a goal.

### Search

Pressing Optimize runs the following search:

1. The program builds the list of free decision factors: controlled factors that are not held. A controlled factor that is in no model of a response with a goal (nor the parent of a conditional factor in such a model) has no effect on the desirability; it is held at its centre, and a note above the table names it.
2. Categorical factors are enumerated over their levels. Discrete factors are also enumerated when the number of level combinations is at most 48. With more combinations, 48 random combinations of categorical levels are used and discrete factors are searched as continuous factors and rounded to the nearest level afterwards.
3. For each combination, 30 random starting points are scored. The four best starts are refined with a Nelder-Mead simplex search. A warm start from a previous solution is used by the adjustment law.
4. The levels of discrete and categorical factors are then adjusted one factor at a time, and the continuous factors are searched again with the levels held. This repeats up to three times while the score improves.
5. With [constraints](setup-and-data.md#constraints), a setting outside the region scores below every setting inside it, by the size of its violation (the excess of the linear constraints in coded units, plus 1 for each excluded combination it hits). The search therefore moves into the region and stays there, and only settings inside the region are kept as solutions. If no setting inside the region is found (for example because held factors force a violation), the program reports *no setting satisfies the constraints*. Factors held at their centre count with that value.
6. The results are sorted by `D`. Settings closer than 0.04 coded units on every numeric factor, with identical levels, count as the same solution. Only the best of such a group is kept.

The search uses a fixed random seed. The same project and settings give the same result. The result is a local search from many starts and does not prove that no better setting exists.

The Solutions tab lists up to 8 solutions. The list can be shorter, because duplicates are removed.

### Solutions tab

| Column | Meaning |
|---|---|
| `#` | Rank by `D`. Row 1 is highlighted. |
| Desirability | Overall desirability `D` of the setting. |
| P(all goals) | Probability that a new run at the setting, as listed, lies within the limits of every goal. See [Probability of meeting the goals](#probability-of-meeting-the-goals). |
| One column per free decision factor | Setting in original units. A factor that a condition makes inactive shows `—`. |
| One column per modelled response | Predicted value. In robust mode, the mean over the scenarios. |
| `<response> run SD` | Responses with a [variance model](models.md#variance-models): the predicted standard deviation of single runs at the setting. |
| `<response> SD` | Robust mode only. Standard deviation of the prediction over the scenarios. |

Notes above the table:

- `Robust optimisation: desirability averaged over N combinations ...`: at least one environmental or noise factor is set to Random.
- `No setting satisfies all goals; the table lists the closest settings. Widen the limits on the Responses page.`: the best `D` is 0. The search then ranks settings by closeness to the goals, so the list is still ordered.
- `<response> has no fitted model`: the response is left out.

Click a row to select a solution. The profiler below the table shows that solution.

Example, project `field-heat-pump-sequential-data.sdoe`, environmental factors Fixed at their defaults (Outdoor temperature 1, Solar irradiation 1.85):

```
#  Desirability  Supply temperature  Fan speed  Preheat start  Electricity  Discomfort
1  0.7514        43.207              59.739     1.5295         147.34       0
```

Electricity gives `d = (250 - 147.34) / 200 = 0.5133`. Discomfort is 0, so `d = 1`. (Predictions within 10⁻⁹ of 0, relative to the largest observed value of the response, are shown as 0: an optimum on the limit of a goal can end a tiny distance from it.) Then `D = 0.5133^(3/7) * 1^(4/7) = 0.7514`.

## Pareto front

Desirability combines the goals into one number with chosen limits, weights and importances, and gives one best compromise. The **Pareto front** tab shows every compromise instead: the settings at which no goal can improve without another getting worse. It shows what one goal costs in terms of another, before weights are chosen.

| Control | Meaning |
|---|---|
| Two response lists | The goals on the horizontal and vertical axis of the plot. |
| **Compute** | Computes the front with the hold factors and environmental settings of the panel. |

**Method.** Each response with a goal gives an objective to minimise: −y for Maximize, y for Minimize, |y − target| for Target and the distance outside the limits for In range, from the predicted mean (averaged over random factors as for the search). The program evaluates 2000 random settings of the decision factors within the constraints, keeps those that no other setting dominates, and refines 30 of them, evenly spread along the first goal. Each refinement minimises the augmented Chebyshev distance max_k w_k (f_k − f_k*) / r_k + 10⁻⁴ Σ_k (f_k − f_k*) / r_k from the ideal point f* (the best value of each objective among the settings evaluated; r_k the range of objective k), with weights w_k from the starting setting, so that the refined setting is at least as good in every goal as the one it starts from. The front consists of the refined settings that no other setting dominates (comparisons allow a tolerance of 10⁻⁹ of each range).

| Output | Content |
|---|---|
| Note | The number of settings on the front and evaluated. |
| Plot | Every evaluated setting (grey) and the front (connected), for the two chosen goals. With three or more goals, the front of all goals is shown in the plane of two of them, so some front points lie inside the cloud. |
| Table | The front, sorted by the first goal: the decision factors, the predicted responses with goals and the overall desirability D. |

**Example.** `chem-flow-reactor-bayesopt-data.sdoe`, yield (maximise) against cost (minimise): the front runs from a yield of 91.3 % at 6.92 EUR/kg (113 °C, 8.9 min, 2.04 mol% catalyst) to lower yields at lower catalyst loading; 2.7 % of yield buys 0.8 EUR/kg down to a loading of 1.1 mol% (88.6 % at 6.11 EUR/kg), while below 0.5 mol% the yield falls fast for little saving.

## Desirability profiler

Below the solution table the page shows a grid of small plots for the selected solution.

- One column per free decision factor. One row per response with a goal or a model, then a row **<response> run SD** for each response with a [variance model](models.md#variance-models) (its band is the 95% confidence interval of the SD), and a last row, Desirability.
- Each plot shows the predicted response (or `D`) while one factor varies over its range. All other factors stay at the selected solution.
- The dashed vertical line marks the current setting of the factor.
- Categorical factors show one point per level. Discrete factors show points at their levels. Mixture components vary over their feasible range, and the other free components rescale in proportion so that the blend keeps its total.
- The bold line above the plots, Desirability, gives `D` at the current setting.
- The drop-down next to it draws a band around the response curves: **No band** (the default), **95% confidence band** (the mean response) or **95% prediction band** (a new run), as in the [profiler of the Analysis page](analysis.md#profiler-tab). A GLM has no prediction band. With a random environmental or noise factor there are no bands, since each curve is a mean over the scenarios.
- A table between the line and the plots gives, for each modelled response at the current setting, the prediction, its 95% confidence and prediction intervals (without random factors; a GLM has no prediction interval) and **P(within limits)**, the probability that a new run lies within the limits of the response's goal (`—` for a response without a goal).

Click in a plot to move that factor to the clicked value. All plots and `D` update. For a categorical factor the click selects the nearest level. The modified setting replaces the selected solution until the next Optimize run. Use this to test how much `D` falls when a factor is moved away from the optimum, for example to a rounder value.

The plots show the response curves that the optimum depends on. A flat curve means the factor has little effect on that response near the solution. A curve of `D` with a sharp peak means that the solution is sensitive to the factor.

## Uncertainty at a solution

The desirability of a solution is computed from the predicted means. A run at the solution differs from the prediction by the error of the fitted model and by its own run-to-run variation, and in production the factors themselves vary around their settings. The probability of meeting the goals and the simulation show what that means for the goals.

### Probability of meeting the goals

A run meets the goal of a response when it lies within the goal's limits, limits included: above the lower limit to maximise, below the upper limit to minimise, between the limits for a target or a range. (This differs from `d > 0` only for a value exactly on a limit, which matters for counts.) The limits are those of the desirability, with the observed range for limits left empty.

The probability comes from the distribution of a new run at the setting:

| Model | Distribution of a new run |
|---|---|
| Normal (linear model) | On the transformed scale, ŷ + s · T with T a t variable with the residual df and s² = SE_fit² + MSE: the distribution behind the 95% prediction interval. The limits are transformed with the response, so the probability holds on the original scale. |
| Mixed model | As for the normal model, with s² = SE_fit² + σ² + Σ σ_k² and the Satterthwaite df of the prediction interval: a new run in a new whole plot (and block). |
| GLM | For a mean μ, the distribution of the family (binomial with the median number of trials of the data, rounded; Poisson; negative binomial with the fitted θ; gamma with the estimated dispersion). The linear predictor is normal with the prediction on the link scale and its standard error, and the probability is averaged over it (Gauss–Hermite quadrature with 40 nodes). |
| Estimated dispersion (quasi-likelihood) | No distribution of single runs: the probability is not available (`—`). |

**P(all goals)** is the product of the probabilities of the responses with a goal: the responses are fitted separately, so their errors are taken as independent. With random environmental or noise factors, both probabilities are averaged over the scenarios of the robust optimisation.

The search ranks solutions by `D`, not by the probability. A goal with a flat desirability (In range, or a limit beyond which `d` stays 1) gives the search no reason to stay away from its limits, and the optimum can lie on one. A probability near 0.5 then means that half of the runs would miss that goal.

Example, project `mfg-laser-welding-fractional-data.sdoe`:

```
#  Desirability  P(all goals)  Laser power  ...  Penetration depth  Porosity   Tensile strength
1  0.9603        0.5000        3.7929       ...  3                  -0.016334  231.02
```

Penetration depth has the goal In range 3 to 3.6, and the solution predicts exactly 3, on the lower limit. The table above the profiler gives:

```
Response           Prediction  95% CI            95% PI            P(within limits)
Penetration depth  3           2.939 to 3.061    2.8476 to 3.1524  0.5000
Porosity           -0.016332   -0.13139 to ...   -0.26449 to ...   1.0000
Tensile strength   231.02      227.78 to 234.26  223.94 to 238.1   1.0000
```

Moving Laser power to 4.05 kW (a click in its plot) moves the predicted depth to 3.1844: `D` falls to 0.9587, and P(within limits) of Penetration depth rises to 0.9890.

### Simulation

The Simulation tab draws runs around the selected solution (including changes made in the profiler) and summarises the responses. Its controls:

| Control | Meaning |
|---|---|
| SD of *factor* | Standard deviation of a numeric controlled factor around its setting, in actual units, for example the drift of an oven temperature. Empty: the factor stays at its setting. Held factors can vary too. Categorical factors and mixture components do not vary. |
| Coefficient uncertainty | Each simulated run uses coefficients drawn from their sampling distribution: multivariate t with the residual df around the estimates for a linear model, normal for a GLM or a mixed model. This is the uncertainty of the fitted model. |
| Run-to-run variation | Each simulated run adds the variation of single runs: normal with the residual SD on the transformed scale (for a mixed model a new whole plot and block), or a draw from the family of a GLM. Without a distribution of single runs (estimated dispersion), the response has no run-to-run variation and a note says so. |
| Runs | Number of simulated runs, 100 to 100000 (default 10000). |
| Simulate | Runs the simulation. |

Environmental and noise factors set to Random vary as in the robust optimisation: numeric ones normal with their mean and SD, categorical ones over their levels with equal probability. Factor values are not clamped to the factor ranges, so a large SD near the edge of the region extrapolates the model.

The table has one row per modelled response and a last row, Desirability:

| Column | Meaning |
|---|---|
| Mean, SD | Mean and standard deviation of the simulated values. |
| 2.5%, Median, 97.5% | Quantiles (R's default type 7). The 2.5% and 97.5% quantiles bound 95% of the simulated runs. |
| Outside limits (%) | Share of the runs outside the limits of the goal (`—` without a goal), the defect rate. For Desirability, the share of runs outside the limits of at least one goal. |

Below the table, a histogram per response shows the simulated values as a percentage of the runs, with dashed lines at the goal limits within the range of the plot; the last histogram shows the desirability. Counts get one class per whole number (or per group of whole numbers).

The simulation uses a fixed random seed, so the same settings give the same result. The share of runs outside the limits is an estimate: with 10000 runs, a share of 1% has a standard error of 0.1%.

Example, laser welding as above with Laser power at 4.05 kW, SD of Laser power 0.05 kW, both check boxes on:

```
Response           Mean      SD        2.5%      Median    97.5%    Outside limits (%)
Penetration depth  3.1848    0.08395   3.0217    3.1842    3.3491   1.25
Porosity           0.026776  0.1233    -0.21413  0.027352  0.26687  0.00
Tensile strength   230.71    3.493     223.82    230.76    237.52   0.00
Top bead width     2.9775    0.09103   2.7995    2.9771    3.1538   —
Desirability       0.9453    0.1077    0.9146    0.9578    0.9887   1.25
```

At the solution of the search (3.7929 kW, no factor variation), 49.49% of the simulated runs miss the depth goal, and the mean desirability is 0.4845, although `D` of the predicted means is 0.9603.

## Confirmation runs

The button Add as confirmation run appears above the profiler. It adds one planned run to the Runs sheet:

- The point type is `confirmation`.
- The factor values are those of the selected solution, including any change made in the profiler.
- Environmental factors set to Fixed take their fixed value. Environmental and noise factors set to Random take the centre of their range.
- The run has status `planned` and no response values.

The program shows the message `Added a planned run on the Runs page.`

To compare a confirmation run with the prediction:

1. Perform the run and enter the measured responses on the Runs page.
2. Compare them with the predicted values in the Solutions table (the response columns of the same row).
3. A measured value outside the 95% prediction interval in the table above the profiler indicates that the model is inadequate at that point. One run in 20 falls outside it by chance.

## Environmental and noise factors

Factors with the role Environmental or Noise are not set by the experimenter during use. The Environment and noise section lists them with their role colour. Each has a mode selector.

| Factor role | Meaning | Default mode |
|---|---|---|
| Environmental | A condition that varies and can be measured when the process runs (outdoor temperature, load, batch of material). The controlled factors can be adjusted to it. | Fixed |
| Noise | A condition that varies and is not adjusted to. | Random |

### Fixed

The factor is held at one value for the search. The value editor shows the current value. The default is the centre of the factor range. Use Fixed to optimise for today's conditions.

Example, same project, cold and dull day (Outdoor temperature -5, Solar irradiation 0.5):

```
#  Desirability  Supply temperature  Fan speed  Preheat start  Electricity  Discomfort
1  0.1634        49.668              48.123     1.7651         242.4        3.0697
```

The controlled factors reach only `D = 0.1634` in this condition, against 0.7514 in the default condition.

### Random

The optimisation averages over a distribution of the factor and is robust to its variation.

| Field | Meaning | Default |
|---|---|---|
| Mean | Mean of the distribution (numeric factors). | Mean of the observed values in the runs |
| SD | Standard deviation of the distribution (numeric factors). | Standard deviation of the observed values in the runs |

If no values are observed, the mean is the centre of the factor range and the SD is a quarter of its range.

How the distribution is represented:

- A numeric factor is represented by three values with weights 1/6, 2/3, 1/6: `mean - sqrt(3)*SD`, `mean`, `mean + sqrt(3)*SD`. These match the mean and the SD of the distribution.
- A categorical factor is represented by all its levels, each with equal weight.
- Each combination of values of the random factors is a scenario. With 243 combinations or fewer, all combinations are used. With more, the program uses 200 random scenarios drawn with a fixed seed.

For each scenario the program computes the predicted responses and the overall desirability `D`. The result for a setting is the weighted mean of `D` over the scenarios. The program maximises this mean.

In the table, the predicted response is the mean over the scenarios, and `<response> SD` is the standard deviation over the scenarios. The SD column measures how much the response varies with the random factors at that setting. A solution with a low SD is robust.

The mean of `D` is not the same as `D` of the mean responses. A setting with a large spread has some scenarios with `D = 0`, which lowers the mean.

Example, Outdoor temperature Random with Mean 0 and SD 4, Solar irradiation Fixed at 1:

```
Robust optimisation: desirability averaged over 3 combinations of the random environmental and noise factors.
#  Desirability  Supply temperature  Fan speed  Preheat start  Electricity  Electricity SD  Discomfort  Discomfort SD
1  0.5893        47.032              53.421     1.5359         175.69       41.8            0           3.624
```

### Noise factors and robust design

Noise factors are random by default, so the search is robust to them without further setting. The program does not minimise the variance as a separate goal. It treats the variation indirectly: at a setting where a change of a noise factor moves a response out of its limits, some scenarios have a low `d`, and the mean `D` falls. Settings that make the response insensitive to the noise factor therefore score higher. This is effective only if the model contains interaction terms between the noise factor and the controlled factors. Without such terms the response varies with the noise factor in the same way at every setting. The SD column then differs little between solutions. For model terms see [models.md](models.md). For designs that include noise factors see [designs.md](designs.md).

A noise factor can be changed to Fixed to optimise for one noise condition.

## Adjustment law

An adjustment law gives the best setting of each controlled factor as a formula of one environmental factor. It replaces repeated optimisation runs when the condition changes during operation.

Select a factor in the list under Adjustment law and press Compute. The list contains the numeric environmental factors. The program stores the current settings of the panel and then:

1. Takes 13 equally spaced values of the selected factor from the lower to the upper end of its range.
2. At each value, optimises with that factor Fixed. Other environmental and noise factors keep their settings in the panel, and held factors stay held. Each search starts from the previous solution.
3. For each numeric controlled factor that is not held, fits a polynomial in the environmental factor to the 13 best settings by least squares. The polynomial has degree 2 (constant, linear and squared terms). Terms that change the setting by less than a millionth of its variation over the range are dropped.

The results appear on the Adjustment law tab, which opens when the computation finishes:

| Part | Meaning |
|---|---|
| Formulas | One line per numeric controlled factor that is not held, in the form `Setting = a + b*Env + c*Env^2    (R² = value)`. Spaces and hyphens in names become underscores. |
| Plots | One plot per formula. The points are the best settings (`Optimum`). The dashed line is the fitted law (`Fitted law`). |
| Table | The 13 values of the environmental factor, the desirability reached, and the best setting of each free controlled factor. Categorical factors appear in the table only. |

A factor whose best setting does not change over the range is shown as `Setting = value    (independent of Env)`.

How to read a law:

- To use it, insert the measured value of the environmental factor in the formula and set the controlled factor to the result.
- `R²` is the share of the variation of the best settings that the formula explains. A value near 1 means the formula follows the table closely.
- The desirability column shows how well any setting can do at each condition. If it falls at one end of the range, no adjustment compensates for that condition.
- A law is valid only inside the range of the environmental factor.

Example, project `field-datacentre-cooling-log-data.sdoe`, adjustment on Outdoor wet-bulb (IT load Fixed at its default of 725):

```
Chilled_water_setpoint = 9.64053 + 0.947819*Outdoor_wet_bulb - 0.033403*Outdoor_wet_bulb^2    (R² = 0.7361)
CRAH_fan_speed = 64.8285 + 5.67024*Outdoor_wet_bulb - 0.198093*Outdoor_wet_bulb^2    (R² = 0.7287)

Outdoor wet-bulb  Desirability  Chilled-water setpoint  CRAH fan speed
0                 1.0000        7.6485                  57.986
1.8333            1.0000        10.549                  62.85
3.6667            0.9735        15.426                  100
11                0.8180        15.426                  100
22                0.7423        15.426                  100
```

Both laws have a low R². From a wet-bulb temperature of about 3.7 on, the best setting stays at the same point (setpoint 15.426, fan speed 100, the upper limit of the fan speed), and a polynomial cannot follow a setting that rises and then stays level. The table is the better guide.

The best setting can also move along the edge of the range or jump between regions when the model has more than one good optimum. Example, same project, adjustment on IT load (Outdoor wet-bulb Fixed at its default of 11):

```
Chilled_water_setpoint = 20.4497 - 0.0127901*IT_load + 8.81386e-6*IT_load^2    (R² = 0.2965)
CRAH_fan_speed = -878.226 + 2.68966*IT_load - 0.00185328*IT_load^2    (R² = 0.9100)

IT load  Desirability  Chilled-water setpoint  CRAH fan speed
550      0.8818        16                      50
666.67   0.8238        16                      94.227
725      0.8180        15.426                  100
841.67   0.9361        16                      65.353
900      0.9789        16                      50
```

The setpoint is at the upper limit of 16 for most loads and falls to about 15.4 only around 725 kW, so its law has an R² of 0.30. The fan law follows the table (R² = 0.91). Check the table and the plot before relying on a law with a low R².

## Next run

The Next run dialog is opened with the button Next run… on the Runs page. It suggests the settings of one more run for today's environmental conditions, or with **Expected improvement** proposes one or more runs for Bayesian optimisation. The suggestion can be added to the Runs sheet.

| Control | Meaning | Default |
|---|---|---|
| Environmental factor fields | Today's value of each environmental factor, with units. Absent when the project has no environmental factor. | Centre of the factor range. The values are kept until the project changes. |
| Most informative | Suggests the settings that improve the model most. | Selected |
| Best predicted | Suggests the settings with the best predicted outcome. | |
| Expected improvement | Proposes runs by Bayesian optimisation of one response (see [Expected improvement](#expected-improvement)), with the response (goal Maximize or Minimize) and the number of runs (1 to 20). Available when a response has one of these goals. | |
| Suggest | Computes the suggestion for the entered conditions. | |
| Add as planned run | Appends the suggestion to the Runs sheet. Shown after a suggestion exists. | |

The table lists every factor and its suggested value. Environmental factors are shown in muted colour, since they are the conditions that were entered. Factors made inactive by a condition show `—`. Below the table, the program lists the predicted value of every response with a 95% prediction interval. Changing an environmental value clears the suggestion.

### Most informative

The program selects the settings of the designed factors at which a new run would add the most information about the model. The criterion is the prediction variance at the candidate point `x`:

```
v(x) = x' (X'X + 0.001 I)^-1 x
```

`X` is the model matrix of all runs that are not excluded. `x` is the model row of the candidate. The small term `0.001 I` keeps the matrix invertible when there are few runs. The program picks the point with the largest `v(x)`. At that point the current runs give the least information about the response. The program searches 40 random starting points, with coordinate exchange over a grid of factor levels. The environmental factors are held at the entered values.

The model is the model of the first response in the project.

Prediction variance is also a design quality measure: see [designs.md](designs.md). The suggestion usually lies at an edge or corner of the factor region, away from the existing runs.

Example, heat pump project, Outdoor temperature -5, Solar irradiation 0.5:

```
A: Supply temperature   30
B: Fan speed            58
C: Preheat start        0.5
D: Outdoor temperature  -5
E: Solar irradiation    0.5
Electricity: 169.17 (95% PI 156.3 to 183.1)
Discomfort: 32.628 (95% PI 25.67 to 39.59)
```

The suggestion lies at the edge of the region (Supply temperature 30 and Preheat start 0.5, the lowest values). The predictions show that the run is for information, not for a good outcome.

### Best predicted

The program runs the desirability search for the entered conditions: every environmental factor is Fixed at the entered value, and the best solution is used. Hold factors, noise factor settings and the goals are those of the Optimize page. Goals must exist, as for Optimize.

Example, same conditions, with Fan speed held at 70 on the Optimize page:

```
A: Supply temperature   47.222
B: Fan speed            70
C: Preheat start        1.7529
D: Outdoor temperature  -5
E: Solar irradiation    0.5
Electricity: 245.8 (95% PI 228.9 to 264)
Discomfort: 4.3091 (95% PI -2.893 to 11.51)
```

The prediction interval is the interval for one new observation: it covers the model uncertainty at the point plus the residual variation of a single run. It is wider than the confidence interval of the mean. A negative lower limit for a quantity that cannot be negative shows that the model is not precise at that point.

### Expected improvement

Bayesian optimisation finds the best setting of an expensive experiment in few runs. A surrogate model predicts the response with an uncertainty, and each new run goes where the expected gain over the best run so far is largest: where the prediction is good (exploitation) or uncertain (exploration). After each run, the surrogate is refitted and the next run proposed.

**Surrogate.** The response's [Gaussian-process model](models.md#gaussian-process-models) when it has one; otherwise a Gaussian process with Matérn 5/2 correlation over the continuous and discrete designed factors of its model, fitted for the proposal.

**Criterion.** With the prediction μ(x) and its standard deviation σ(x), and the best value y* of the runs so far (largest for Maximize, smallest for Minimize), the expected improvement is

```
EI(x) = g Φ(g / σ) + σ φ(g / σ),   g = μ(x) - y*  (Maximize)  or  y* - μ(x)  (Minimize)
```

the mean of max(0, improvement) under the normal predictive distribution (Jones, Schonlau and Welch, 1998). The program maximises it over the decision space of the Optimize page (hold factors and constraints apply; environmental factors take the values entered in the dialog): 2000 random settings, the best 8 refined.

**Several runs.** For a batch, the runs are chosen one after another. Each chosen run joins the surrogate at its predicted mean, with the estimated parameters held, and counts as reached in y* ("kriging believer"), so that the next run goes elsewhere. A setting within 2 % of the correlation range (and 10⁻³ coded) of a run or an earlier proposal is not proposed: it adds almost no information, and the process cannot resolve it numerically. When the expected improvement becomes negligible (below 10⁻⁶ of the range of the response), the remaining runs of the batch go where the surrogate is least certain (largest predictive standard deviation), and a note gives the first such run.

**Surrogate.** Without a stored Gaussian-process model, the surrogate is fitted without a nugget; when the runs repeat factor settings (or that fit fails), it takes a nugget, and a note says so.

The table lists the proposed runs with the predicted response, its standard deviation and the expected improvement. **Add as planned runs** appends them with the point type `improvement`. When the expected improvement is nearly 0 everywhere, a note says so: the surrogate expects no better setting in the region.

**Example.** `chem-flow-reactor-bayesopt-data.sdoe`: 10 runs of a Sobol sequence gave a best yield of 85.7 %; six runs proposed one at a time by expected improvement (runs 11 to 16) reached 90.7 %, against a true maximum of 91 %.

### Added runs

Add as planned run appends a run with status `planned`. The point type is `sequential` for Most informative, `best` for Best predicted and `improvement` for Expected improvement. After the run is done, enter the responses on the Runs page. Repeat Suggest with the next set of conditions for sequential experimentation.

## Settings that persist

The settings of the Optimize page (mode, value, mean and SD of environmental and noise factors, and held values) are saved in the project file when Optimize or Compute is pressed. They apply to Optimize, the profiler, the simulation, the adjustment law and Best predicted. The settings of the Simulation tab (factor SDs, check boxes, runs) are saved when Simulate is pressed. Deleting a factor removes its settings. The page clears the result list, the profiler, the law and the simulation when another project is opened.
