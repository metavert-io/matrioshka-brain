//! A coin's whole life (docs/ownership-2.md §7c): what to read (`read`),
//! what it shows (`model`), five questions every report answers (`look`
//! reads for them, `signals` answers them), the job that makes the reports
//! within the day's credits (`job`), and how they are given (`serve`).

pub mod job;
pub mod look;
pub mod model;
pub mod read;
pub mod serve;
pub mod signals;

#[cfg(test)]
mod signal_tests;
#[cfg(test)]
mod tests;
