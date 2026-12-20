use crate::model::{Choice, World};

/// Counts the indexed multisets of at most `max_rows` rows, including empty.
pub(crate) fn count_worlds(candidate_rows: usize, max_rows: usize) -> Option<u64> {
    // Hockey-stick identity: sum C(candidate_rows+k-1, k) = C(candidate_rows+max_rows, max_rows).
    // Choose the smaller binomial index for cheap zero-row or zero-candidate cases.
    let n = candidate_rows.checked_add(max_rows)? as u128;
    let k = candidate_rows.min(max_rows) as u128;
    let mut count = 1_u128;
    for i in 1..=k {
        count = count.checked_mul(n - k + i)? / i;
    }
    u64::try_from(count).ok()
}

/// Lazily enumerates multisets of candidate rows, including duplicates.
/// Worlds are ordered by row count; ties follow candidate order.
pub struct Worlds {
    choices: Vec<Choice>,
    indices: Option<Vec<usize>>,
    max_rows: usize,
}

impl Worlds {
    pub fn new(choices: Vec<Choice>, max_rows: usize) -> Self {
        Self { choices, indices: Some(Vec::new()), max_rows }
    }
}

impl Iterator for Worlds {
    type Item = World;
    fn next(&mut self) -> Option<Self::Item> {
        let indices = self.indices.take()?;
        let output = indices.iter().map(|&i| self.choices[i]).collect();
        let mut next = indices;
        let n = self.choices.len();
        if let Some(pos) = (0..next.len()).rev().find(|&i| next[i] + 1 < n) {
            let v = next[pos] + 1;
            next[pos..].fill(v);
            self.indices = Some(next);
        } else if n > 0 && next.len() < self.max_rows {
            self.indices = Some(vec![0; next.len() + 1]);
        }
        Some(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn count_matches_enumeration_and_accepts_maximum_supported_bounds() {
        for n in 0..=7 {
            for bound in 0..=5 {
                let choices = (0..n).map(|row| Choice { table: 0, row }).collect();
                assert_eq!(count_worlds(n, bound), Some(Worlds::new(choices, bound).count() as u64));
            }
        }
        assert_eq!(count_worlds(256, 8), Some(525_783_425_977_953));
        assert_eq!(count_worlds(usize::MAX, 1), None);
    }
    #[test]
    fn enumerates_empty_singletons_and_duplicate_pairs() {
        let a = Choice { table: 0, row: 0 };
        let b = Choice { table: 0, row: 1 };
        let actual: Vec<_> = Worlds::new(vec![a,b], 2).collect();
        assert_eq!(actual, vec![vec![],vec![a],vec![b],vec![a,a],vec![a,b],vec![b,b]]);
    }
    #[test]
    fn handles_empty_domain_and_zero_bound() {
        assert_eq!(Worlds::new(vec![], 8).count(), 1);
        assert_eq!(Worlds::new(vec![Choice {table:0,row:0}],0).count(), 1);
    }
}
