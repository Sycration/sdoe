.pragma library

// The cell that Tab (dir = 1) or Backtab (dir = -1) moves to from (r, c) in a
// grid of rows x cols cells, or null when the key leaves the grid.
function tabTarget(r, c, rows, cols, dir) {
    if (rows <= 0 || cols <= 0) return null
    if (dir > 0) {
        if (c + 1 < cols) return { row: r, col: c + 1 }
        return null
    }
    if (c > 0) return { row: r, col: c - 1 }
    return null
}

// The bounding rectangle of selected cells given as [{row, column}], or the
// current cell when nothing is selected.
function boundingRect(cells, curRow, curCol) {
    if (!cells || cells.length === 0) return { top: curRow, left: curCol, bottom: curRow, right: curCol }
    let t = Infinity, l = Infinity, b = -1, r = -1
    for (const q of cells) {
        t = Math.min(t, q.row); b = Math.max(b, q.row)
        l = Math.min(l, q.column); r = Math.max(r, q.column)
    }
    return { top: t, left: l, bottom: b, right: r }
}

// The rectangle of a selection of all cells (no enumeration of cells).
function allRect(rows, cols) {
    return { top: 0, left: 0, bottom: rows - 1, right: cols - 1 }
}

// The cell where a paste starts: the top-left of the selection, or the
// current cell when nothing is selected.
function pasteOrigin(rect) {
    return { row: Math.max(0, rect.top), col: Math.max(0, rect.left) }
}

// Whether a key press with this text starts an edit: the text is not empty
// and has no control characters (an IME can commit several characters).
function startsEdit(text) {
    if (!text) return false
    for (const ch of text) {
        const code = ch.codePointAt(0)
        if (code < 0x20 || code === 0x7f || (code >= 0x80 && code < 0xa0)) return false
    }
    return true
}

// Whether a key code is a dead key (Qt.Key_Dead_Grave to Qt.Key_Dead_Longsolidusoverlay).
function isDeadKey(key) {
    return key >= 0x01001250 && key <= 0x01001293
}
