// Test helpers for binary fixtures read with `fs.readBytes`.

// `fs.readBytes` returns the file as a snake: data continues in the first ref of each cell.
// Reads `n` bits (n ≤ 1023) across cell boundaries.
fun loadSnakeBits(mutate s: slice, n: int): slice {
    var b = beginCell();
    var left = n;
    while (left > 0) {
        if (s.remainingBitsCount() == 0) {
            s = s.loadRef().beginParse();
        }
        var take = s.remainingBitsCount();
        if (take > left) {
            take = left;
        }
        b.storeSlice(s.loadBits(take));
        left -= take;
    }
    return b.endCell().beginParse();
}

// Reads an unsigned big-endian integer of `n` bits.
fun loadSnakeUint(mutate s: slice, n: int): int {
    return loadSnakeBits(mutate s, n).loadUint(n);
}

// True when the whole snake has been consumed.
fun snakeIsEmpty(s: slice): bool {
    return s.remainingBitsCount() == 0 && s.remainingRefsCount() == 0;
}
