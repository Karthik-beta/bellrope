//! Reads the plan: who is contacted, in which order, and how long each one has to answer (PLAN-1).
//!
//! The Worker and the check before a deploy both use this, so they can't disagree. `docs/guides/plan.md` describes the file.

use bellrope_core::engine::Plan;
use std::fmt;

/// Shorter, and a step could end before the channel has had its ten seconds to take the message (TEL-4).
const SHORTEST_MS: u64 = 10_000;
/// Longer is more likely a wrong unit than a wish: the next person would hear of the alert days later.
const LONGEST_MS: u64 = 24 * 60 * 60_000;
/// If the channel refuses everyone, one run contacts every step, and Cloudflare's free plan allows it 50 requests.
const MOST_STEPS: usize = 40;
/// Cloudflare allows 5 KB for the variable that holds the file.
const MOST_BYTES: usize = 5000;

const WAIT_RANGE: &str = "a wait is at least 10s and at most 24h";

/// A plan that was read and checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanFile {
    /// What the core needs, with every repeat written out.
    pub plan: Plan,
    /// Who the steps of one run contact, in order.
    pub names: Vec<String>,
}

impl PlanFile {
    /// Who a step contacts. Steps are counted across repeats, as the core does.
    #[must_use]
    pub fn name(&self, step: u32) -> &str {
        // `read` never returns a plan without steps.
        name_at(&self.names, step).unwrap_or_default()
    }
}

/// Who a step contacts, when `names` are the steps of one run. `None` means that there are no names.
#[must_use]
pub fn name_at(names: &[String], step: u32) -> Option<&str> {
    let at = (step as usize).checked_rem(names.len())?;
    names.get(at).map(String::as_str)
}

/// Whether a plan can have this name.
#[must_use]
pub fn good_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

/// What is wrong with a file, and where. The names in it are private, so this never repeats its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The line, counted from one.
    pub line: usize,
    /// What is wrong, or how to write it.
    pub reason: &'static str,
}

impl fmt::Display for Problem {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "line {}: {}", self.line, self.reason)
    }
}

/// Reads the text of a plan file.
///
/// # Errors
///
/// Returns every problem in the file. A plan with a problem is never used in part.
pub fn read(text: &str) -> Result<PlanFile, Vec<Problem>> {
    let mut problems = Vec::new();
    let (mut names, mut waits_ms) = (Vec::new(), Vec::new());
    let (mut runs, mut return_after_ms) = (None, None);
    for (index, line) in text.lines().enumerate() {
        let mut wrong = |reason| {
            problems.push(Problem {
                line: index + 1,
                reason,
            });
        };
        let instruction = line.split('#').next().unwrap_or_default();
        let words: Vec<&str> = instruction.split_whitespace().collect();
        match words[..] {
            [] => {}
            ["step", name, wait] => {
                if !good_name(name) {
                    wrong("a name has only lower-case letters, digits and hyphens");
                }
                waits_ms.push(read_wait(wait).unwrap_or_else(|reason| {
                    wrong(reason);
                    0
                }));
                names.push(name.to_owned());
                if names.len() == MOST_STEPS + 1 {
                    wrong("a plan has at most 40 steps");
                }
            }
            ["step", ..] => wrong("write a step as: step NAME WAIT, for example: step alex 5m"),
            ["repeat", _] if runs.is_some() => wrong("repeat is already given above"),
            ["repeat", "1"] => runs = Some(1),
            ["repeat", "2"] => runs = Some(2),
            ["repeat", "3"] => runs = Some(3),
            ["repeat", ..] => wrong("write how many times the steps run in all, 1 to 3, for example: repeat 3"),
            ["return", "after", _] if return_after_ms.is_some() => wrong("return after is already given above"),
            ["return", "after", wait] => match read_wait(wait) {
                Ok(after_ms) => return_after_ms = Some(after_ms),
                Err(reason) => wrong(reason),
            },
            ["return", ..] => {
                wrong(
                    "write when an acknowledged alert comes back as: return after WAIT, for example: return after 4h",
                );
            }
            _ => wrong("a line starts with step, repeat or return after, in lower case"),
        }
    }
    if text.len() > MOST_BYTES {
        let line = text.bytes().take(MOST_BYTES).filter(|byte| *byte == b'\n').count() + 1;
        let reason = "the file is longer than 5000 bytes";
        problems.push(Problem { line, reason });
    }
    if names.is_empty() && problems.is_empty() {
        let reason = "the plan has no step, so nobody would be contacted";
        problems.push(Problem { line: 1, reason });
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    let plan = Plan {
        // At most 40, as checked above.
        steps_per_pass: u32::try_from(names.len()).unwrap_or_default(),
        waits_ms: waits_ms.repeat(runs.unwrap_or(1)),
        return_after_ms,
    };
    Ok(PlanFile { plan, names })
}

/// A wait such as `5m`, in milliseconds.
fn read_wait(text: &str) -> Result<u64, &'static str> {
    let units = [('s', 1000), ('m', 60_000), ('h', 3_600_000)];
    let found = units
        .iter()
        .find_map(|(unit, ms)| Some((text.strip_suffix(*unit)?, *ms)));
    let (number, unit_ms) = found
        .filter(|(number, _)| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
        .ok_or("write a wait as a whole number and s, m or h, for example: 5m")?;
    // Only a number that is far too large can't be read here.
    let wait_ms = number.parse().ok().and_then(|number: u64| number.checked_mul(unit_ms));
    wait_ms
        .filter(|wait_ms| (SHORTEST_MS..=LONGEST_MS).contains(wait_ms))
        .ok_or(WAIT_RANGE)
}
