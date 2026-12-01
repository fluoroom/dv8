//! Table-driven bit interleavers.
//!
//! The digital voice standards define interleaving as an explicit permutation
//! of bit positions. Mode crates own their tables (extracted from the specs);
//! this type applies and inverts them without any index arithmetic in the hot
//! path.

/// A bit permutation: `table[out] = in`.
#[derive(Debug, Clone)]
pub struct Interleaver {
    table: Vec<u16>,
}

impl Interleaver {
    /// Build from a permutation table. Panics if the table is not a bijection
    /// onto `0..len` (a programming error in a mode table).
    pub fn new(table: Vec<u16>) -> Self {
        debug_assert!(
            Self::is_permutation(&table),
            "interleaver table is not a permutation"
        );
        Self { table }
    }

    fn is_permutation(table: &[u16]) -> bool {
        let n = table.len();
        let mut seen = vec![false; n];
        for &v in table {
            let v = v as usize;
            if v >= n || seen[v] {
                return false;
            }
            seen[v] = true;
        }
        true
    }

    /// Number of bits in the permutation.
    pub fn len(&self) -> usize {
        self.table.len()
    }

    /// True when empty.
    pub fn is_empty(&self) -> bool {
        self.table.is_empty()
    }

    /// The permutation table.
    pub fn table(&self) -> &[u16] {
        &self.table
    }

    /// Apply the permutation: `out[i] = input[table[i]]`.
    pub fn interleave(&self, input: &[u8], output: &mut [u8]) {
        assert!(input.len() >= self.table.len());
        assert!(output.len() >= self.table.len());
        for (i, &src) in self.table.iter().enumerate() {
            output[i] = input[src as usize];
        }
    }

    /// Invert the permutation: `out[table[i]] = input[i]`.
    pub fn deinterleave(&self, input: &[u8], output: &mut [u8]) {
        assert!(input.len() >= self.table.len());
        assert!(output.len() >= self.table.len());
        for (i, &dst) in self.table.iter().enumerate() {
            output[dst as usize] = input[i];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let table: Vec<u16> = vec![2, 0, 3, 1, 5, 4];
        let il = Interleaver::new(table);
        let input = vec![10u8, 11, 12, 13, 14, 15];
        let mut inter = vec![0u8; 6];
        let mut back = vec![0u8; 6];
        il.interleave(&input, &mut inter);
        il.deinterleave(&inter, &mut back);
        assert_eq!(back, input);
        assert_eq!(inter, vec![12, 10, 13, 11, 15, 14]);
    }
}
