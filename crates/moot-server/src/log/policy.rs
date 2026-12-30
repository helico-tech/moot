//! The configured levels are a floor. A temporary request can only make the log more detailed.
use std::time::Duration;

use moot_api::{ApiError, LogLevels, Time};

use super::{Level, Levels, PARTS};
use crate::input::invalid;
use crate::settings::{Slow, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    pub levels: Levels,
    pub slow: Option<Duration>,
}

impl Policy {
    pub(crate) fn wish(log: &str, slow: &str) -> Result<Self, ApiError> {
        let levels = Levels::extra(log).map_err(|why| invalid(format!("{why}.")).at("log"))?;
        let slow = Slow::read(slow).map_err(|why| invalid(format!("For slow, {why}.")).at("slow"))?.0;
        Ok(Self { levels, slow })
    }

    pub fn raised(mut self, extra: Self) -> Self {
        for (base, wish) in self.levels.0.iter_mut().zip(extra.levels.0) {
            *base = wish.max(*base);
        }
        self.slow = self.slow.into_iter().chain(extra.slow).min();
        self
    }

    pub fn show(self, who: Option<(i64, Time)>) -> LogLevels {
        let levels = self.levels.0;
        let most = Level::ALL
            .into_iter()
            .max_by_key(|level| levels.iter().filter(|l| *l == level).count())
            .unwrap_or(Level::Info);
        let mut parts = vec![most.word().to_string()];
        for (name, level) in PARTS.iter().zip(levels) {
            if level != most {
                parts.push(format!("{name}={}", level.word()));
            }
        }
        let slow = match self.slow {
            None => "off".into(),
            Some(d) if d.subsec_millis() == 0 => format!("{}s", d.as_secs()),
            Some(d) => format!("{}ms", d.as_millis()),
        };
        let (by_id, expires_at) = who.unzip();
        LogLevels { log: parts.join(","), slow, by_id, expires_at }
    }
}
