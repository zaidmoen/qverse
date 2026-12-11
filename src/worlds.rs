use crate::model::{Choice, World};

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
