# sdoe user documentation

These pages describe the features of the sdoe application: every option, what
each statistical quantity means, and worked examples. For building the program
see the [README](../README.md); for the engine's JSON interface see
[API.md](../API.md).

In the application, **Help > Documentation** (F1) opens these pages. The
search field finds the sections that contain every word of the query; words
match at the start of a word, regardless of case. Enter opens the first
result, the arrow keys move through the results, and the Back and Forward keys
of the platform (Alt+Left and Alt+Right on Linux and Windows) go back and
forward.

| Page | Contents |
|---|---|
| [Setup and data](setup-and-data.md) | Projects, factors and their roles, conditional factors, constraints, responses and derived responses, data entry, selecting, sorting and recoding runs, import (CSV, Excel) and export, reports (PDF, Word, HTML), R and Python scripts, command log and scripts |
| [Exploring data](explore.md) | Column summary, distributions, box plots, scatterplot matrix and correlations before modelling |
| [Designs](designs.md) | Every design type and its options, design evaluation, choosing a design |
| [Models](models.md) | Formula language, coding, transforms, distributions (generalised linear models), random effects, model selection, equations |
| [Analysis](analysis.md) | ANOVA, fit statistics, coefficients, generalised linear and mixed models, diagnostics, screening, canonical analysis, plots, signal-to-noise |
| [Optimisation](optimisation.md) | Desirability, uncertainty at a solution (probability of meeting the goals, simulation), environmental and robust optimisation, adjustment law, next run, confirmation runs |
| [Quality tools](quality.md) | Process capability, control charts, gauge R&R, gauge bias and linearity, life data with censoring, tolerance intervals, equivalence tests |

## Workflow

A typical study passes through the pages of the application in order:

1. **Setup**: define the factors and responses.
2. **Design**: generate the runs.
3. **Runs**: carry out the experiment and enter the measured responses.
4. **Explore**: look at the data: distributions, outliers and relations.
5. **Analysis**: fit and refine a model for each response.
6. **Optimize**: find the factor settings that best meet the goals for all
   responses, then confirm them with new runs.

The **Quality** page serves the work around an experiment: the capability and
stability of the process before and after it, the measurement system that the
responses rely on, life tests, and tolerance and equivalence claims.

Data from earlier experiments or from production records can enter at step 3
through import of CSV files or Excel workbooks, without a generated design.
