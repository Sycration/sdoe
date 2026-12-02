import io
import math
import warnings

import numpy as np
import pandas as pd
import scipy.special as sp
import scipy.stats as st
from scipy import integrate, optimize
import statsmodels.api as sm

warnings.filterwarnings("ignore")
pd.set_option("display.width", 120)
pd.set_option("display.max_columns", 20)


# Coding ----------------------------------------------------------------------

def effect(x, levels, name):
    """Effect (sum-to-zero) coding: one column per level except the last,
    which is -1 in every column; NaN for missing or unknown values."""
    x = x.astype(object)
    known = x.isin(levels).to_numpy()
    out = {}
    for lev in levels[:-1]:
        col = np.where(x == lev, 1.0, np.where(x == levels[-1], -1.0, 0.0))
        col[~known] = np.nan
        out[f"{name}[{lev}]"] = col
    return pd.DataFrame(out, index=x.index)


def applies(x, active):
    """0 where the factor does not apply, NaN where that is unknown."""
    x = x.copy()
    off = active == 0
    unknown = np.isnan(active)
    if isinstance(x, pd.DataFrame):
        x.loc[off, :] = 0.0
        x.loc[unknown, :] = np.nan
    else:
        x[off] = 0.0
        x[unknown] = np.nan
    return x


def test(x, op, value):
    """A comparison as 1/0, NaN where the value is missing."""
    v = x.to_numpy(dtype=float) if op not in ("in", "not in") else None
    if op == "in":
        r = x.isin(value).to_numpy().astype(float)
    elif op == "not in":
        r = (~x.isin(value)).to_numpy().astype(float)
    elif op == "<":
        r = (v < value).astype(float)
    elif op == "<=":
        r = (v <= value).astype(float)
    elif op == ">":
        r = (v > value).astype(float)
    else:
        r = (v >= value).astype(float)
    r[x.isna().to_numpy()] = np.nan
    return r


def within(parent_active, t):
    """The test where the parent applies, 0 where it does not, NaN where
    that is unknown."""
    return np.where(parent_active == 1, t, np.where(np.isnan(parent_active), np.nan, 0.0))


def matrix(columns, d):
    """Model matrix: each column is a product of coded columns to powers."""
    X = np.ones((len(d), len(columns)))
    for j, (_, parts) in enumerate(columns):
        for v, pw in parts:
            X[:, j] *= d[v].to_numpy(dtype=float) ** pw
    return X


def estimable(X, tol=1e-7):
    """Columns that are not linear combinations of the columns before them
    (as the pivoting QR decomposition of R's lm() keeps them)."""
    keep = []
    for j in range(X.shape[1]):
        v = X[:, j]
        n0 = np.linalg.norm(v)
        if n0 == 0:
            continue
        if keep:
            B = X[:, keep]
            v = v - B @ np.linalg.lstsq(B, v, rcond=None)[0]
        if np.linalg.norm(v) > tol * n0:
            keep.append(j)
    return keep


def complete(*arrays):
    ok = np.ones(len(arrays[0]), dtype=bool)
    for a in arrays:
        a = np.asarray(a, dtype=float)
        ok &= np.all(np.isfinite(a.reshape(len(a), -1)), axis=1)
    return ok


class Model:
    """A model of one response: `columns` are (name, [(coded column,
    power)]) pairs, `terms` (label, [column names]) pairs."""

    def __init__(self, y, columns, terms, forward=None, inverse=None, mixture=(), random=(),
                 zcolumns=None, zterms=None, family=None, link=None, trials=None, quasi=False):
        self.y = y
        self.columns = columns
        self.terms = terms
        self.forward = forward or (lambda v: v)
        self.inverse = inverse or (lambda v: v)
        self.mixture = list(mixture)
        self.random = list(random)
        self.zcolumns = zcolumns
        self.zterms = zterms
        self.family = family
        self.link = link
        self.trials = trials
        self.quasi = quasi
        self.names = [c[0] for c in columns]

    def term_cols(self, label):
        cols = dict(self.terms)[label]
        return [self.names.index(c) for c in cols]


def show(title, table):
    print(f"\n{title}")
    if isinstance(table, dict):
        table = pd.Series(table, dtype=float)
    with pd.option_context("display.float_format", lambda v: f"{v:.6g}"):
        print(table.to_string(na_rep=""))


# Prediction errors -------------------------------------------------------------

def validate(fitter, d, y_obs, folds, coded, status, observe):
    """Errors of predicting runs that a fit did not see: cross-validation
    with the folds `folds["loo"]` and `folds["kfold"]` (one per run, NaN for
    runs the fit leaves out), each fold refitted without its runs, and the
    runs with status Validation and Test predicted by the fit. `fitter`
    fits a data frame and gives (number of estimated coefficients,
    predictor); `observe` gives the observed responses of a data frame."""
    rows = d.index.to_numpy()
    loo = np.asarray(folds["loo"], dtype=float)
    ok = np.isfinite(loo[rows])
    d = d[ok]
    y = y_obs[ok]
    rows = rows[ok]
    n_full, pred_full = fitter(d)
    out = {}

    def cv(f):
        p = np.full(len(d), np.nan)
        for k in np.unique(f):
            try:
                n, pr = fitter(d[f != k])
            except Exception:
                return np.nan
            if n < n_full:
                return np.nan
            p[f == k] = pr(d[f == k])
        return math.sqrt(np.mean((y - p) ** 2))

    out["cv_loo"] = cv(loo[rows])
    if folds.get("kfold") is not None:
        out["cv_kfold"] = cv(np.asarray(folds["kfold"], dtype=float)[rows])
    for s in ("Validation", "Test"):
        nd = coded[status == s]
        if len(nd) == 0:
            continue
        o = observe(nd)
        with np.errstate(all="ignore"):
            p = pred_full(nd)
        good = np.isfinite(o) & np.isfinite(p)
        if not good.any():
            continue
        o, p = o[good], p[good]
        key = s.lower()
        out[f"{key}_n"] = float(len(o))
        out[f"{key}_rmse"] = math.sqrt(np.mean((o - p) ** 2))
        out[f"{key}_r2"] = 1 - np.sum((o - p) ** 2) / np.sum((o - o.mean()) ** 2)
    return out


def goal_prob(inverse, loc, s, df, goal):
    """Probability that a new run lies within the limits `goal` when its
    transformed response is loc + s T with df degrees of freedom (normal
    for df = inf) and `inverse` gives the response."""
    dist = st.norm if not np.isfinite(df) else st.t(df)
    z = np.unique(np.concatenate([loc + s * dist.ppf(np.linspace(1e-9, 1 - 1e-9, 20001)), [0.0]]))

    def inv(v):
        with np.errstate(all="ignore"):
            return np.asarray(inverse(np.asarray(v, dtype=float)), dtype=float)

    def inside(v):
        yv = inv(v)
        return np.isfinite(yv) & (yv >= goal[0]) & (yv <= goal[1])

    ins = inside(z)
    cuts = []
    for i in np.nonzero(ins[1:] != ins[:-1])[0]:
        a, b = z[i], z[i + 1]
        cut = 0.0 if a == 0 or b == 0 else (a + b) / 2
        a1 = b * 1e-12 if a == 0 else a
        b1 = a * 1e-12 if b == 0 else b
        for lim in [g for g in goal if np.isfinite(g)]:
            g = lambda x: float(inv(x)) - lim
            ga, gb = g(a1), g(b1)
            if np.isfinite(ga) and np.isfinite(gb) and np.sign(ga) != np.sign(gb):
                cut = optimize.brentq(g, a1, b1, xtol=1e-14 * max(1, abs(a1), abs(b1)), rtol=1e-15, maxiter=500)
        cuts.append(cut)
    ends = np.array([-np.inf] + cuts + [np.inf])
    F = lambda x: dist.cdf((x - loc) / s)
    pieces = np.arange(1, len(ends))
    take = pieces % 2 == 1 if ins[0] else pieces % 2 == 0
    return float(np.sum(F(ends[1:][take]) - F(ends[:-1][take])))


def vif(X, names):
    out = np.full(len(names), np.nan)
    idx = [j for j, n in enumerate(names) if n != "(Intercept)"]
    if not idx or X.shape[0] <= 1:
        return out
    Xk = X[:, idx]
    if "(Intercept)" in names:
        Xk = Xk - Xk.mean(axis=0)
    G = Xk.T @ Xk
    try:
        out[idx] = np.diag(np.linalg.inv(G)) * np.diag(G)
    except np.linalg.LinAlgError:
        pass
    return out


def lstsq_sse(X, y):
    if X.shape[1] == 0:
        return float(y @ y), 0
    b, _, rank, _ = np.linalg.lstsq(X, y, rcond=None)
    r = y - X @ b
    return float(r @ r), int(np.linalg.matrix_rank(X))


# Linear models -----------------------------------------------------------------

def analyse(m, d, at, coded, status, points=None, pole=False, odd=False, goal=None, folds=None):
    """Statistics, analysis of variance and coefficients of a least-squares
    fit (statsmodels OLS) as sdoe reports them; see the R script's analyse()."""
    X = matrix(m.columns, d)
    with np.errstate(all="ignore"):
        y = m.forward(d[m.y].to_numpy(dtype=float))
    ok = complete(X, y)
    d, X, y = d[ok], X[ok], y[ok]
    keep = estimable(X)
    names = [m.names[j] for j in keep]
    Xk = X[:, keep]
    fit = sm.OLS(y, Xk).fit()
    n, p = Xk.shape
    df = n - p
    e = fit.resid
    q, _ = np.linalg.qr(Xk)
    h = np.sum(q ** 2, axis=1)
    sse = float(e @ e)
    sst = float(np.sum((y - y.mean()) ** 2))
    mse = sse / df if df > 0 else np.nan
    press = float(np.sum((e / (1 - h)) ** 2)) if np.all(1 - h >= 1e-10) else np.nan
    k = p + 1
    floor = 1e-24 * float(y @ y)
    ll = n * math.log(sse / n) if sse > floor else n * math.log(floor / n)
    fitted = fit.fittedvalues
    stats = {
        "runs": n,
        "sd": math.sqrt(mse) if df > 0 else np.nan,
        "mean": y.mean(),
        "cv": 100 * math.sqrt(mse) / abs(y.mean()) if df > 0 else np.nan,
        "r2": 1 - sse / sst,
        "adj_r2": 1 - mse / (sst / (n - 1)),
        "pred_r2": 1 - press / sst,
        "adeq_precision": (fitted.max() - fitted.min()) / math.sqrt(p * mse / n) if df > 0 else np.nan,
        "press": press,
        "aicc": ll + 2 * k + 2 * k * (k + 1) / (n - k - 1) if n - k - 1 > 0 else np.nan,
        "bic": ll + k * math.log(n) if df > 0 else np.nan,
    }

    def fitter(sub):
        Xs = matrix(m.columns, sub)[:, keep]
        ys = m.forward(sub[m.y].to_numpy(dtype=float))
        ks = estimable(Xs)
        b = np.full(len(keep), 0.0)
        b[ks] = np.linalg.lstsq(Xs[:, ks], ys, rcond=None)[0]
        return len(ks), lambda nd: m.inverse(matrix(m.columns, nd)[:, keep] @ b)

    if folds is not None:
        observe = lambda nd: nd[m.y].to_numpy(dtype=float)
        stats.update(validate(fitter, d, observe(d), folds, coded, status, observe))

    def row(ss, dd):
        f = ss / dd / mse
        return {"SS": ss, "df": dd, "MS": ss / dd, "F": f, "p": st.f.sf(f, dd, df)}

    anova = {"Model": row(sst - sse, p - 1)}
    labels = [t[0] for t in m.terms]
    if m.mixture:
        lin = set()
        for t in m.mixture:
            lin.update(m.term_cols(t))
        cols = [i for i, j in enumerate(keep) if j not in lin]
        Xr = np.column_stack([np.ones(n), Xk[:, cols]])
        sse_r, rank_r = lstsq_sse(Xr, y)
        if p - rank_r > 0:
            anova["Linear mixture"] = row(sse_r - sse, p - rank_r)
    for t in labels:
        if t in m.mixture:
            continue
        drop = set(m.term_cols(t))
        cols = [i for i, j in enumerate(keep) if j not in drop]
        sse_r, rank_r = lstsq_sse(Xk[:, cols], y)
        dd = p - rank_r
        f = (sse_r - sse) / dd / mse if dd > 0 else np.nan
        anova[t] = {"SS": sse_r - sse, "df": dd, "MS": (sse_r - sse) / dd if dd > 0 else np.nan, "F": f,
                    "p": st.f.sf(f, dd, df) if dd > 0 else np.nan}
    anova["Residual"] = {"SS": sse, "df": df, "MS": mse, "F": np.nan, "p": np.nan}
    P = (points.loc[d.index].to_numpy(dtype=float) if points is not None else X)
    groups = [" ".join(f"{v:.7f}" for v in r) for r in np.round(P, 7)]
    g = pd.Series(y).groupby(groups)
    ss_pe = float(g.apply(lambda v: np.sum((v - v.mean()) ** 2)).sum())
    df_pe = n - g.ngroups
    df_lof = df - df_pe
    if df_pe > 0 and df_lof > 0:
        f = ((sse - ss_pe) / df_lof) / (ss_pe / df_pe)
        anova["Lack of fit"] = {"SS": sse - ss_pe, "df": df_lof, "MS": (sse - ss_pe) / df_lof, "F": f, "p": st.f.sf(f, df_lof, df_pe)}
        anova["Pure error"] = {"SS": ss_pe, "df": df_pe, "MS": ss_pe / df_pe, "F": np.nan, "p": np.nan}
    anova["Total (corrected)"] = {"SS": sst, "df": n - 1, "MS": np.nan, "F": np.nan, "p": np.nan}
    anova = pd.DataFrame(anova).T

    tq = st.t.ppf(0.975, df) if df > 0 else np.nan
    coef = pd.DataFrame(np.nan, index=m.names, columns=["estimate", "se", "t", "p", "lwr", "upr", "vif"])
    coef.loc[names, "estimate"] = fit.params
    if df > 0:
        coef.loc[names, "se"] = fit.bse
        coef.loc[names, "t"] = fit.tvalues
        coef.loc[names, "p"] = fit.pvalues
        coef.loc[names, "lwr"] = fit.params - tq * fit.bse
        coef.loc[names, "upr"] = fit.params + tq * fit.bse
    coef.loc[names, "vif"] = vif(Xk, names)

    x0 = matrix(m.columns, at)[0, keep]
    pr = fit.get_prediction(x0.reshape(1, -1)).summary_frame(alpha=0.05).iloc[0]
    inv = m.inverse

    def back(lo, hi):
        if pole and lo <= 0 <= hi:
            upper = np.inf if hi > 0 else inv(lo)
            lower = -np.inf if (lo < 0 and odd) else (inv(hi) if odd else 0.0)
            return [min(lower, upper), upper]
        v = sorted([inv(lo), inv(hi)])
        return v

    ci = back(pr["mean_ci_lower"], pr["mean_ci_upper"])
    pi = back(pr["obs_ci_lower"], pr["obs_ci_upper"])
    prediction = {"y": inv(pr["mean"]), "ci1": ci[0], "ci2": ci[1], "pi1": pi[0], "pi2": pi[1]}
    if goal is not None:
        se = pr["mean_se"]
        prediction["p_goal"] = goal_prob(inv, pr["mean"], math.sqrt(se ** 2 + mse), df, goal)

    show("Statistics", stats)
    show("Analysis of variance", anova)
    show("Coefficients (coded units) with 95% confidence intervals", coef)
    show("Prediction at the centre point with 95% confidence and prediction intervals", prediction)
    return {"stats": stats, "anova": anova, "coefficients": coef, "prediction": prediction}


# Generalised linear models -------------------------------------------------------

LINKS = {
    "logit": sm.families.links.Logit,
    "probit": sm.families.links.Probit,
    "cloglog": sm.families.links.CLogLog,
    "log": sm.families.links.Log,
    "identity": sm.families.links.Identity,
}


def glm_family(name, link, theta=None):
    lk = LINKS[link]()
    if name == "binomial":
        return sm.families.Binomial(link=lk)
    if name == "poisson":
        return sm.families.Poisson(link=lk)
    if name == "gamma":
        return sm.families.Gamma(link=lk)
    if name == "negative_binomial":
        return sm.families.NegativeBinomial(link=lk, alpha=1 / theta)
    return sm.families.Gaussian(link=lk)


def theta_ml(y, mu, theta):
    """Maximum likelihood theta of the negative binomial for fixed means
    (Newton's method, as MASS::theta.ml)."""
    for _ in range(100):
        s = np.sum(sp.digamma(theta + y) - sp.digamma(theta) + math.log(theta) + 1 - np.log(theta + mu) - (y + theta) / (mu + theta))
        i = np.sum(-sp.polygamma(1, theta + y) + sp.polygamma(1, theta) - 1 / theta + 2 / (mu + theta) - (y + theta) / (mu + theta) ** 2)
        # i is the information (minus the second derivative).
        step = s / i
        theta = theta + step
        if theta <= 0:
            theta = 1e-8
        if abs(step) < 1e-14 * max(1.0, theta):
            break
    return theta


def analyse_glm(m, d, at, coded, status, goal=None, folds=None):
    """Statistics, analysis of deviance and coefficients of a generalised
    linear model (statsmodels GLM) as sdoe reports them; see the R script's
    analyse_glm()."""
    X = matrix(m.columns, d)
    y = d[m.y].to_numpy(dtype=float)
    t = d[m.trials].to_numpy(dtype=float) if m.trials else None
    ok = complete(X, y) & (np.isfinite(t) if t is not None else True)
    d, X, y = d[ok], X[ok], y[ok]
    if t is not None:
        t = t[ok]
    keep = estimable(X)
    names = [m.names[j] for j in keep]
    Xk = X[:, keep]
    n, p = Xk.shape
    df = n - p
    endog = np.column_stack([y, t - y]) if t is not None else y
    estimated = m.quasi or m.family == "gamma"
    theta = None

    def fit_glm(Xm, theta, endog=endog):
        model = sm.GLM(endog, Xm, family=glm_family(m.family, m.link, theta))
        r = model.fit(tol=1e-14, maxiter=500)
        if not estimated or Xm.shape[1] == 0:
            return r
        # The dispersion is the Pearson chi-square over the residual df
        # (statsmodels' "X2" leaves out the binomial trials).
        dfr = len(r.resid_pearson) - Xm.shape[1]
        return model.fit(scale=float(np.sum(r.resid_pearson ** 2)) / dfr, tol=1e-14, maxiter=500) if dfr > 0 else r

    if m.family == "negative_binomial":
        # glm.nb: alternate the fit for a given theta and the maximum
        # likelihood theta for the fitted means.
        nb = sm.NegativeBinomial(y, Xk, loglike_method="nb2").fit(disp=0, maxiter=500, method="bfgs")
        theta = 1 / max(nb.params[-1], 1e-8)
        for _ in range(100):
            res = fit_glm(Xk, theta)
            new = theta_ml(y, res.mu, theta)
            if abs(new - theta) < 1e-13 * max(1.0, theta):
                theta = new
                break
            theta = new
    res = fit_glm(Xk, theta)
    null = fit_glm(np.ones((n, 1)), theta)
    dev, dev0 = res.deviance, null.deviance
    mu = res.mu
    pearson = float(np.sum(res.resid_pearson ** 2))
    if m.family == "binomial":
        trials = t if t is not None else np.ones(n)
        prop = y / trials if t is not None else y
        ll = np.sum(st.binom.logpmf(np.round(trials * prop), np.round(trials), mu))
    elif m.family == "poisson":
        ll = np.sum(st.poisson.logpmf(y, mu))
    elif m.family == "negative_binomial":
        ll = np.sum(st.nbinom.logpmf(y, theta, theta / (theta + mu)))
    elif m.family == "gamma":
        disp_ml = dev / n
        ll = np.sum(st.gamma.logpdf(y, 1 / disp_ml, scale=mu * disp_ml))
    else:
        ll = np.nan
    if m.quasi:
        ll = np.nan
    disp = 1.0 if theta is not None else (pearson / df if estimated else 1.0)
    k = p + (1 if (theta is not None or m.family == "gamma") else 0)
    stats = {
        "runs": n, "deviance": dev, "null_deviance": dev0, "dispersion": disp,
        "dev_r2": 1 - dev / dev0, "adj_dev_r2": 1 - (dev / df) / (dev0 / (n - 1)), "pearson": pearson,
        "aicc": -2 * ll + 2 * k + 2 * k * (k + 1) / (n - k - 1) if n - k - 1 > 0 else np.nan,
        "bic": -2 * ll + k * math.log(n),
    }
    if theta is not None:
        stats["theta"] = theta

    def observe(nd):
        yy = nd[m.y].to_numpy(dtype=float)
        return yy / nd[m.trials].to_numpy(dtype=float) if m.trials else yy

    def fitter(sub):
        Xs = matrix(m.columns, sub)[:, keep]
        ys = sub[m.y].to_numpy(dtype=float)
        es = np.column_stack([ys, sub[m.trials].to_numpy(dtype=float) - ys]) if m.trials else ys
        ks = estimable(Xs)
        th = theta
        if theta is not None:
            nbs = sm.NegativeBinomial(ys, Xs[:, ks], loglike_method="nb2").fit(disp=0, maxiter=500, method="bfgs")
            th = 1 / max(nbs.params[-1], 1e-8)
            for _ in range(100):
                r = fit_glm(Xs[:, ks], th, es)
                new = theta_ml(ys, r.mu, th)
                done = abs(new - th) < 1e-13 * max(1.0, th)
                th = new
                if done:
                    break
        r = fit_glm(Xs[:, ks], th, es)
        b = np.zeros(len(keep))
        b[ks] = r.params
        fam = glm_family(m.family, m.link, th)
        return len(ks), lambda nd: fam.link.inverse(matrix(m.columns, nd)[:, keep] @ b)

    if folds is not None:
        stats.update(validate(fitter, d, observe(d), folds, coded, status, observe))

    def row(dd, dfd):
        if estimated:
            f = (dd / dfd) / (dev / df)
            return {"SS": dd, "df": dfd, "F": f, "p": st.f.sf(f, dfd, df)}
        return {"SS": dd, "df": dfd, "F": dd, "p": st.chi2.sf(dd, dfd)}

    anova = {"Model": row(dev0 - dev, p - 1)}
    for lab, _ in m.terms:
        drop = set(m.term_cols(lab))
        cols = [i for i, j in enumerate(keep) if j not in drop]
        r = fit_glm(Xk[:, cols], theta) if cols else fit_glm(np.zeros((n, 0)), theta)
        anova[lab] = row(max(0.0, r.deviance - dev), p - len(cols))
    anova["Residual"] = {"SS": dev, "df": df, "F": np.nan, "p": np.nan}
    anova = pd.DataFrame(anova).T

    q = st.t.ppf(0.975, df) if estimated else st.norm.ppf(0.975)
    se = np.asarray(res.bse)
    tv = res.params / se
    pv = 2 * st.t.sf(np.abs(tv), df) if estimated else 2 * st.norm.sf(np.abs(tv))
    coef = pd.DataFrame(np.nan, index=m.names, columns=["estimate", "se", "t", "p", "lwr", "upr", "vif"])
    coef.loc[names, "estimate"] = res.params
    coef.loc[names, "se"] = se
    coef.loc[names, "t"] = tv
    coef.loc[names, "p"] = pv
    coef.loc[names, "lwr"] = res.params - q * se
    coef.loc[names, "upr"] = res.params + q * se
    coef.loc[names, "vif"] = vif(Xk, names)

    x0 = matrix(m.columns, at)[0, keep]
    eta = float(x0 @ res.params)
    se0 = math.sqrt(float(x0 @ np.asarray(res.cov_params()) @ x0))
    inv = glm_family(m.family, m.link, theta).link.inverse
    ends = sorted([float(inv(eta - q * se0)), float(inv(eta + q * se0))])
    prediction = {"y": float(inv(eta)), "ci1": ends[0], "ci2": ends[1]}
    if goal is not None:
        trials = max(1, math.floor(np.median(t if t is not None else np.ones(n)) + 0.5))
        phi = pearson / df

        def counts(per):
            return np.ceil(goal[0] * per - 1e-9), np.floor(goal[1] * per + 1e-9)

        def inside(mu0):
            if m.family == "binomial":
                a, b = counts(trials)
                return st.binom.cdf(b, trials, mu0) - st.binom.cdf(a - 1, trials, mu0)
            if m.family == "poisson":
                a, b = counts(1)
                return st.poisson.cdf(b, mu0) - st.poisson.cdf(a - 1, mu0)
            if m.family == "negative_binomial":
                a, b = counts(1)
                pr = theta / (theta + mu0)
                return st.nbinom.cdf(b, theta, pr) - st.nbinom.cdf(a - 1, theta, pr)
            return st.gamma.cdf(goal[1], 1 / phi, scale=mu0 * phi) - st.gamma.cdf(goal[0], 1 / phi, scale=mu0 * phi)

        f = lambda e: inside(float(inv(e))) * st.norm.pdf(e, eta, se0)
        prediction["p_goal"] = integrate.quad(f, eta - 12 * se0, eta + 12 * se0, epsabs=0, epsrel=1e-11, limit=200)[0]

    show("Statistics", stats)
    show("Analysis of deviance", anova)
    show("Coefficients (coded units) with 95% confidence intervals", coef)
    show("Prediction (mean) at the centre point with a 95% confidence interval", prediction)
    return {"stats": stats, "anova": anova, "coefficients": coef, "prediction": prediction}


# Mixed models --------------------------------------------------------------------

def _V(th, Z, n):
    V = th[0] * np.eye(n)
    for k, Zk in enumerate(Z):
        V = V + th[k + 1] * Zk
    return V


def reml_parts(X, y, Z, th):
    """-2 REML log-likelihood (without log det X'X, as lme4) and its pieces."""
    n, p = X.shape
    L = np.linalg.cholesky(_V(th, Z, n))
    Xs = np.linalg.solve(L, X)
    ys = np.linalg.solve(L, y)
    G = Xs.T @ Xs
    b = np.linalg.solve(G, Xs.T @ ys)
    r = ys - Xs @ b
    logdet = 2 * np.sum(np.log(np.diag(L)))
    return {"dev": (n - p) * math.log(2 * math.pi) + logdet + np.linalg.slogdet(G)[1] + float(r @ r),
            "logdet": logdet, "rss": float(r @ r), "b": b}


def reml_derivs(X, y, Z, th, active):
    """Gradient and Hessian of the -2 REML log-likelihood in the active
    variances, Cov(b) = C and B = V^-1 X C."""
    n = len(y)
    Vi = np.linalg.inv(_V(th, Z, n))
    ViX = Vi @ X
    C = np.linalg.inv(X.T @ ViX)
    B = ViX @ C
    P = Vi - B @ ViX.T
    u = P @ y
    Vk = [([np.eye(n)] + list(Z))[a] for a in active]
    PV = [P @ M for M in Vk]
    w = [M @ u for M in Vk]
    grad = np.array([np.trace(PVa) - wa @ u for PVa, wa in zip(PV, w)])
    H = np.array([[-np.sum(PV[a] * PV[b].T) + 2 * w[a] @ (P @ w[b]) for b in range(len(Vk))] for a in range(len(Vk))])
    return grad, H, C, B, Vk


def reml_fit(X, y, Z, th):
    """REML variances (residual, then one per random factor) by Newton's
    method with exact derivatives from `th`. A variance that a step would
    make negative is set to 0 and left out (and taken back when the
    criterion falls as it grows from 0); a variance below 1e-6 times the
    residual variance counts as 0."""
    th = np.array(th, dtype=float)
    th[1:][th[1:] < 1e-6 * th[0]] = 0
    dev = reml_parts(X, y, Z, th)["dev"]
    for _ in range(100):
        for _ in range(200):
            active = [0] + [k + 1 for k in range(len(Z)) if th[k + 1] > 0]
            g, H, *_ = reml_derivs(X, y, Z, th, active)
            # Newton's step with the Hessian made positive definite, so that
            # the iteration does not stop at a saddle point.
            ev = np.linalg.eigvalsh(H)
            if ev[0] <= 1e-10 * max(abs(ev[-1]), 1e-300):
                H = H + (abs(ev[0]) + 1e-8 * max(abs(ev[-1]), 1e-300)) * np.eye(len(H))
            try:
                step = np.linalg.solve(H, g)
            except np.linalg.LinAlgError:
                break
            if not g @ step > 0:
                step = g * np.maximum(th[active], 1e-12) ** 2 * 1e-3
            new = th.copy()
            new[active] = th[active] - step
            if np.any(new[active][1:] <= 0) and new[0] > 0:
                # A variance reaches the boundary: 0, if that lowers the
                # criterion.
                cand = new.copy()
                cand[active] = np.where(np.arange(len(active)) == 0, cand[active], np.maximum(cand[active], 0))
                if reml_parts(X, y, Z, cand)["dev"] <= dev + 1e-13 * abs(dev):
                    moved = np.max(np.abs(cand - th) / np.maximum(th, 1e-300))
                    th, dev = cand, reml_parts(X, y, Z, cand)["dev"]
                    if moved < 1e-14:
                        break
                    continue
            lam = 1.0
            while True:
                new = th.copy()
                new[active] = th[active] - lam * step
                if np.all(new[active] > 0):
                    nd = reml_parts(X, y, Z, new)["dev"]
                    if nd <= dev + 1e-13 * abs(dev):
                        break
                lam /= 2
                if lam < 1e-12:
                    new, nd = th, dev
                    break
            moved = np.max(np.abs(new[active] - th[active]) / np.maximum(th[active], 1e-300))
            th, dev = new, nd
            if moved < 1e-14:
                break
        # A variance at 0 whose criterion falls as it grows comes back.
        back = False
        for k in range(len(Z)):
            if th[k + 1] == 0:
                g, *_ = reml_derivs(X, y, Z, th, [k + 1])
                if g[0] < 0:
                    trial = th.copy()
                    trial[k + 1] = 1e-4 * th[0]
                    td = reml_parts(X, y, Z, trial)["dev"]
                    if td < dev:
                        th, dev, back = trial, td, True
        if not back:
            break
    th[1:][th[1:] < 1e-6 * th[0]] = 0
    return th


def mixedlm_start(X, y, d, random):
    """REML variances from statsmodels MixedLM (random intercepts of the
    groups `random`, the later ones nested in the first)."""
    p = X.shape[1]
    frame = pd.DataFrame(X, columns=[f"c{j}" for j in range(p)])
    frame["y"] = y
    for i, g in enumerate(random):
        frame[f"g{i}"] = d[g].astype(str).to_numpy()
    formula = "y ~ 0 + " + " + ".join(frame.columns[:p])
    if len(random) == 1:
        md = sm.MixedLM.from_formula(formula, frame, groups=frame["g0"])
    else:
        vc = {f"g{i}": f"0 + C(g{i})" for i in range(1, len(random))}
        md = sm.MixedLM.from_formula(formula, frame, groups=frame["g0"], re_formula="1", vc_formula=vc)
    for method in ("lbfgs", "bfgs", "powell", "nm"):
        try:
            fit = md.fit(reml=True, method=method)
            th = [float(fit.scale), float(np.asarray(fit.cov_re)[0, 0])] + [float(v) for v in np.atleast_1d(fit.vcomp)]
            if all(np.isfinite(th)) and th[0] > 0:
                return [max(v, 1e-4 * th[0]) for v in th]
        except Exception:
            pass
    # A moment start: half the residual variance of least squares each.
    r = y - X @ np.linalg.lstsq(X, y, rcond=None)[0]
    s = float(r @ r) / max(len(y) - p, 1)
    return [s / 2] + [s / 2] * len(random)


def groups_matrices(d, random):
    return [(d[g].astype(str).to_numpy()[:, None] == d[g].astype(str).to_numpy()[None, :]).astype(float) for g in random]


def analyse_mixed(m, d, at, coded, status, goal=None, folds=None):
    """Statistics, F tests (Satterthwaite denominator df) and coefficients
    of a linear mixed model with random intercepts for the groups
    `m.random` (outermost first, nested), fitted by REML: statsmodels
    MixedLM gives the starting variances, which Newton's method on the REML
    criterion (exact derivatives) polishes; see the R script's
    analyse_mixed()."""
    X = matrix(m.columns, d)
    with np.errstate(all="ignore"):
        y = m.forward(d[m.y].to_numpy(dtype=float))
    ok = complete(X, y) & d[m.random].notna().all(axis=1).to_numpy()
    d, X, y = d[ok], X[ok], y[ok]
    keep = estimable(X)
    names = [m.names[j] for j in keep]
    X = X[:, keep]
    n, p = X.shape
    Z = groups_matrices(d, m.random)

    theta = reml_fit(X, y, Z, mixedlm_start(X, y, d, m.random))
    s2 = theta[0]
    active = [0] + [k + 1 for k in range(len(Z)) if theta[k + 1] > 0]
    _, H, C, B, Vk = reml_derivs(X, y, Z, theta, active)
    A = 2 * np.linalg.inv(H)
    dC = [B.T @ M @ B for M in Vk]
    pt = reml_parts(X, y, Z, theta)
    b = pt["b"]

    def satt(l, new=False):
        v = l @ C @ l + (np.sum(theta) if new else 0)
        g = np.array([l @ D @ l for D in dC]) + (1 if new else 0)
        return 2 * v ** 2 / (g @ A @ g)

    def ftest(cols):
        if not cols:
            return {"df": 0.0, "den_df": np.nan, "F": np.nan, "p": np.nan}
        M = C[np.ix_(cols, cols)]
        ev, vec = np.linalg.eigh(M)
        use = ev > 1e-12 * np.max(np.abs(ev))
        qn = int(np.sum(use))
        nu = []
        fs = 0.0
        for kk in np.nonzero(use)[0]:
            l = np.zeros(p)
            l[cols] = vec[:, kk]
            fs += (vec[:, kk] @ b[cols]) ** 2 / ev[kk]
            nu.append(satt(l))
        fs /= qn
        nu = np.array(nu)
        if qn == 1:
            ddf = nu[0]
        else:
            E = np.sum(nu[nu > 2] / (nu[nu > 2] - 2))
            ddf = 2 * E / (E - qn) if E > qn else np.nan
        return {"df": qn, "den_df": ddf, "F": fs, "p": st.f.sf(fs, qn, ddf)}

    pos = {j: i for i, j in enumerate(keep)}
    anova = {"Model": ftest([i for i, nm in enumerate(names) if nm != "(Intercept)"])}
    for lab, _ in m.terms:
        anova[lab] = ftest([pos[j] for j in m.term_cols(lab) if j in pos])
    anova = pd.DataFrame(anova).T

    k = p + 1 + int(np.sum(theta[1:] > 0))
    ml = n * math.log(2 * math.pi * pt["rss"] * s2 / n) + n + pt["logdet"] - n * math.log(s2)
    stats = {"runs": n}
    for j, g in enumerate(m.random):
        stats[f"var_{g}"] = theta[j + 1]
    stats.update({"residual_var": s2, "sd": math.sqrt(s2), "mean": y.mean(), "reml": pt["dev"],
                  "aicc": ml + 2 * k + 2 * k * (k + 1) / (n - k - 1) if n - k - 1 > 0 else np.nan,
                  "bic": ml + k * math.log(n)})

    def fitter(sub):
        Xs = matrix(m.columns, sub)[:, keep]
        ys = m.forward(sub[m.y].to_numpy(dtype=float))
        ks = estimable(Xs)
        th = reml_fit(Xs[:, ks], ys, groups_matrices(sub, m.random), mixedlm_start(Xs[:, ks], ys, sub, m.random))
        bs = np.zeros(len(keep))
        bs[ks] = reml_parts(Xs[:, ks], ys, groups_matrices(sub, m.random), th)["b"]
        return len(ks), lambda nd: m.inverse(matrix(m.columns, nd)[:, keep] @ bs)

    if folds is not None:
        observe = lambda nd: nd[m.y].to_numpy(dtype=float)
        stats.update(validate(fitter, d, observe(d), folds, coded, status, observe))

    se = np.sqrt(np.diag(C))
    dfs = np.array([satt(np.eye(p)[j]) for j in range(p)])
    tq = st.t.ppf(0.975, dfs)
    coef = pd.DataFrame({"estimate": b, "se": se, "df": dfs, "t": b / se, "p": 2 * st.t.sf(np.abs(b / se), dfs),
                         "lwr": b - tq * se, "upr": b + tq * se}, index=names)

    x0 = matrix(m.columns, at)[0, keep]
    yh = float(x0 @ b)
    sf = math.sqrt(float(x0 @ C @ x0))
    spd = math.sqrt(sf ** 2 + float(np.sum(theta)))
    q1 = st.t.ppf(0.975, satt(x0))
    q2 = st.t.ppf(0.975, satt(x0, new=True))
    inv = m.inverse
    ci = sorted([inv(yh - q1 * sf), inv(yh + q1 * sf)])
    pi = sorted([inv(yh - q2 * spd), inv(yh + q2 * spd)])
    prediction = {"y": inv(yh), "ci1": ci[0], "ci2": ci[1], "pi1": pi[0], "pi2": pi[1]}
    if goal is not None:
        prediction["p_goal"] = goal_prob(inv, yh, spd, satt(x0, new=True), goal)

    show("Statistics", stats)
    show("F tests (Satterthwaite denominator df)", anova)
    show("Coefficients (coded units) with 95% confidence intervals", coef)
    show("Prediction at the centre point with 95% confidence and prediction intervals", prediction)
    return {"stats": stats, "anova": anova, "coefficients": coef, "prediction": prediction}


# Variance models -----------------------------------------------------------------

def remlfit(y, X, Z):
    """Normal model with log(variance) = Z gamma by REML: Fisher scoring
    with the exact REML information 1/2 Z' ((I - H) o (I - H)) Z, step
    halving on the REML criterion, then undamped steps to the zero of the
    score (the algorithm of statmod::remlscore)."""
    n = len(y)

    def state(gam):
        phi = np.exp(Z @ gam)
        w = 1 / phi
        Xw = X * np.sqrt(w)[:, None]
        q, r = np.linalg.qr(Xw)
        beta = np.linalg.solve(r, q.T @ (y * np.sqrt(w)))
        H = q @ q.T
        d = (y - X @ beta) ** 2
        info = Z.T @ ((np.eye(n) - H) ** 2) @ Z / 2
        score = Z.T @ (d / phi - (1 - np.diag(H))) / 2
        devr = np.sum(d / phi) + np.sum(np.log(phi)) + n * math.log(2 * math.pi) + 2 * np.sum(np.log(np.abs(np.diag(r))))
        return {"phi": phi, "beta": beta, "info": info, "score": score, "dev": devr, "r": r, "d": d}

    fit0 = np.linalg.lstsq(X, y, rcond=None)[0]
    q0, _ = np.linalg.qr(X)
    h0 = np.sum(q0 ** 2, axis=1)
    d0 = (y - X @ fit0) ** 2
    zd = np.log(d0 / (1 - h0)) + 1.27
    w0 = 1 - h0
    gam = np.linalg.solve(Z.T @ (Z * w0[:, None]), Z.T @ (w0 * zd))
    s = state(gam)
    for _ in range(500):
        step = np.linalg.solve(s["info"], s["score"])
        lam = 1.0
        while True:
            t = state(gam + lam * step)
            if t["dev"] <= s["dev"] + 1e-12 * abs(s["dev"]) or lam < 1e-12:
                break
            lam /= 2
        gam = gam + lam * step
        s = t
        if np.max(np.abs(lam * step)) < 1e-13 * (1 + np.max(np.abs(gam))):
            break
    r = s["r"]
    cov_beta = np.linalg.inv(r.T @ r)
    return {"beta": s["beta"], "cov_beta": cov_beta, "gamma": gam, "cov_gam": np.linalg.inv(s["info"]),
            "phi": s["phi"], "mu": X @ s["beta"], "deviance": s["dev"]}


def analyse_dglm(m, d, at, coded, status, goal=None, folds=None):
    """Statistics, Wald chi-square tests and coefficients of a normal model
    with a variance model (log of the variance as `m.zcolumns`) by REML;
    see the R script's analyse_dglm()."""
    X = matrix(m.columns, d)
    Zm = matrix(m.zcolumns, d)
    with np.errstate(all="ignore"):
        y = m.forward(d[m.y].to_numpy(dtype=float))
    ok = complete(X, Zm, y)
    d, X, Zm, y = d[ok], X[ok], Zm[ok], y[ok]
    keep = estimable(X)
    names = [m.names[j] for j in keep]
    X = X[:, keep]
    r = remlfit(y, X, Zm)
    n = len(y)
    k = X.shape[1] + Zm.shape[1]
    ml = np.sum((y - r["mu"]) ** 2 / r["phi"]) + np.sum(np.log(r["phi"])) + n * math.log(2 * math.pi)
    stats = {"runs": n, "mean": float(np.mean(m.inverse(y))), "reml": r["deviance"],
             "aicc": ml + 2 * k + 2 * k * (k + 1) / (n - k - 1) if n - k - 1 > 0 else np.nan,
             "bic": ml + k * math.log(n)}

    def fitter(sub):
        Xs = matrix(m.columns, sub)[:, keep]
        if np.linalg.matrix_rank(Xs) < Xs.shape[1]:
            raise ValueError("rank")
        rs = remlfit(m.forward(sub[m.y].to_numpy(dtype=float)), Xs, matrix(m.zcolumns, sub))
        return Xs.shape[1], lambda nd: m.inverse(matrix(m.columns, nd)[:, keep] @ rs["beta"])

    if folds is not None:
        observe = lambda nd: nd[m.y].to_numpy(dtype=float)
        stats.update(validate(fitter, d, observe(d), folds, coded, status, observe))

    def wald(b, C, cols):
        if not cols:
            return {"df": 0.0, "chisq": np.nan, "p": np.nan}
        chi = float(b[cols] @ np.linalg.solve(C[np.ix_(cols, cols)], b[cols]))
        return {"df": len(cols), "chisq": chi, "p": st.chi2.sf(chi, len(cols))}

    pos = {j: i for i, j in enumerate(keep)}
    zn = [c[0] for c in m.zcolumns]
    anova = {"Model": wald(r["beta"], r["cov_beta"], [i for i, nm in enumerate(names) if nm != "(Intercept)"])}
    for lab, _ in m.terms:
        anova[lab] = wald(r["beta"], r["cov_beta"], [pos[j] for j in m.term_cols(lab) if j in pos])
    anova["var:Model"] = wald(r["gamma"], r["cov_gam"], [i for i, nm in enumerate(zn) if nm != "(Intercept)"])
    for lab, cols in m.zterms:
        anova[f"var:{lab}"] = wald(r["gamma"], r["cov_gam"], [zn.index(c) for c in cols])
    anova = pd.DataFrame(anova).T
    q = st.norm.ppf(0.975)

    def coefs(b, se, idx):
        return pd.DataFrame({"estimate": b, "se": se, "z": b / se, "p": 2 * st.norm.sf(np.abs(b / se)),
                             "lwr": b - q * se, "upr": b + q * se}, index=idx)

    coef = pd.concat([coefs(r["beta"], np.sqrt(np.diag(r["cov_beta"])), names),
                      coefs(r["gamma"], np.sqrt(np.diag(r["cov_gam"])), [f"var:{c}" for c in zn])])
    x0 = matrix(m.columns, at)[0, keep]
    z0 = matrix(m.zcolumns, at)[0]
    yh = float(x0 @ r["beta"])
    se = math.sqrt(float(x0 @ r["cov_beta"] @ x0))
    spd = math.sqrt(se ** 2 + math.exp(float(z0 @ r["gamma"])))
    inv = m.inverse
    ci = sorted([inv(yh - q * se), inv(yh + q * se)])
    pi = sorted([inv(yh - q * spd), inv(yh + q * spd)])
    prediction = {"y": inv(yh), "ci1": ci[0], "ci2": ci[1], "pi1": pi[0], "pi2": pi[1]}
    if goal is not None:
        prediction["p_goal"] = goal_prob(inv, yh, spd, np.inf, goal)

    show("Statistics", stats)
    show("Wald chi-square tests (mean, then variance model)", anova)
    show("Coefficients (coded units; var: log of the variance) with 95% confidence intervals", coef)
    show("Prediction at the centre point with 95% confidence and prediction intervals", prediction)
    return {"stats": stats, "anova": anova, "coefficients": coef, "prediction": prediction}


# Comparison ----------------------------------------------------------------------

def check(name, res, ref, tol=1e-6, ptol=None):
    """Compares the results with sdoe's and lists the values that differ by
    more than `tol` (`ptol` for p-values and interval ends) relative to the
    value, or to 1e-6 times the largest value of the same kind for values
    near 0."""
    ptol = tol if ptol is None else ptol
    pairs = []
    for key in ("stats", "prediction"):
        if key in ref:
            have = res[key]
            pairs.append((key, list(ref[key]), [ref[key][k] for k in ref[key]], [have.get(k, np.nan) for k in ref[key]]))
    for tab in ("anova", "coefficients"):
        frame = res[tab]
        for col, want in ref[tab].items():
            hv = [frame[col].get(k, np.nan) if col in frame.columns else np.nan for k in want]
            pairs.append((f"{tab} {col}", list(want), list(want.values()), hv))
    bad = []
    total = 0
    for key, terms, want, have in pairs:
        want = np.array(want, dtype=float)
        have = np.array(have, dtype=float)
        fin = want[np.isfinite(want)]
        tiny = 1e-6 * (np.max(np.abs(fin)) if len(fin) else 0.0)
        rel = ptol if key.split(" ")[-1] in ("p", "lwr", "upr") else tol
        for t, w, h in zip(terms, want, have):
            total += 1
            if np.isnan(w) or np.isnan(h):
                same = np.isnan(w) and np.isnan(h)
            else:
                same = w == h or abs(h - w) <= rel * max(abs(w), tiny)
            if not same:
                bad.append((key, t, w, h))
    if not bad:
        print(f"{name}: all {total} values agree with sdoe")
    else:
        print(f"{name}: {len(bad)} of {total} values differ from sdoe")
        print(pd.DataFrame(bad, columns=["value", "term", "sdoe", "Python"]).to_string())
    return bad
