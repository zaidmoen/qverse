use crate::engine::{Difference, Experiment, Observation, PostgresEngine, TypeLabels};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};

pub const WITNESS_VERSION: u32 = 2;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Witness {
    pub version: u32,
    pub experiment: Experiment,
    pub difference: Difference,
}

impl Witness {
    pub fn new(experiment: Experiment, difference: Difference) -> Self {
        Self { version: WITNESS_VERSION, experiment, difference }
    }

    pub fn replay(&self, engine: &mut PostgresEngine) -> Result<bool> {
        let type_labels = match self.version {
            1 => TypeLabels::Legacy,
            WITNESS_VERSION => TypeLabels::Qualified,
            _ => anyhow::bail!("unsupported witness version"),
        };
        self.experiment.validate()?;
        self.experiment.domain.validate_world(&self.difference.world)?;
        ensure!(self.difference.world.len() <= self.experiment.max_rows, "witness exceeds experiment bound");
        ensure!(self.difference.left != self.difference.right, "witness does not contain a difference");
        match engine.observe_with_type_labels(&self.experiment, &self.difference.world, type_labels)? {
            Observation::RejectedConstraints => Ok(false),
            Observation::Compared { left, right } =>
                Ok(left != right && left == self.difference.left && right == self.difference.right),
        }
    }
}
