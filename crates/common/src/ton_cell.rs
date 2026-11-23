//! Minimal TON cell model for the client: representation hashes of ordinary cells, parsing of
//! a bag of cells (BOC) and contract addresses from a `StateInit`.
//!
//! Used to compute a pool's nullifier contract addresses locally (spec §12, §13), so the
//! client never has to ask a remote node "what is the address for this nullifier hash".
//!
//! Scope is deliberately small and fail-closed: only ordinary (non-exotic, level 0) cells;
//! BOCs with an index or cache bits, several roots, absent cells, back references or
//! trailing bytes are rejected. A CRC32C, if present, must match.

use sha2::{Digest, Sha256};

use crate::note::TonAddress;

/// Most data bits a cell can hold.
pub const MAX_BITS: usize = 1023;
/// Most references a cell can hold.
pub const MAX_REFS: usize = 4;

/// Errors from building cells or parsing a BOC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CellError {
    /// More than [`MAX_BITS`] bits or [`MAX_REFS`] refs, or data not matching the bit length.
    BadCell,
    /// The BOC is malformed or uses a feature this parser does not accept.
    BadBoc(&'static str),
}

impl core::fmt::Display for CellError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            CellError::BadCell => f.write_str("invalid cell"),
            CellError::BadBoc(why) => write!(f, "invalid BOC: {why}"),
        }
    }
}

impl std::error::Error for CellError {}

/// An ordinary TON cell with its representation hash and depth precomputed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    data: Vec<u8>,
    bit_len: usize,
    refs: Vec<Cell>,
    hash: [u8; 32],
    depth: u16,
}

impl Cell {
    /// Builds a cell from `bit_len` bits stored big-endian in `data` (exactly
    /// `ceil(bit_len / 8)` bytes, unused low bits of the last byte zero) and `refs`.
    pub fn new(data: Vec<u8>, bit_len: usize, refs: Vec<Cell>) -> Result<Cell, CellError> {
        if bit_len > MAX_BITS || refs.len() > MAX_REFS || data.len() != bit_len.div_ceil(8) {
            return Err(CellError::BadCell);
        }
        let rem = bit_len % 8;
        if rem != 0 && data[data.len() - 1] & (0xff >> rem) != 0 {
            return Err(CellError::BadCell);
        }
        let depth = match refs.iter().map(|r| r.depth).max() {
            None => 0,
            Some(d) => d.checked_add(1).ok_or(CellError::BadCell)?,
        };
        let mut h = Sha256::new();
        // Descriptors: d1 = refs count (ordinary, level 0); d2 = floor(b/8) + ceil(b/8).
        h.update([refs.len() as u8, (bit_len / 8 + bit_len.div_ceil(8)) as u8]);
        if rem == 0 {
            h.update(&data);
        } else {
            // Completion tag: a 1 bit right after the data, then zeros.
            let mut padded = data.clone();
            let last = padded.len() - 1;
            padded[last] |= 0x80 >> rem;
            h.update(&padded);
        }
        for r in &refs {
            h.update(r.depth.to_be_bytes());
        }
        for r in &refs {
            h.update(r.hash);
        }
        Ok(Cell { data, bit_len, refs, hash: h.finalize().into(), depth })
    }

    /// Representation hash.
    pub fn hash(&self) -> [u8; 32] {
        self.hash
    }

    /// Depth (0 for a cell without refs).
    pub fn depth(&self) -> u16 {
        self.depth
    }

    /// Number of data bits.
    pub fn bit_len(&self) -> usize {
        self.bit_len
    }

    /// References.
    pub fn refs(&self) -> &[Cell] {
        &self.refs
    }

    /// Data bytes (`ceil(bit_len / 8)`, unused low bits of the last byte zero).
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Reader over this cell's bits and refs.
    pub fn parser(&self) -> CellParser<'_> {
        CellParser { cell: self, bit: 0, next_ref: 0 }
    }
}

/// Reads a cell's bits and refs in order. Every read is bounds-checked.
pub struct CellParser<'a> {
    cell: &'a Cell,
    bit: usize,
    next_ref: usize,
}

impl<'a> CellParser<'a> {
    fn read_bit(&mut self) -> Result<bool, CellError> {
        if self.bit >= self.cell.bit_len {
            return Err(CellError::BadCell);
        }
        let b = self.cell.data[self.bit / 8] & (0x80 >> (self.bit % 8)) != 0;
        self.bit += 1;
        Ok(b)
    }

    /// Reads an unsigned integer of `n <= 128` bits.
    pub fn uint(&mut self, n: usize) -> Result<u128, CellError> {
        if n > 128 {
            return Err(CellError::BadCell);
        }
        let mut v = 0u128;
        for _ in 0..n {
            v = (v << 1) | u128::from(self.read_bit()?);
        }
        Ok(v)
    }

    /// Reads `N` whole bytes.
    pub fn bytes<const N: usize>(&mut self) -> Result<[u8; N], CellError> {
        let mut out = [0u8; N];
        for b in &mut out {
            *b = self.uint(8)? as u8;
        }
        Ok(out)
    }

    /// Reads `addr_std$10 anycast:0 workchain:int8 hash:bits256`; rejects anything else.
    pub fn address(&mut self) -> Result<TonAddress, CellError> {
        if self.uint(3)? != 0b100 {
            return Err(CellError::BadCell);
        }
        let workchain = self.uint(8)? as u8 as i8;
        Ok(TonAddress { workchain, hash: self.bytes::<32>()? })
    }

    /// Next reference.
    pub fn reference(&mut self) -> Result<&'a Cell, CellError> {
        let r = self.cell.refs.get(self.next_ref).ok_or(CellError::BadCell)?;
        self.next_ref += 1;
        Ok(r)
    }

    /// Fails unless every bit and ref was read.
    pub fn end(&self) -> Result<(), CellError> {
        if self.bit != self.cell.bit_len || self.next_ref != self.cell.refs.len() {
            return Err(CellError::BadCell);
        }
        Ok(())
    }
}

/// Appends bits to a cell under construction.
#[derive(Default)]
pub struct CellBuilder {
    data: Vec<u8>,
    bits: usize,
    refs: Vec<Cell>,
}

impl CellBuilder {
    /// Empty builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends one bit.
    pub fn bit(&mut self, b: bool) -> &mut Self {
        if self.bits % 8 == 0 {
            self.data.push(0);
        }
        if b {
            let last = self.data.len() - 1;
            self.data[last] |= 0x80 >> (self.bits % 8);
        }
        self.bits += 1;
        self
    }

    /// Appends the low `n` bits of `v`, most significant first.
    pub fn uint(&mut self, v: u64, n: usize) -> &mut Self {
        assert!(n <= 64 && (n == 64 || v >> n == 0), "value does not fit in {n} bits");
        for i in (0..n).rev() {
            self.bit((v >> i) & 1 == 1);
        }
        self
    }

    /// Appends bytes, most significant bit first.
    pub fn bytes(&mut self, b: &[u8]) -> &mut Self {
        for byte in b {
            self.uint(u64::from(*byte), 8);
        }
        self
    }

    /// Appends a `coins` value (`VarUInteger 16`): 4-bit byte length, then the value in that
    /// many big-endian bytes (0 is just a zero length). Values above 2^120 - 1 do not fit.
    pub fn coins(&mut self, v: u128) -> &mut Self {
        assert!(v >> 120 == 0, "coins value above 2^120 - 1");
        let bytes = v.to_be_bytes();
        let skip = bytes.iter().take_while(|&&b| b == 0).count();
        self.uint((16 - skip) as u64, 4).bytes(&bytes[skip..])
    }

    /// Appends an internal address as `addr_std$10 anycast:0 workchain:int8 hash:bits256`.
    pub fn address(&mut self, a: &TonAddress) -> &mut Self {
        self.uint(0b10, 2).bit(false).uint(u64::from(a.workchain as u8), 8).bytes(&a.hash)
    }

    /// Appends a reference.
    pub fn reference(&mut self, c: Cell) -> &mut Self {
        self.refs.push(c);
        self
    }

    /// Finishes the cell.
    pub fn build(&mut self) -> Result<Cell, CellError> {
        Cell::new(std::mem::take(&mut self.data), self.bits, std::mem::take(&mut self.refs))
    }
}

/// Address of a contract whose `StateInit` holds only `code` and `data` (no split depth, no
/// special flags, no libraries): `workchain:hash(StateInit)`.
pub fn state_init_address(workchain: i8, code: &Cell, data: &Cell) -> TonAddress {
    let state_init = CellBuilder::new()
        // split_depth: none, special: none, code: some, data: some, library: empty.
        .uint(0b00110, 5)
        .reference(code.clone())
        .reference(data.clone())
        .build()
        .expect("5 bits and 2 refs always fit");
    TonAddress { workchain, hash: state_init.hash() }
}

/// Serializes `root` as a BOC: one root, no index, no CRC, identical cells stored once, every
/// reference pointing forward. [`parse_boc`] accepts exactly this layout.
pub fn serialize_boc(root: &Cell) -> Vec<u8> {
    // Order: depth-first from the root, then sorted so every cell comes before its children
    // (a cell's depth is larger than any child's), keeping the first-seen order among equals.
    let mut order: Vec<&Cell> = Vec::new();
    let mut seen: Vec<[u8; 32]> = Vec::new();
    let mut stack = vec![root];
    while let Some(c) = stack.pop() {
        if seen.contains(&c.hash) {
            continue;
        }
        seen.push(c.hash);
        order.push(c);
        for r in c.refs.iter().rev() {
            stack.push(r);
        }
    }
    order.sort_by_key(|c| std::cmp::Reverse(c.depth));
    let index = |h: &[u8; 32]| order.iter().position(|c| &c.hash == h).expect("every ref was visited");

    let n = order.len();
    let size = (usize::BITS - n.leading_zeros()).div_ceil(8).max(1) as usize;
    let mut cells = Vec::new();
    for c in &order {
        let full = c.bit_len % 8 == 0;
        cells.push(c.refs.len() as u8);
        cells.push((c.bit_len / 8 + c.bit_len.div_ceil(8)) as u8);
        let mut data = c.data.clone();
        if !full {
            let last = data.len() - 1;
            data[last] |= 0x80 >> (c.bit_len % 8);
        }
        cells.extend_from_slice(&data);
        for r in &c.refs {
            cells.extend_from_slice(&index(&r.hash).to_be_bytes()[usize::BITS as usize / 8 - size..]);
        }
    }
    let off = (usize::BITS - cells.len().leading_zeros()).div_ceil(8).max(1) as usize;
    let mut out = vec![0xb5, 0xee, 0x9c, 0x72, size as u8, off as u8];
    let be = |v: usize, w: usize| v.to_be_bytes()[usize::BITS as usize / 8 - w..].to_vec();
    out.extend(be(n, size));
    out.extend(be(1, size));
    out.extend(be(0, size));
    out.extend(be(cells.len(), off));
    out.extend(be(0, size)); // root index
    out.extend(cells);
    out
}

/// Parses a BOC with exactly one root (see the module docs for what is rejected).
pub fn parse_boc(bytes: &[u8]) -> Result<Cell, CellError> {
    let bad = CellError::BadBoc;
    let mut r = Reader { b: bytes, pos: 0 };
    if r.take(4)? != [0xb5, 0xee, 0x9c, 0x72] {
        return Err(bad("magic"));
    }
    let flags = r.u8()?;
    if flags & 0xa0 != 0 {
        return Err(bad("index or cache bits not supported"));
    }
    if flags & 0x40 != 0 {
        // CRC32C of everything before it, little-endian, in the last 4 bytes.
        if bytes.len() < 4 + 5 {
            return Err(bad("truncated"));
        }
        let (body, crc) = bytes.split_at(bytes.len() - 4);
        if crc32c(body).to_le_bytes() != crc {
            return Err(bad("CRC32C mismatch"));
        }
        r.b = body;
    }
    if flags & 0x18 != 0 {
        return Err(bad("reserved flags"));
    }
    let size = usize::from(flags & 0x07);
    if !(1..=4).contains(&size) {
        return Err(bad("ref size"));
    }
    let off_bytes = usize::from(r.u8()?);
    if !(1..=8).contains(&off_bytes) {
        return Err(bad("offset size"));
    }
    let cells = r.uint(size)?;
    let roots = r.uint(size)?;
    let absent = r.uint(size)?;
    let total = r.uint(off_bytes)?;
    if cells == 0 || roots != 1 || absent != 0 {
        return Err(bad("expected one root and no absent cells"));
    }
    let root = r.uint(size)?;
    if root >= cells {
        return Err(bad("root index"));
    }
    if r.b.len() - r.pos != total {
        return Err(bad("cell data size"));
    }

    struct Raw {
        data: Vec<u8>,
        bits: usize,
        refs: Vec<usize>,
    }
    let mut raw = Vec::with_capacity(cells);
    for i in 0..cells {
        let d1 = r.u8()?;
        let d2 = r.u8()?;
        let n_refs = usize::from(d1 & 0x07);
        if d1 & 0xf8 != 0 || n_refs > MAX_REFS {
            return Err(bad("only ordinary level-0 cells without stored hashes"));
        }
        let len = usize::from(d2).div_ceil(2);
        let mut data = r.take(len)?.to_vec();
        let bits = if d2 % 2 == 0 {
            len * 8
        } else {
            // Strip the completion tag: the last 1 bit and the zeros after it.
            let last = *data.last().ok_or(bad("empty padded cell"))?;
            if last == 0 {
                return Err(bad("missing completion tag"));
            }
            let tz = last.trailing_zeros() as usize;
            let n = data.len();
            data[n - 1] &= !(1u8 << tz);
            n * 8 - tz - 1
        };
        let mut refs = Vec::with_capacity(n_refs);
        for _ in 0..n_refs {
            let idx = r.uint(size)?;
            if idx <= i || idx >= cells {
                return Err(bad("references must point forward"));
            }
            refs.push(idx);
        }
        raw.push(Raw { data, bits, refs });
    }
    if r.pos != r.b.len() {
        return Err(bad("trailing bytes"));
    }

    let mut built: Vec<Option<Cell>> = vec![None; cells];
    for i in (0..cells).rev() {
        let refs = raw[i]
            .refs
            .iter()
            .map(|&j| built[j].clone().ok_or(bad("unresolved reference")))
            .collect::<Result<Vec<_>, _>>()?;
        let data = std::mem::take(&mut raw[i].data);
        built[i] = Some(Cell::new(data, raw[i].bits, refs).map_err(|_| bad("cell"))?);
    }
    built[root].take().ok_or(bad("root"))
}

/// CRC-32C (Castagnoli, reflected polynomial 0x82f63b78), as used by BOCs.
pub fn crc32c(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0x82f6_3b78 } else { crc >> 1 };
        }
    }
    !crc
}

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], CellError> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.b.len());
        let end = end.ok_or(CellError::BadBoc("truncated"))?;
        let s = &self.b[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    fn u8(&mut self) -> Result<u8, CellError> {
        Ok(self.take(1)?[0])
    }

    fn uint(&mut self, n: usize) -> Result<usize, CellError> {
        let mut v: usize = 0;
        for &byte in self.take(n)? {
            v = v.checked_mul(256).ok_or(CellError::BadBoc("number too large"))? + usize::from(byte);
        }
        Ok(v)
    }
}

/// Deploy parameters of a pool (`PoolStorage` in `contracts/pool.tolk`, spec §9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolParams {
    /// Nanoton per deposit and per withdrawal.
    pub denomination: u128,
    /// Nanoton a depositor adds for gas and storage.
    pub deposit_fee: u128,
    /// Tree depth.
    pub depth: u8,
    /// Roots history size.
    pub history_size: u8,
    /// Tree levels per insertion step.
    pub levels_per_step: u8,
}

/// Canonical initial data of a pool: the parameters and `tree = null` (spec §9, threat P1).
pub fn pool_data(p: &PoolParams) -> Cell {
    CellBuilder::new()
        .coins(p.denomination)
        .coins(p.deposit_fee)
        .uint(u64::from(p.depth), 8)
        .uint(u64::from(p.history_size), 8)
        .uint(u64::from(p.levels_per_step), 8)
        .bit(false) // tree: null
        .build()
        .expect("pool parameters fit in a cell")
}

/// Address of the canonical pool for `code` and `params`. A client must refuse a pool whose
/// address differs: its StateInit may hold a planted tree (threat model P1).
pub fn pool_address(code: &Cell, workchain: i8, params: &PoolParams) -> TonAddress {
    state_init_address(workchain, code, &pool_data(params))
}

/// Compiled code of `contracts/nullifier.tolk`, as built by Acton. Regenerated with
/// `npm run gen:nullifier-code`; the Acton test `nullifier_address.test.tolk` fails if it no
/// longer matches the contract.
pub const NULLIFIER_CODE_BOC: &[u8] = include_bytes!("../vectors/nullifier_code.boc");

/// The nullifier contract's code cell.
pub fn nullifier_code() -> Cell {
    parse_boc(NULLIFIER_CODE_BOC).expect("committed nullifier code is a valid BOC")
}

/// Data of the canonical nullifier StateInit: `pool | nullifierHash:uint256 | spent:false`
/// (`NullifierStorage` in `contracts/nullifier_types.tolk`).
pub fn nullifier_data(pool: &TonAddress, nullifier_hash: &[u8; 32]) -> Cell {
    CellBuilder::new().address(pool).bytes(nullifier_hash).bit(false).build().expect("267 + 256 + 1 bits fit in a cell")
}

/// Address of `pool`'s nullifier contract for `nullifier_hash` (in the pool's workchain).
/// Matches `nullifierAddressFor` in `contracts/pool.tolk`.
pub fn nullifier_address(code: &Cell, pool: &TonAddress, nullifier_hash: &[u8; 32]) -> TonAddress {
    state_init_address(pool.workchain, code, &nullifier_data(pool, nullifier_hash))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::push_hex;

    fn hex32(h: [u8; 32]) -> String {
        let mut s = String::from("0x");
        push_hex(&mut s, &h);
        s
    }

    #[test]
    fn crc32c_check_value_and_boc_with_crc() {
        // Standard check value of CRC-32C.
        assert_eq!(crc32c(b"123456789"), 0xe306_9283);
        // A bounce body from a real testnet transaction (toncenter, `te6cck...`, with CRC).
        let boc = crate::ton_address::base64_decode(
            "te6cckEBAQEAJgAASP////8AAAAAR2V0IDMwMCB0ZXN0bmV0IFRPTiB8IFRHOiBAdCV7ZnM=",
        )
        .unwrap();
        assert_eq!(boc[4] & 0x40, 0x40);
        let c = parse_boc(&boc).unwrap();
        assert_eq!(c.parser().uint(32).unwrap(), 0xffff_ffff);
        let mut broken = boc.clone();
        let n = broken.len();
        broken[n - 6] ^= 1;
        assert_eq!(parse_boc(&broken).unwrap_err(), CellError::BadBoc("CRC32C mismatch"));
    }

    #[test]
    fn boc_roundtrip_keeps_hashes() {
        let leaf = CellBuilder::new().uint(5, 3).build().unwrap();
        let mid = CellBuilder::new().bytes(&[1, 2, 3]).reference(leaf.clone()).build().unwrap();
        // `leaf` is shared: stored once.
        let root = CellBuilder::new().bit(true).reference(mid.clone()).reference(leaf.clone()).build().unwrap();
        let boc = serialize_boc(&root);
        let back = parse_boc(&boc).unwrap();
        assert_eq!(back.hash(), root.hash());
        assert_eq!(back, root);
        assert_eq!(boc[6], 3, "three distinct cells");
        // The committed nullifier code survives a roundtrip with the same hash.
        let code = nullifier_code();
        assert_eq!(parse_boc(&serialize_boc(&code)).unwrap().hash(), code.hash());
    }

    #[test]
    fn parser_reads_back_what_the_builder_wrote() {
        let a = TonAddress { workchain: -1, hash: [0x5a; 32] };
        let inner = CellBuilder::new().uint(7, 4).build().unwrap();
        let c = CellBuilder::new().uint(0x55524f44, 32).address(&a).bytes(&[9; 3]).reference(inner).build().unwrap();
        let mut p = c.parser();
        assert_eq!(p.uint(32).unwrap(), 0x55524f44);
        assert!(p.end().is_err());
        assert_eq!(p.address().unwrap(), a);
        assert_eq!(p.bytes::<3>().unwrap(), [9; 3]);
        assert_eq!(p.reference().unwrap().parser().uint(4).unwrap(), 7);
        p.end().unwrap();
        assert!(p.uint(1).is_err());
        assert!(p.reference().is_err());
    }

    #[test]
    fn empty_cell_hash_is_the_known_constant() {
        let c = Cell::new(vec![], 0, vec![]).unwrap();
        assert_eq!(hex32(c.hash()), "0x96a296d224f285c67bee93c30f8a309157f0daa35dc5b87e410b78630a09cfc7");
        assert_eq!(c.depth(), 0);
    }

    #[test]
    fn depth_counts_the_longest_ref_chain() {
        let leaf = Cell::new(vec![], 0, vec![]).unwrap();
        let mid = Cell::new(vec![], 0, vec![leaf.clone()]).unwrap();
        let top = Cell::new(vec![], 0, vec![leaf, mid]).unwrap();
        assert_eq!(top.depth(), 2);
    }

    #[test]
    fn builder_packs_bits_big_endian() {
        let c = CellBuilder::new().uint(0b101, 3).bit(true).uint(0xab, 8).build().unwrap();
        assert_eq!(c.bit_len(), 12);
        assert_eq!(c.data, vec![0b1011_1010, 0b1011_0000]);
    }

    #[test]
    fn address_encoding_is_267_bits() {
        let a = TonAddress { workchain: -1, hash: [0x5a; 32] };
        let c = CellBuilder::new().address(&a).build().unwrap();
        assert_eq!(c.bit_len(), 267);
        // 10 | 0 | 11111111 | 01011010 ...
        assert_eq!(c.data[0], 0b1001_1111);
        assert_eq!(c.data[1], 0b1110_1011);
    }

    #[test]
    fn rejects_invalid_cells() {
        assert_eq!(Cell::new(vec![0; 128], 1024, vec![]), Err(CellError::BadCell));
        let e = Cell::new(vec![], 0, vec![]).unwrap();
        assert_eq!(Cell::new(vec![], 0, vec![e.clone(); 5]), Err(CellError::BadCell));
        assert_eq!(Cell::new(vec![0x01], 4, vec![]), Err(CellError::BadCell)); // dirty unused bits
        assert_eq!(Cell::new(vec![0, 0], 8, vec![]), Err(CellError::BadCell)); // wrong length
    }

    /// One-cell BOC holding `bits` of `data` (no refs), built by hand.
    fn tiny_boc(d2: u8, data: &[u8]) -> Vec<u8> {
        let mut b = vec![0xb5, 0xee, 0x9c, 0x72, 0x01, 0x01, 1, 1, 0];
        b.push((2 + data.len()) as u8); // total cell bytes
        b.push(0); // root index
        b.extend_from_slice(&[0x00, d2]);
        b.extend_from_slice(data);
        b
    }

    #[test]
    fn parses_a_hand_built_boc() {
        // 4 bits 1010 -> one byte with completion tag: 1010_1000, d2 = 1.
        let c = parse_boc(&tiny_boc(1, &[0b1010_1000])).unwrap();
        assert_eq!(c.bit_len(), 4);
        let expected = CellBuilder::new().uint(0b1010, 4).build().unwrap();
        assert_eq!(c.hash(), expected.hash());
    }

    #[test]
    fn rejects_malformed_bocs() {
        let good = tiny_boc(1, &[0b1010_1000]);
        assert!(parse_boc(&good).is_ok());
        let mut bad_magic = good.clone();
        bad_magic[0] = 0;
        assert!(parse_boc(&bad_magic).is_err());
        let mut idx = good.clone();
        idx[4] |= 0x80;
        assert!(parse_boc(&idx).is_err());
        let mut crc = good.clone();
        crc[4] |= 0x40;
        assert!(parse_boc(&crc).is_err());
        let mut trailing = good.clone();
        trailing.push(0);
        assert!(parse_boc(&trailing).is_err());
        assert!(parse_boc(&good[..good.len() - 1]).is_err());
        assert!(parse_boc(&tiny_boc(1, &[0])).is_err()); // no completion tag
        let mut exotic = good.clone();
        exotic[11] = 0x08;
        assert!(parse_boc(&exotic).is_err());
        // A cell referring to itself.
        let mut self_ref = vec![0xb5, 0xee, 0x9c, 0x72, 0x01, 0x01, 1, 1, 0, 3, 0];
        self_ref.extend_from_slice(&[0x01, 0x00, 0x00]);
        assert!(parse_boc(&self_ref).is_err());
    }

    #[test]
    fn coins_encoding() {
        let zero = CellBuilder::new().coins(0).build().unwrap();
        assert_eq!(zero.bit_len(), 4);
        let one = CellBuilder::new().coins(1).build().unwrap();
        assert_eq!((one.bit_len(), one.data.clone()), (12, vec![0x10, 0x10]));
        let ton = CellBuilder::new().coins(1_000_000_000).build().unwrap();
        assert_eq!(ton.bit_len(), 4 + 32); // 0x3b9aca00: 4 bytes
        let max = CellBuilder::new().coins((1u128 << 120) - 1).build().unwrap();
        assert_eq!(max.bit_len(), 4 + 120);
    }

    #[test]
    #[should_panic(expected = "coins value above")]
    fn coins_above_max_panics() {
        CellBuilder::new().coins(1u128 << 120);
    }

    #[test]
    fn committed_nullifier_code_parses() {
        let code = nullifier_code();
        assert!(code.depth() > 0);
    }

    #[test]
    fn nullifier_address_depends_on_every_input() {
        let code = nullifier_code();
        let pool = TonAddress { workchain: 0, hash: [0x11; 32] };
        let base = nullifier_address(&code, &pool, &[1; 32]);
        assert_ne!(base, nullifier_address(&code, &pool, &[2; 32]));
        let other_pool = TonAddress { workchain: 0, hash: [0x12; 32] };
        assert_ne!(base, nullifier_address(&code, &other_pool, &[1; 32]));
        let mc_pool = TonAddress { workchain: -1, hash: [0x11; 32] };
        let mc = nullifier_address(&code, &mc_pool, &[1; 32]);
        assert_eq!(mc.workchain, -1);
        assert_ne!(base.hash, mc.hash);
        // A pre-spent StateInit (spent = true) lives elsewhere.
        let spent_data = CellBuilder::new().address(&pool).bytes(&[1; 32]).bit(true).build().unwrap();
        assert_ne!(base, state_init_address(0, &code, &spent_data));
    }
}
