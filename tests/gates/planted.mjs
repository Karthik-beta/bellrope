// Bugs that the simulator of the whole pager must catch (SIM-6). Two of them were real ones.
//
// `node tools/planted.mjs` puts them in one at a time, every night, and shows how many seeds each one needed. `find` is
// in the file exactly once. Change it together with the code. `missed` says why the simulator can't see the bug, and
// `saved` names a file in crates/cloudflare/tests/failures that must show it too (SIM-5).

/** @type {{ bug: string, file: string, find: string, put: string, missed?: string, saved?: string }[]} */
export const PLANTED = [
  {
    bug: "KEEP-8: the last message goes out before the store was tried",
    file: "crates/cloudflare/src/pager.rs",
    find: "            host.wake_by(next_ms).await?;\n            // others",
    put: "            // others",
  },
  {
    bug: "KEEP-8: a refused message is tried again before the store was tried",
    file: "crates/cloudflare/src/pager.rs",
    find: "        host.wake_by(next_ms).await?;\n        // others",
    put: "        // others",
  },
  {
    bug: "KEEP-8: the message of a step goes out before the store was tried",
    file: "crates/cloudflare/src/pager.rs",
    find: "    host.wake_by(due_ms).await // storage\n}",
    put: "    let _ = due_ms; Ok(())\n}",
  },
  {
    bug: "KEEP-8: a run that would set the same alarm again stores nothing",
    file: "crates/cloudflare/src/alert.rs",
    find: "if self.changed.get() { alarm_at } else { first_alarm_at }",
    put: "if true { alarm_at } else { first_alarm_at }",
  },
  {
    bug: "KEEP-2: updates of the list of open alerts count in the order in which they arrive (found in #96)",
    file: "crates/cloudflare/src/saved.rs",
    find: "if version < self.version {",
    put: "if false && version < self.version {",
    saved: "list-updates-in-the-wrong-order.txt",
  },
  {
    bug: "ENG-4: the message of a step goes out although somebody just answered",
    file: "crates/cloudflare/src/alert.rs",
    find: "alert.status == Status::Open && alert.place == place) {",
    put: "alert.status == Status::Open && alert.place == place) && false {",
  },
  {
    bug: "PLAN-5: the last message goes out although the alert just started again (found in #103)",
    file: "crates/cloudflare/src/alert.rs",
    find: "if self.last_message_until().await?.is_none() {",
    put: "if self.last_message_until().await?.is_none() && false {",
  },
  {
    bug: "TEL-5: an earlier message takes the text of the new round (found by the simulator)",
    file: "crates/cloudflare/src/alert.rs",
    find: "let text = if now == Some(round) {",
    put: "let text = if now == Some(round) || true {",
  },
  {
    bug: "ENG-5: two runs send at once",
    file: "crates/cloudflare/src/alert.rs",
    find: "if busy(self.alive_ms.get(), now_ms) {",
    put: "if false && busy(self.alive_ms.get(), now_ms) {",
  },
  {
    bug: "ENG-7: a late timer counts before the message was sent, so a person is skipped",
    file: "crates/cloudflare/src/pager.rs",
    find: "        left = send(host, left).await?; // others\n        if left == 0 {",
    put: "        if left < MOST_MESSAGES || host.timers().await?.iter().all(|(due_ms, _)| *due_ms > host.now_ms()) {\n        left = send(host, left).await?;\n }\n        if left == 0 {",
  },
  {
    bug: "PLAN-5: the last message is tried only once",
    file: "crates/cloudflare/src/pager.rs",
    find: "if host.send_last_message().await || host.now_ms() >= until_ms {",
    put: "if host.send_last_message().await || true || host.now_ms() >= until_ms {",
  },
  {
    bug: "PLAN-5: nobody notes who has the last message",
    file: "crates/cloudflare/src/alert.rs",
    find: 'self.changing()?.put(vec![("told".into(), told)]).await?; // storage',
    put: "let _ = told;",
  },
  {
    bug: 'KEEP-2: "accepted" is said before the list of open alerts knows it',
    file: "crates/cloudflare/src/alert.rs",
    find: "            report(self).await?; // others\n\n",
    put: "",
  },
  {
    bug: "TEL-1: a stranger can answer",
    file: "crates/cloudflare/src/telegram.rs",
    find: "        return Outcome::Stranger;",
    put: "        let _ = Outcome::Stranger;",
  },
  {
    bug: "TEL-2: an old button is not refused by the adapter",
    file: "crates/cloudflare/src/telegram.rs",
    find: "saved.filter(|(alert, _)| alert.place.round == round)",
    put: "saved.filter(|(alert, _)| alert.place.round == round || true)",
    missed: "The core refuses the old button too, so no alert changes. Only the person reads a wrong reply",
  },
  {
    bug: "F-17: an alarm that failed sets no other",
    file: "crates/cloudflare/src/alert.rs",
    find: "                })\n            }\n        };\n        if let Some(due_ms)",
    put: "                })\n                .filter(|_| false)\n            }\n        };\n        if let Some(due_ms)",
  },
  {
    bug: "SEND-6: a sender's count is not saved",
    file: "crates/cloudflare/src/senders.rs",
    find: 'storage.put(vec![("full_ms".into(), full_ms)]).await?;',
    put: "let _ = full_ms;",
  },
  {
    bug: "KEEP-4: ended alerts are never deleted",
    file: "crates/cloudflare/src/pager.rs",
    find: "    host.delete().await?; // storage\n",
    put: "",
  },
  {
    bug: "TEL-2: rounds start again at one after a deletion",
    file: "crates/cloudflare/src/pager.rs",
    find: "now_ms.checked_sub(1).map(unused)",
    put: "now_ms.checked_sub(1).map(|_| unused(0))",
  },
  {
    bug: "ENG-8: a message that was taken after an answer is not in the history",
    file: "crates/cloudflare/src/pager.rs",
    find: "        return host.note(entry, place).await; // storage",
    put: "        let _ = entry; return Ok(());",
  },
  {
    bug: "ENG-6: a refused message is never tried again",
    file: "crates/cloudflare/src/pager.rs",
    find: "if let Some((place, started_ms, wait_ms)) = waiting.filter(ready) {",
    put: "if let Some((place, started_ms, wait_ms)) = waiting.filter(ready).filter(|_| false) {",
  },
];
