use crate::types::VerifyError;

/// Fix #5: Persistent High-Water Mark + Boot Counter Anti-Rollback Guard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClockGuard {
    high_water_mark: u64,
    last_boot_count: u64,
}

impl ClockGuard {
    pub fn new(initial_now_sec: u64, initial_boot_count: u64) -> Self {
        Self {
            high_water_mark: initial_now_sec,
            last_boot_count: initial_boot_count,
        }
    }

    pub fn from_parts(high_water_mark: u64, last_boot_count: u64) -> Self {
        Self {
            high_water_mark,
            last_boot_count,
        }
    }

    pub fn hwm(&self) -> u64 {
        self.high_water_mark
    }

    pub fn last_boot_count(&self) -> u64 {
        self.last_boot_count
    }

    pub fn validate(&self, now_sec: u64, boot_count: u64) -> Result<(), VerifyError> {
        if now_sec < self.high_water_mark || boot_count < self.last_boot_count {
            return Err(VerifyError::ClockRollbackDetected {
                hwm: self.high_water_mark,
                observed: now_sec,
            });
        }
        Ok(())
    }

    pub fn commit(&mut self, now_sec: u64, boot_count: u64) -> Result<(), VerifyError> {
        self.validate(now_sec, boot_count)?;
        if now_sec > self.high_water_mark {
            self.high_water_mark = now_sec;
        }
        if boot_count > self.last_boot_count {
            self.last_boot_count = boot_count;
        }
        Ok(())
    }
}
