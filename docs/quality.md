# Quality tools

The Quality page holds the statistical tools that quality and reliability work uses next to designed experiments: process capability, control charts, measurement systems analysis (gauge R&R, bias and linearity), life data with censored units, tolerance intervals and equivalence tests. Each tool works on columns of the Runs sheet, so the data can come from a generated design (a gauge study is a full factorial of parts and operators; an accelerated life test is a factorial of stresses), from data entry, or from an import of production records.

Related pages: [setup and data](setup-and-data.md) for entering and importing runs and for factor roles; [exploring data](explore.md) for distributions and normal quantile plots, which the normal-theory tools here assume.

- [Controls](#controls)
- [Process capability](#process-capability)
- [Control charts](#control-charts)
- [Gauge R&R](#gauge-rr)
- [Gauge bias and linearity](#gauge-bias-and-linearity)
- [Life data](#life-data)
- [Tolerance intervals](#tolerance-intervals)
- [Equivalence tests](#equivalence-tests)
- [Worked examples](#worked-examples)

## Controls

| Control | Effect |
|---|---|
| Analysis list | Process capability, Control chart, Gauge R&R, Gauge bias and linearity, Life data, Tolerance interval or Equivalence test. |
| Condition field | Limits the analysis to the runs that satisfy a condition, for example `Line = 2` or `Load == 4` ([syntax](setup-and-data.md#selecting-sorting-and-recoding-runs)). Empty: all runs. |
| Excluded runs | Includes the runs with the status Excluded. |
| Options | The options of the analysis, described in its section. The page keeps the options of each analysis while the project is open. |

The runs are taken in **run order**, which matters for control charts and for subgroups of consecutive runs. A run without a value in a column the analysis needs is left out. The column lists show the factors (actual units) and the responses; the defaults are guessed from the column names (for example a factor named Part or Operator, a response named Reference or Status).

## Process capability

Capability compares the spread of a characteristic with its specification limits.

| Option | Meaning |
|---|---|
| Column | The measured characteristic. |
| Lower, Upper specification limit | LSL and USL. At least one is needed; a blank limit gives a one-sided analysis. |
| Target | T, for Cpm. Blank: the middle of the limits (none for one limit). |
| Subgroups | A column whose values form rational subgroups (for example a Subgroup or Hour column), or **Consecutive runs** with a **Subgroup size** (1 for individual values). |
| Within-subgroup SD | Average range, Average standard deviation or Pooled standard deviation. |
| Confidence level | Of the intervals of the indices. |

**Standard deviations.** The *within* SD σ_w measures the short-term variation inside the subgroups, as qcc:

| Estimate | σ_w |
|---|---|
| Average range | the mean over the subgroups of R_i / d₂(n_i) (subgroups of up to 25) |
| Average standard deviation | the mean of S_i / c₄(n_i) |
| Pooled standard deviation | √(Σ (n_i − 1) S_i² / Σ (n_i − 1)) / c₄(Σ (n_i − 1) + 1) |
| Individual values | the average moving range MR̄ / d₂(2), MR̄ / 1.128 |

d₂(n) is the mean range of n standard normal values (to three decimals, as published), d₃(n) its standard deviation, and c₄(n) = √(2 / (n − 1)) Γ(n/2) / Γ((n − 1)/2). The *overall* SD σ_o is the standard deviation of all values; it includes shifts between subgroups.

**Indices**, with the mean x̄ of all values:

| Index | Formula | Interval |
|---|---|---|
| Cp | (USL − LSL) / 6σ_w | Cp √(χ²_{α/2, n−1} / (n − 1)) to Cp √(χ²_{1−α/2, n−1} / (n − 1)) |
| CPL, CPU | (x̄ − LSL) / 3σ_w, (USL − x̄) / 3σ_w | Bissell: C (1 ± z_{1−α/2} √(1/(9n C²) + 1/(2(n − 1)))) |
| Cpk | min(CPL, CPU) | Bissell, as above |
| Cpm | Cp / √(1 + ((x̄ − T)/σ_w)²) | Boyles: chi-square with ν = n (1 + d²) / (1 + 2d²), d = (x̄ − T)/σ_w |
| Pp, PPL, PPU, Ppk | as Cp, CPL, CPU, Cpk with σ_o | as above |

The C indices describe the capability of the process when only the within-subgroup variation is present; the P indices the performance that the data show. Ppk far below Cpk means that the mean or the spread moves between subgroups: a control chart shows when.

**Out of specification**: observed fractions below LSL and above USL, and the fractions expected from normal distributions with σ_w and σ_o, in parts per million.

The plot is a histogram of the values with the normal curves of both SDs and the limits. The indices assume a normal distribution; check it with the [normal quantile plot](explore.md#distribution) first. A common requirement is Cpk ≥ 1.33 (63 ppm out of specification for a centred process); 1.67 for safety characteristics.

## Control charts

A control chart plots a statistic per subgroup in time order with a centre line and control limits at ±3 standard errors. Points outside the limits, or unusual patterns, are signals of special causes.

| Chart | Data | Statistic | Centre and limits |
|---|---|---|---|
| X̄ and R | subgroups | means; ranges | x̄̄ ± 3σ_w/√n_i with σ_w from the ranges; R̄ (weighted by n_i) ± 3 d₃(n_i) σ_w, at least 0 |
| X̄ and S | subgroups | means; standard deviations | σ_w from S/c₄; S̄ ± 3σ_w √(1 − c₄²) |
| Individuals and moving range | one value per run | values; \|x_i − x_{i−1}\| | x̄ ± 3 MR̄/1.128; MR̄ + 3 d₃(2) σ_w |
| p | counts of nonconforming units, sample sizes n_i | d_i / n_i | p̄ = Σd/Σn; p̄ ± 3√(p̄(1 − p̄)/n_i), within [0, 1] |
| np | as p | d_i | n_i p̄ ± 3√(n_i p̄ (1 − p̄)) |
| c | counts of nonconformities, equal opportunity | c_i | c̄ ± 3√c̄, at least 0 |
| u | counts and units inspected n_i | c_i / n_i | ū ± 3√(ū/n_i), at least 0 |
| EWMA | subgroups or values | z_i = λ x̄_i + (1 − λ) z_{i−1}, z₀ = centre | ± 3 (σ_w/√n_i) √(λ/(2 − λ) (1 − (1 − λ)^{2i})) |
| CUSUM | subgroups or values | C⁺_i = max(0, C⁺_{i−1} + z_i − k), C⁻ likewise, z_i the standardised mean | decision interval ±h |

The limits follow qcc. With subgroups of different sizes the limits of X̄, R, S, p, np and u step with n_i. The EWMA (λ = 0.2 by default) and the CUSUM (k = shift / 2 with the shift to detect in standard errors, h = 5) detect small sustained shifts sooner than the Shewhart charts.

| Option | Meaning |
|---|---|
| Subgroups, Subgroup size | As for capability (X̄, EWMA, CUSUM). The individuals chart takes one value per run. |
| Sample size | For p, np and u: a column with the sample size of each run, or **Constant** with **Units per run**. The column holds the count. |
| Limits from first | Phase I: the centre lines and limits come from the first k subgroups only, and the later subgroups (phase II, marked by a dashed line) are checked against them. 0: all subgroups. |
| Tests | Limits and runs of 7 (as qcc), Western Electric, or Nelson. |

**Tests** for special causes, with σ the distance from the centre line to the upper limit divided by 3:

| Test | Limits and runs of 7 | Western Electric | Nelson |
|---|---|---|---|
| A point beyond the limits | 1 | 1 | 1 |
| Points in a row on one side of the centre line | 7 | 8 | 9 |
| 2 of 3 points beyond 2σ on one side | | ✓ | ✓ |
| 4 of 5 points beyond 1σ on one side | | ✓ | ✓ |
| 6 points in a row increasing or decreasing | | | ✓ |
| 14 points in a row alternating up and down | | | ✓ |
| 15 points in a row within 1σ (stratification) | | | ✓ |
| 8 points in a row beyond 1σ on either side (mixture) | | | ✓ |

A test marks the point that completes the pattern (and each later point that continues it); a point on the centre line ends a run. The Signals table lists each marked point with the tests it fails, in the warning colour. EWMA and CUSUM points are marked when beyond their limits.

## Gauge R&R

A gauge repeatability and reproducibility study measures how much of the observed variation comes from the measurement system. Parts that span the process range are measured repeatedly by several operators (or instruments, or laboratories). Plan it on the Design page as a full factorial of Part and Operator with replicates, randomised.

| Option | Meaning |
|---|---|
| Measurement, Part, Operator | The columns. Operator None: repeatability and parts only. |
| Study | **Crossed**: every operator measures every part. **Nested**: each operator measures parts of their own (destructive tests); part labels must differ between operators. |
| Tolerance | USL − LSL, for % Tolerance. Blank: none. |
| Study variation | The number of standard deviations of the study variation: 6 (AIAG 4th edition) or 5.15. |
| Remove interaction above p | Crossed study: the part × operator interaction joins the repeatability when its p-value is above this value (AIAG: 0.25); 0 keeps it. |

The study must be **balanced**: every part–operator cell holds the same number r ≥ 2 of measurements.

**ANOVA method** (AIAG MSA). For p parts, o operators and r repeats, the mean squares give the variance components; negative estimates are set to 0:

| Component | Crossed, with interaction | Crossed, pooled | Nested |
|---|---|---|---|
| Repeatability σ²_e | MS_E | MS_E (pooled) | MS_E |
| Part × operator | (MS_PO − MS_E) / r | — | — |
| Operator | (MS_O − MS_PO) / (p r) | (MS_O − MS_E) / (p r) | (MS_O − MS_P(O)) / (p r) |
| Part | (MS_P − MS_PO) / (o r) | (MS_P − MS_E) / (o r) | (MS_P(O) − MS_E) / r |

The F tests of parts and operators use the interaction mean square while the interaction is in the model (crossed), the parts-within-operators mean square for operators (nested), and the repeatability otherwise. Reproducibility = operator + part × operator; gauge R&R = repeatability + reproducibility; total = gauge R&R + part-to-part.

| Column | Meaning |
|---|---|
| Variance, SD | The component and its square root. |
| % Contribution | Variance / total variance. |
| Study variation | Study variation multiplier × SD. |
| % Study variation | SD / total SD. These do not add up to 100 %. |
| % Tolerance | Study variation / tolerance. |

The **number of distinct categories** is ⌊√2 σ_part / σ_R&R⌋: the number of groups of parts that the measurements can tell apart. AIAG guidance: gauge R&R below 10 % of the study variation (or the tolerance) is acceptable, 10 to 30 % may be acceptable depending on the application, above 30 % is not; at least 5 distinct categories.

Plots: the components as bars; the measurements by part and by operator with the means; the part × operator means, one line per operator (crossing lines show an interaction).

## Gauge bias and linearity

Reference parts with known values (from a better instrument) are measured several times. The **bias** of each measurement is measurement − reference.

| Option | Meaning |
|---|---|
| Measurement, Reference value | The columns. |
| Process variation | 6 σ of the process (or the tolerance), for % bias and % linearity. Blank: none. |
| Confidence level | Of the band around the line. |

The Bias table gives, for each reference value and for all measurements, the average bias, its SD, % bias (|bias| / process variation) and the t test of bias = 0. The Linearity table gives the least-squares line of bias on reference value with t tests: a slope different from 0 means that the bias changes over the range. Linearity = |slope| × process variation. The plot shows the biases, their averages per reference value and the line with its confidence band.

## Life data

Life data analysis fits a distribution to times to failure when some units have not failed by the end of the test (**right-censored** units). With factor terms it fits an accelerated life model: the factors stretch or shrink the time scale.

| Option | Meaning |
|---|---|
| Time | Time, cycles or distance to failure, or to the end of the test for a censored unit; positive. |
| Status | A column with 1 for a failure and 0 for a censored unit. All failures: every unit failed. |
| Distribution | Weibull, lognormal, log-logistic or exponential. |
| Terms | Factor terms in the [formula language](models.md#formula-language), such as `A + B` or `A + A^2`, in coded units. Blank: one distribution for all units. |
| Percentiles | Percentages failed for the table of percentiles, such as 10 (the B10 life) and 50 (the median). |
| Reliability at | Times for the table of reliabilities. |
| Confidence level | Of all intervals. |

**Model**, as R's `survival::survreg`: log T = x′β + σ W, where x holds the intercept and the model columns, and W is standard smallest extreme value (Weibull; exponential with σ = 1), normal (lognormal) or logistic (log-logistic). The parameters (β, log σ) are maximum likelihood estimates; failures contribute the density and censored units the survival function. The log-likelihood is on the time scale (with the Jacobian of log t), as survreg reports it. Their covariance is the inverse of the observed information.

**Tables.**

| Table | Contents |
|---|---|
| Fit | Units, failures, log-likelihood, AIC = −2 log L + 2k; with terms, the likelihood-ratio χ² of the terms against one distribution, its df and p. |
| Parameters (log time) | β and log σ with SE, z test and Wald interval. A coefficient is the change of the log of every percentile per coded unit. |
| Weibull parameters | Without terms: shape β = 1/σ and scale η = exp(β₀) (the 63.2 % life). Lognormal and log-logistic: location, scale and median; exponential: mean life and failure rate. |
| Percentiles | t_p = exp(x′β + σ w_p) with w_p the p quantile of W, and the interval exp(log t_p ± z SE), SE from the delta method. With terms: at each distinct factor setting in the data. |
| Reliability | R(t) = 1 − F_W(z), z = (log t − x′β)/σ, with the interval from z ± z_{1−α/2} SE(z). |

**Probability plot.** The x axis is the time on a log scale; the y axis is the percentage failed on the scale of W (Weibull paper for Weibull, normal probability paper for lognormal), so that a fitted distribution is a straight line. The points are the failures at Johnson's adjusted ranks with Benard's approximation (rank − 0.3)/(n + 0.4), which account for censored units; censored units have no points. With terms, each factor setting has its own points and line; without terms, the band is the pointwise confidence interval. The dashed line of a Weibull plot marks 63.2 %, where the line crosses at the scale η.

At least one failure, and as many failures as parameters, are needed.

## Tolerance intervals

A tolerance interval contains at least a proportion p of the population with confidence γ (for example 90 % of all units with 95 % confidence), unlike a confidence interval, which contains the mean.

| Option | Meaning |
|---|---|
| Method | Normal, or Distribution-free. |
| Interval | Two-sided, Lower bound or Upper bound. |
| Proportion covered | p. |
| Confidence level | γ. |

**Normal**: x̄ ± k s with exact factors k (as the tolerance package with method EXACT). One-sided: k = t′_{γ}(n − 1, z_p √n) / √n with the noncentral t quantile. Two-sided: k solves Odeh's equation √(2n/π) ∫₀^∞ P(χ²_{n−1} > (n − 1) r(z)² / k²) e^{−n z²/2} dz = γ, where Φ(z + r) − Φ(z − r) = p. For n = 10, p = 0.90 and γ = 0.95, k = 2.856 (two-sided) and 2.355 (one-sided).

**Distribution-free**: order statistics. The two-sided interval (x₍ᵣ₎, x₍ₙ₊₁₋ᵣ₎) covers a proportion with a Beta(n − 2r + 1, 2r) distribution, so its confidence is 1 − I_p(n − 2r + 1, 2r); the largest r with enough confidence is taken. A one-sided bound x₍ᵣ₎ has confidence I_{1−p}(r, n − r + 1). When even the extreme values do not reach γ, the table shows the confidence they reach, in the warning colour; for p = 0.90 and γ = 0.95, two-sided intervals need n ≥ 46.

## Equivalence tests

An equivalence test shows that a mean, or the difference of two means, lies within margins: the opposite claim of a significance test. Two one-sided t tests (TOST) test H₀: difference ≤ lower margin and H₀: difference ≥ upper margin; equivalence is shown when both reject at α, which is the same as the 1 − 2α confidence interval lying inside the margins.

| Option | Meaning |
|---|---|
| Column | The values. |
| Groups | None: the mean against **Target**. A column with two values (a categorical factor, or a condition that keeps two values): the difference of the second group from the first (in the order of the levels). |
| Lower, Upper margin | The equivalence margins of the difference, such as −3 and 3. |
| Significance level | α of each one-sided test (0.05: a 90 % interval). |
| Variances | Unequal (Welch's df) or equal (pooled). |

The table lists the estimate, its SE and df, the 1 − 2α interval, and the t statistics and p-values of both tests. The plot shows the interval and the estimate between the margins.

## Worked examples

### Shaft diameter: capability and control

Open `examples/mfg-shaft-capability-data.sdoe`: 25 hourly subgroups of 5 shafts, bearing seat 25.00 ± 0.03 mm.

1. **Process capability** of Diameter, Subgroups Subgroup, limits 24.97 and 25.03: mean 25.0048 mm, σ_w 0.0053 and σ_o 0.0059 mm; Cp 1.89, Cpk 1.59 (95 %: 1.38 to 1.79), Ppk 1.43. Pp below Cp shows variation between subgroups.
2. **Control chart** X̄ and R by Subgroup, tests Western Electric: the R chart is in control; the X̄ chart marks subgroups 20, 23 and 25 (2 of 3 beyond 2σ, 4 of 5 beyond 1σ) after a rise of the mean.
3. **Limits from first** 18 (the period before the tool change): centre 25.003, limits 24.9957 to 25.0104. Subgroups 20, 23 and 25 fall above the upper limit, and every subgroup from 20 on fails a test. With the condition `A <= 18`, the capability of the stable period is Cpk 1.64 (Ppk 1.68).
4. **EWMA** by Subgroup: the EWMA lies below its lower limit at subgroups 17 and 18 (the centre line includes the later, higher subgroups) and above its upper limit at subgroup 25.

### Caliper: gauge R&R, bias and linearity

Open `examples/mfg-caliper-msa-data.sdoe`: 10 parts, 3 operators (Ana, Ben, Chloé), 3 measurements each in random order; reference values from a coordinate measuring machine; tolerance 0.4 mm.

1. **Gauge R&R** of Diameter by Part and Operator, crossed, tolerance 0.4: the interaction is significant (p = 0.0014) and stays in the model. Repeatability SD 0.0070 mm, reproducibility 0.0150 mm (mostly the operators: Ben reads 0.015 mm high); gauge R&R 17 % of the study variation and 24.8 % of the tolerance, 8 distinct categories: acceptable with reservations, and operator training would cut the reproducibility.
2. **Gauge bias and linearity** of Diameter against Reference, process variation 0.4: average bias +0.0063 mm (p < 0.0001); the slope of the bias line, 0.034 per mm, is not significant at 5 % (p = 0.051) over this narrow range.

### Bearing life: accelerated test

Open `examples/mfg-bearing-life-data.sdoe`: 48 bearings at loads of 2, 4 and 6 kN with two lubricants, stopped at 3000 h; 29 failed and 19 were censored.

1. **Life data** of Life with Status, Weibull, terms `A + B`: likelihood-ratio χ² 23.3 on 2 df (p < 0.0001). Load shortens the life (coefficient −0.556 per 2 kN, p = 0.0001), the lubricant difference is not significant (p = 0.22); shape 1/exp(−0.663) = 1.94. B10 life at 4 kN with mineral oil: 871 h (95 %: 576 to 1318 h).
2. Distribution lognormal: log-likelihood −249.89 against −250.27 for the Weibull, a negligible difference; the Weibull fits the wear-out mechanism.
3. Terms blank and the condition `A == 4`: 16 bearings, 12 failures; shape β 1.84 (1.15 to 2.93), η 2337 h; R(1000 h) 0.81 (0.59 to 0.92).

### Assay transfer: equivalence and tolerance interval

Open `examples/bio-assay-transfer-data.sdoe`: 12 potency results at each of two sites from one lot.

1. **Equivalence test** of Potency by Site, margins −3 and 3: difference Receiving − Sending 1.63 % (90 %: 0.52 to 2.73 %), p = 0.022: the sites are equivalent.
2. **Tolerance interval**: 95.8 to 103.6 % holds 90 % of results with 95 % confidence (k = 2.232), inside the release limits 90 to 110 %. The distribution-free interval would need at least 46 results; with 24, the range (96.7, 103.4) has 70.8 % confidence.

## Engine commands

`quality.kinds`, `quality.options` and `quality.run` ([API.md](../API.md#quality-tools)).
