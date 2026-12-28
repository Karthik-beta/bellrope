//! Writes down what happens with each seed, so that two versions can be compared (SIM-7). `tools/behaviour.mjs` runs it
//! on the base and on a pull request, both times with the pull request's simulator, and reads the file.
//!
//! An even seed has no faults. Each choice has a stream of its own, see `Cloud::apart`.

use super::{Cloud, Seen};
use crate::{look, trouble_in, START_MS};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

/// Goes up when a line means something else.
const FORMAT: u32 = 1;

/// A message: the chat, the round and step or neither for the last one, and when it left.
type Contact = (i64, Option<(u64, u32)>, u64);

/// One line: who was contacted and when, how each alert ended, and how many rows were written.
fn of(seed: u64) -> String {
    let cloud = Cloud::apart(seed);
    cloud.quiet.set(seed.is_multiple_of(2));
    let run = trouble_in(&cloud, false);
    let cloud = &run.cloud;
    let mut keys = run.keys();
    // Whether it breaks a rule is for the other tests. Here only what happens counts.
    let _ = run.calm(&keys);
    keys.extend(run.damaged.iter().cloned());
    let ends = look(cloud, &keys);
    let messages = cloud.messages.borrow();
    let mut contacts: BTreeMap<&str, Vec<Contact>> = BTreeMap::new();
    let mut pressed: BTreeMap<String, BTreeSet<u64>> = BTreeMap::new();
    for (at_ms, event) in cloud.seen.borrow().iter() {
        match event {
            Seen::Message(at) => {
                let message = &messages[*at];
                let line = (message.chat, message.place, at_ms - START_MS);
                contacts.entry(&message.key).or_default().push(line);
            }
            Seen::Pressed { key, round, .. } => {
                pressed.entry(key.clone()).or_default().insert(*round);
            }
            _ => {}
        }
    }
    let alerts: BTreeMap<&String, serde_json::Value> = keys
        .iter()
        .map(|key| {
            let contacts = contacts.remove(key.as_str()).unwrap_or_default();
            let pressed = pressed.remove(key).unwrap_or_default();
            let end = ends.get(key);
            // A round's number is the time when it began. Only which round it is may count, so they are counted from 1.
            let mut rounds: BTreeSet<u64> = contacts.iter().filter_map(|(_, place, _)| Some((*place)?.0)).collect();
            rounds.extend(&pressed);
            rounds.extend(end.map(|(_, round, _)| *round).filter(|round| *round > 0));
            let nth = |round: u64| rounds.range(..=round).count();
            let end = end.map_or_else(
                || "unreadable".into(),
                |(status, round, _)| format!("{status} in round {}", nth(*round)),
            );
            let contacts: Vec<_> = contacts
                .iter()
                .map(|(chat, place, at_ms)| {
                    let place = place.map_or_else(|| "last".into(), |(round, step)| format!("{}/{step}", nth(round)));
                    json!([chat, place, at_ms])
                })
                .collect();
            let pressed: Vec<_> = pressed.iter().map(|round| nth(*round)).collect();
            (key, json!({ "contacts": contacts, "end": end, "pressed": pressed }))
        })
        .collect();
    let line = json!({ "seed": seed, "rows": cloud.rows.get(), "alerts": alerts }).to_string();
    drop(messages);
    cloud.close();
    line
}

fn number(name: &str) -> Option<u64> {
    let text = std::env::var(name).ok()?;
    Some(text.parse().expect("a whole number"))
}

/// Writes the seeds from `BELLROPE_HISTORY_FROM` up to `BELLROPE_HISTORY_SEEDS`. Without a file to write, checks that
/// the same seed gives the same history, and that it says something.
pub fn export() {
    let Ok(path) = std::env::var("BELLROPE_HISTORY") else {
        for seed in [0, 1] {
            let line = of(seed);
            assert_eq!(line, of(seed), "the same seed must give the same history");
            assert!(line.contains(r#""contacts":[["#), "nobody was contacted: {line}");
        }
        return;
    };
    let seeds = number("BELLROPE_HISTORY_SEEDS").expect("BELLROPE_HISTORY_SEEDS");
    let from = number("BELLROPE_HISTORY_FROM").unwrap_or(0);
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let mut lines: Vec<(u64, String)> = std::thread::scope(|scope| {
        let parts: Vec<_> = (0..threads as u64)
            .map(|first| {
                scope.spawn(move || {
                    let seeds = (from + first..seeds).step_by(threads);
                    seeds.map(|seed| (seed, of(seed))).collect::<Vec<_>>()
                })
            })
            .collect();
        parts.into_iter().flat_map(|part| part.join().unwrap()).collect()
    });
    lines.sort_unstable();
    let mut text = format!("{}\n", json!({ "format": FORMAT, "seeds": seeds }));
    for (_, line) in lines {
        writeln!(text, "{line}").unwrap();
    }
    std::fs::write(path, text).expect("the history can be written");
}
