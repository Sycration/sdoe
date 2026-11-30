// Run with: node app/tests/input.test.js
const assert = require("assert")
const load = require("./load")
const I = load("Input.js")
const S = load("SheetLogic.js")
const plain = v => JSON.parse(JSON.stringify(v))

assert.strictEqual(I.parseNum("1.5"), 1.5)
assert.strictEqual(I.parseNum(" 2,5 "), 2.5)
assert.strictEqual(I.parseNum("1e3"), 1000)
assert.strictEqual(I.parseNum("-.5"), -0.5)
for (const bad of ["", "abc", "1,2,3", "1.2,3", "0x10", "inf", "NaN", "1e999", "--1", null, undefined]) assert.strictEqual(I.parseNum(bad), null, String(bad))
assert.strictEqual(I.validNumber("", true), true)
assert.strictEqual(I.validNumber("", false), false)
assert.strictEqual(I.validNumber("x", true), false)
assert.strictEqual(I.validNumber("3", false), true)

assert.strictEqual(I.holdValue("4", "5", ["a"]), "4")
assert.strictEqual(I.holdValue("", "5", ["a"]), "5")
assert.strictEqual(I.holdValue("", "", ["a", "b"]), "a")
assert.strictEqual(I.holdValue("", undefined, undefined), "")
assert.strictEqual(I.mixtureText({ mixture_total: 1.5 }), "1.5")
assert.strictEqual(I.mixtureText({}), "1")
assert.strictEqual(I.mixtureText(undefined), "1")

// Tab leaves the grid at the ends.
assert.deepStrictEqual(plain(S.tabTarget(0, 0, 3, 4, 1)), { row: 0, col: 1 })
assert.strictEqual(S.tabTarget(2, 3, 3, 4, 1), null)
assert.strictEqual(S.tabTarget(0, 0, 3, 4, -1), null)
assert.deepStrictEqual(plain(S.tabTarget(1, 2, 3, 4, -1)), { row: 1, col: 1 })
assert.strictEqual(S.tabTarget(0, 0, 0, 0, 1), null)

// Selection rectangle and paste origin.
const cells = [{ row: 3, column: 2 }, { row: 1, column: 4 }, { row: 2, column: 1 }]
assert.deepStrictEqual(plain(S.boundingRect(cells, 0, 0)), { top: 1, left: 1, bottom: 3, right: 4 })
assert.deepStrictEqual(plain(S.boundingRect([], 5, 6)), { top: 5, left: 6, bottom: 5, right: 6 })
assert.deepStrictEqual(plain(S.allRect(10, 3)), { top: 0, left: 0, bottom: 9, right: 2 })
assert.deepStrictEqual(plain(S.pasteOrigin({ top: 1, left: 1, bottom: 3, right: 4 })), { row: 1, col: 1 })
assert.deepStrictEqual(plain(S.pasteOrigin({ top: -1, left: -1, bottom: -1, right: -1 })), { row: 0, col: 0 })

// Typed text.
assert.strictEqual(S.startsEdit("a"), true)
assert.strictEqual(S.startsEdit("é"), true)
assert.strictEqual(S.startsEdit("日本"), true)
assert.strictEqual(S.startsEdit(""), false)
assert.strictEqual(S.startsEdit("\t"), false)
assert.strictEqual(S.startsEdit("\u007f"), false)
assert.strictEqual(S.isDeadKey(0x01001250), true)
assert.strictEqual(S.isDeadKey(0x41), false)
console.log("input: ok")

assert.strictEqual(I.optionApplies({ key: "a" }, {}), true)
const when = { key: "formula", when: { key: "model", value: "custom" } }
assert.strictEqual(I.optionApplies(when, { model: "linear" }), false)
assert.strictEqual(I.optionApplies(when, { model: "custom" }), true)
assert.strictEqual(I.optionApplies(when, undefined), false)
assert.deepStrictEqual(plain(I.intRange({ min: 2, max: 9 })), { from: 2, to: 9 })
assert.deepStrictEqual(plain(I.intRange({})), { from: 0, to: 2147483647 })
assert.deepStrictEqual(plain(I.intRange({ min: 0, max: 0 })), { from: 0, to: 0 })
console.log("input options: ok")
