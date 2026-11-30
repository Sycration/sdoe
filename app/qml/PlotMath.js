.pragma library

// Whether a coordinate from the engine can be drawn (the engine writes NaN
// and infinities as null).
function ok(v) {
    return v !== null && v !== undefined && isFinite(v)
}

// Whether every argument is drawable.
function allOk() {
    for (let i = 0; i < arguments.length; i++) if (!ok(arguments[i])) return false
    return true
}

// Maps v from [lo, hi] linearly onto [a, b]; a degenerate range maps to the middle.
function scale(v, lo, hi, a, b) {
    if (!(hi - lo)) return (a + b) / 2
    return a + (v - lo) / (hi - lo) * (b - a)
}

// The runs of a polyline as arrays of [x, y] pairs; a point with a bad
// coordinate ends the current run.
function runs(xs, ys) {
    const out = []
    let cur = []
    for (let i = 0; i < xs.length; i++) {
        if (ok(xs[i]) && ok(ys[i])) {
            cur.push([xs[i], ys[i]])
        } else if (cur.length) {
            out.push(cur)
            cur = []
        }
    }
    if (cur.length) out.push(cur)
    return out
}
