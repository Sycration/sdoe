// Run with: node app/tests/plotmath.test.js
const assert = require("assert")
const PM = require("./load")("PlotMath.js")
const plain = v => JSON.parse(JSON.stringify(v))

assert.strictEqual(PM.ok(null), false)
assert.strictEqual(PM.ok(undefined), false)
assert.strictEqual(PM.ok(NaN), false)
assert.strictEqual(PM.ok(Infinity), false)
assert.strictEqual(PM.ok(0), true)
assert.strictEqual(PM.ok(-3.5), true)
assert.strictEqual(PM.allOk(1, 2, null), false)
assert.strictEqual(PM.allOk(1, 2, 3), true)

assert.strictEqual(PM.scale(5, 0, 10, 100, 200), 150)
assert.strictEqual(PM.scale(10, 0, 10, 200, 100), 100)
assert.strictEqual(PM.scale(3, 2, 2, 100, 200), 150)

assert.deepStrictEqual(plain(PM.runs([1, 2, 3, 4, 5], [1, null, 3, 4, NaN])), [[[1, 1]], [[3, 3], [4, 4]]])
assert.strictEqual(PM.runs([], []).length, 0)
console.log("plotmath: ok")
