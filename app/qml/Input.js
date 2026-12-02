.pragma library

// The number in text typed by the user, read like the engine does (a single
// decimal comma is allowed); null when the text is not a finite number.
function parseNum(text) {
    let t = String(text === undefined || text === null ? "" : text).trim()
    if (t.indexOf(".") < 0 && t.split(",").length === 2) t = t.replace(",", ".")
    if (!/^[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?$/.test(t)) return null
    const v = Number(t)
    return isFinite(v) ? v : null
}

// Whether typed text can be sent as a number; empty text is valid when
// `allowEmpty` is set.
function validNumber(text, allowEmpty) {
    if (String(text === undefined || text === null ? "" : text).trim() === "") return !!allowEmpty
    return parseNum(text) !== null
}

// The value to hold a factor at: the typed value if there is one, else the
// factor's current (centre) value, else its first level.
function holdValue(typed, center, levels) {
    if (typed) return typed
    if (center) return center
    return levels && levels.length > 0 ? levels[0] : ""
}

// The text of the mixture total field after a failed change: the engine's value.
function mixtureText(state) {
    return state && state.mixture_total !== undefined ? String(state.mixture_total) : "1"
}

// Whether an option of a generated form applies: a spec may carry
// `when: {key, value}` and then applies only while that option has the value
// (or one of the values separated by "|").
function optionApplies(spec, values) {
    if (!spec || !spec.when) return true
    const v = values ? values[spec.when.key] : undefined
    return String(spec.when.value).split("|").indexOf(String(v)) >= 0
}

// The range of an integer option: the spec's min and max where present.
function intRange(spec) {
    return {
        from: spec.min !== undefined && spec.min !== null ? spec.min : 0,
        to: spec.max !== undefined && spec.max !== null ? spec.max : 2147483647
    }
}
