// Loads a QML JavaScript library (`.pragma library`) into a plain object.
const fs = require("fs")
const path = require("path")
const vm = require("vm")

module.exports = function load(name) {
    const src = fs.readFileSync(path.join(__dirname, "../qml", name), "utf8").replace(/^\.pragma .*$/gm, "")
    const lib = {}
    vm.createContext(lib)
    vm.runInContext(src, lib)
    return lib
}
