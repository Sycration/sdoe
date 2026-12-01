# Exploring data

The Explore page shows the run data before any model is fitted: a summary of every column, the distribution of one column, box plots by group, a scatterplot matrix and correlations. These plots show data entry errors, outliers, skewed responses that need a transform, and factors that are correlated with each other (in observational data) before they affect a model.

Related pages: [setup and data](setup-and-data.md) for derived responses, selecting, sorting and recoding runs, and importing workbooks; [analysis](analysis.md) for the plots of a fitted model.

## Controls

| Control | Effect |
|---|---|
| Plot list | Summary, Distribution, Box plot, Scatterplot matrix or Correlation. |
| Column list | The column of a distribution or box plot. Box plots take numeric columns only. |
| by | The groups of a box plot: None (one box), a categorical factor (one box per level) or a numeric column with at most 12 distinct values. |
| Columns | The columns of the scatterplot matrix (2 to 8) and of the correlations (numeric columns, at least 2). |
| Condition field | Limits the plots to the runs that satisfy a condition, for example `Solvent = Ethanol` or `Temperature > 50 and Status = Done`. Empty: all runs. The syntax is the one of [selecting runs](setup-and-data.md#selecting-sorting-and-recoding-runs). |
| Excluded runs | Includes the runs with the status Excluded. Without it they are left out, as in the analysis. |

The columns are the factors (all roles, actual units) and the responses, including derived ones. Planned runs count where they have values: their factor settings appear in the factor plots, and they have no response values.

## Summary

One row per column:

| Column | Meaning |
|---|---|
| N | Runs with a value. |
| Missing | Runs without a value. A row with missing values is shown in the warning colour. |
| Mean, SD | Mean and standard deviation (n − 1 divisor) of a numeric column. |
| Min, Median, Max | Smallest, middle and largest value. |
| Levels | For a categorical column: the number of levels and the most frequent one with its count. |

## Distribution

For a numeric column, a histogram, a normal quantile plot and a table of statistics. For a categorical column, a bar chart of the runs per level and a table of counts and percentages, with the missing values in the last row.

- **Histogram**: classes of equal width on round numbers, about log₂ n + 1 classes (Sturges' rule). A value on a class boundary belongs to the class above it, except at the upper end of the last class.
- **Normal quantile plot**: the sorted values against the normal quantiles of the plotting positions (i − a) / (n + 1 − 2a), with a = 3/8 for n ≤ 10 and 1/2 otherwise (R's `qqnorm`). The dashed line passes through the lower and upper quartiles (R's `qqline`). Points along the line suggest a normal distribution; a curve suggests skewness, and points far off the line at the ends suggest outliers.

| Statistic | Definition |
|---|---|
| N, Missing | Runs with and without a value. |
| Mean, SD | Mean and standard deviation (n − 1 divisor). |
| SE of mean | SD / √n. |
| Min, Max | Extremes. |
| Lower quartile, Median, Upper quartile | Quantiles by R's default rule (type 7): the value at position 1 + (n − 1) p of the sorted values, interpolated linearly. |
| Skewness | Adjusted Fisher–Pearson coefficient G₁ = √(n(n − 1)) / (n − 2) · m₃ / m₂^1.5, with the central moments mₖ of the values. 0 for a symmetric distribution, positive for a long right tail. Needs n ≥ 3. |
| Excess kurtosis | G₂ = (n − 1) / ((n − 2)(n − 3)) · ((n + 1) g₂ + 6) with g₂ = m₄ / m₂² − 3. 0 for a normal distribution, positive for heavy tails. Needs n ≥ 4. |

A response that is strongly skewed, or whose spread grows with its level, often needs a transform ([models](models.md#response-transforms)).

## Box plot

One box per group. The box spans the lower to the upper quartile (type 7, as above) with a line at the median; the whiskers reach the most extreme values within 1.5 interquartile ranges of the box; points beyond the whiskers are drawn one by one. A dot marks the mean. The table lists N, mean, SD, extremes and quartiles of each group.

Groups with different medians suggest an effect of the grouping column; boxes of very different heights suggest that the variance depends on it ([variance models](analysis.md#variance-models)).

## Scatterplot matrix

A grid with one row and one column per chosen column. The plot in row i and column j shows column j across and column i up, from the runs where both have values. Categorical columns are placed at their level positions. The diagonal holds the histogram (level counts for a categorical column) drawn on the column's own scale, with the tallest class at 90 % of the axis. Tick labels are on the left column and the bottom row.

In a designed experiment the factor-by-factor plots show the design points; in observational data they show which combinations occurred and whether two factors moved together. The factor-by-response plots show trends and curvature.

## Correlation

A heat map of the Pearson correlations r of the chosen numeric columns, from blue (−1) through neutral (0) to red (+1), with the value in each cell, and a table of every pair: N (runs where both have values), r and the p-value of the test of r = 0 (t = r √((n − 2) / (1 − r²)) on n − 2 degrees of freedom, as R's `cor.test`). Pairs with p < 0.05 are shown in bold.

In an orthogonal design the correlations between factors are 0. Large correlations between factors in observational data mean that their effects cannot be separated well ([variance inflation factors](analysis.md#vif)).

## Worked example

Open `examples/chem-extraction-explore-data.sdoe`: an extraction of a plant active with the factors Temperature, Time, Solvent ratio and Solvent (Ethanol, Acetone, Ethyl acetate), the responses Extract mass and Purity, and the derived response Active recovered = `"Extract mass" * Purity * 10` (mg from 10 g of plant material). Two purity samples were lost and one run is excluded (spilled).

1. **Summary**: 25 runs count (run 12 is excluded). Purity and Active recovered have 2 missing values each, shown in the warning colour: the derived response is missing wherever an input is.
2. **Distribution** of Purity: 23 values from 47.7 to 81.1 %, mean 62.3 %, median 61.4 %. The points of the normal quantile plot follow the line (skewness 0.21): no transform is needed.
3. **Box plot** of Purity by Solvent: medians 58 % (Ethanol), 63.6 % (Acetone) and 70 % (Ethyl acetate). Ethyl acetate gives the purest extract. The box plot of Extract mass by Solvent shows the opposite order (medians 1.87, 1.56 and 0.88 g) with larger differences, so Active recovered, their product, is highest with ethanol (median 947 mg) and lowest with ethyl acetate (596 mg).
4. **Correlation** of Temperature, Time, Solvent ratio, Extract mass, Purity and Active recovered: the factors are uncorrelated with each other (0 or 0.11: the I-optimal design is nearly orthogonal); Purity falls with temperature (r = −0.63, p = 0.0013); Extract mass and Purity are strongly negatively correlated (r = −0.86): conditions that extract more material also extract more impurities.
5. Enter `Solvent = 'Ethyl acetate'` in the condition field to see the same plots for the ethyl acetate runs only.

The Analysis page then fits the models; the stored models are quadratic models reduced by stepwise AICc.

## Engine commands

`explore.columns`, `explore.summary` and `explore.plot` ([API.md](../API.md#exploration)).
