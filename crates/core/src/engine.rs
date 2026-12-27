//! The engine: one alert, contacted step by step until someone answers or the plan runs out.
//!
//! The promises (ENG-1 to ENG-8) are in `docs/engine.md`, and the model is `spec/engine.qnt`.

use alloc::vec::Vec;
use vstd::prelude::*;

verus! {

/// Who is contacted, reduced to what the engine needs. The adapter keeps names and channels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// How long each step waits for an answer, in milliseconds. A repeated plan is written out in full.
    pub waits_ms: Vec<u64>,
    /// How many steps the plan has before it repeats. Zero means that it doesn't repeat.
    pub steps_per_pass: u32,
    /// How long an acknowledged alert may stay unresolved before it comes back. `None` means forever.
    pub return_after_ms: Option<u64>,
}

/// One step of one round. Timers, messages and buttons carry it, so that an old one can't touch a newer step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// Goes up each time the alert starts over.
    pub round: u64,
    /// The step in the plan, from zero.
    pub step: u32,
}

/// Where an alert stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// People are being contacted.
    Open,
    /// Someone answered.
    Acknowledged,
    /// The problem is over.
    Resolved,
    /// The plan ran out before anyone answered.
    Unanswered,
}

/// What is saved for one alert.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Alert {
    /// Where the alert stands.
    pub status: Status,
    /// The current step, or the last one when the alert has ended.
    pub place: Place,
    /// Whether the channel took the message of this step.
    pub sent: bool,
    /// Whether the channel refused the message of this step, and the step waits before the plan repeats.
    pub refused: bool,
    /// Whether an acknowledged alert has a timer that brings it back.
    pub returns: bool,
}

/// A timer of one alert. Several may be waiting, and each may fire more than once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timer {
    /// A step ran out of time.
    Step(Place),
    /// An acknowledged alert comes back.
    Return {
        /// The round that was acknowledged.
        round: u64,
    },
}

/// How a person or the sender answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Someone is working on it.
    Acknowledge,
    /// The problem is over.
    Resolve,
}

/// Something that happened. The time is part of the event, so the core needs no clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The sender sent the alert's key.
    Received {
        /// The time, in milliseconds.
        now_ms: u64,
    },
    /// The channel took a message.
    Taken(Place),
    /// The channel refused a message.
    Refused {
        /// The step that the message belongs to.
        place: Place,
        /// The time, in milliseconds.
        now_ms: u64,
    },
    /// A timer fired.
    Fired {
        /// Which one.
        timer: Timer,
        /// The time, in milliseconds.
        now_ms: u64,
    },
    /// A person or the sender answered.
    Answered {
        /// The round that the button or request belongs to.
        round: u64,
        /// What they said.
        answer: Answer,
        /// The time, in milliseconds.
        now_ms: u64,
    },
    /// The program started again, so messages that were on their way are forgotten.
    Restarted,
}

/// What the history of an alert says. The adapter adds the time, and who it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// A round started.
    Opened,
    /// The channel took the message.
    Taken,
    /// The channel refused the message.
    Refused,
    /// The message was taken, and nobody answered in time.
    TimedOut,
    /// Time ran out before the channel took the message.
    Missed,
    /// Someone answered.
    Acknowledged,
    /// The problem is over.
    Resolved,
}

/// Something the adapter must do. Actions are carried out in order, and each finishes before the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Set a timer.
    SetTimer {
        /// Which one.
        timer: Timer,
        /// When it fires, in milliseconds.
        due_ms: u64,
    },
    /// Save the alert and a line of its history together, so that neither is ever without the other.
    Save {
        /// The new state.
        alert: Alert,
        /// What happened.
        entry: Entry,
        /// The step it happened in.
        at: Place,
    },
    /// Remove a timer that was handled.
    RemoveTimer(Timer),
    /// Send the message of a step. Its result comes back as `Taken` or `Refused`.
    Contact(Place),
}

/// The answer to one event. [`Decision::actions`] gives the order in which it is carried out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decision {
    /// The state after the event.
    pub alert: Option<Alert>,
    /// A timer to set, and when it fires, in milliseconds.
    pub set: Option<(Timer, u64)>,
    /// The alert must be saved, with this line of its history and the step it happened in.
    pub save: Option<(Entry, Place)>,
    /// A timer that was handled and can be removed.
    pub remove: Option<Timer>,
    /// The step whose message must be sent.
    pub contact: Option<Place>,
}

/// A time after a wait, or the end of time.
pub open spec fn later(now_ms: u64, wait_ms: u64) -> u64 {
    if now_ms + wait_ms > u64::MAX { u64::MAX } else { (now_ms + wait_ms) as u64 }
}

/// The round after this one. There are enough for a new one each millisecond for 500 million years.
pub open spec fn next_round(round: u64) -> u64 {
    if round < u64::MAX { (round + 1) as u64 } else { round }
}

/// A new round. A plan without steps can't contact anyone, so its alert is unanswered at once.
pub open spec fn opened(plan: Plan, round: u64) -> Alert {
    Alert {
        status: if plan.waits_ms@.len() > 0 { Status::Open } else { Status::Unanswered },
        place: Place { round, step: 0 },
        sent: false,
        refused: false,
        returns: false,
    }
}

/// Whether the plan repeats or ends after this step.
pub open spec fn ends_pass(plan: Plan, step: u32) -> bool {
    step == u32::MAX || step + 1 >= plan.waits_ms@.len()
        || (plan.steps_per_pass > 0 && (step + 1) % (plan.steps_per_pass as int) == 0)
}

/// The alert after its step ran out of time or was refused. After the last step it is unanswered.
pub open spec fn advanced(plan: Plan, alert: Alert) -> Alert {
    if alert.place.step + 1 < plan.waits_ms@.len() && alert.place.step < u32::MAX {
        let place = Place { step: (alert.place.step + 1) as u32, ..alert.place };
        Alert { place, sent: false, refused: false, ..alert }
    } else {
        Alert { status: Status::Unanswered, ..alert }
    }
}

/// The alert after an answer. Only an acknowledged one can come back.
pub open spec fn answered(plan: Plan, alert: Alert, answer: Answer) -> Alert {
    match answer {
        Answer::Acknowledge => Alert {
            status: Status::Acknowledged,
            returns: plan.return_after_ms is Some,
            ..alert
        },
        Answer::Resolve => Alert { status: Status::Resolved, returns: false, ..alert },
    }
}

/// The timer that an alert must have, and when it fires. An alert that has ended needs none.
pub open spec fn needed(plan: Plan, alert: Alert, now_ms: u64) -> Option<(Timer, u64)> {
    if alert.status is Open && alert.place.step < plan.waits_ms@.len() {
        Some((Timer::Step(alert.place), later(now_ms, plan.waits_ms@[alert.place.step as int])))
    } else if alert.status is Acknowledged && plan.return_after_ms is Some {
        Some((Timer::Return { round: alert.place.round }, later(now_ms, plan.return_after_ms->0)))
    } else {
        None
    }
}

/// Every change saves the alert, sets the timer it needs, and contacts its step if it is open.
pub open spec fn change(plan: Plan, alert: Alert, save: (Entry, Place), remove: Option<Timer>, now_ms: u64) -> Decision {
    Decision {
        alert: Some(alert),
        set: needed(plan, alert, now_ms),
        save: Some(save),
        remove,
        contact: if alert.status is Open { Some(alert.place) } else { None },
    }
}

/// Nothing changes and nothing is done.
pub open spec fn unchanged(saved: Option<Alert>) -> Decision {
    Decision { alert: saved, set: None, save: None, remove: None, contact: None }
}

/// Whether this step is the one that waits for an answer.
pub open spec fn waits(saved: Option<Alert>, place: Place) -> bool {
    saved is Some && saved->0.status is Open && saved->0.place == place
}

/// Whether this timer brings the alert back.
pub open spec fn comes_back(saved: Option<Alert>, timer: Timer) -> bool {
    saved is Some && saved->0.status is Acknowledged && saved->0.returns
        && timer == (Timer::Return { round: saved->0.place.round })
}

/// Whether an answer still counts. An acknowledged alert can only be resolved.
pub open spec fn counts(saved: Option<Alert>, round: u64, answer: Answer) -> bool {
    saved is Some && saved->0.place.round == round
        && (saved->0.status is Open || (saved->0.status is Acknowledged && answer is Resolve))
}

/// A list with one action, or none.
pub open spec fn listed(action: Option<Action>) -> Seq<Action> {
    if action is Some { seq![action->0] } else { seq![] }
}

/// The decision's list, one part at a time. A crash after any of them leaves a timer too many,
/// never an alert without one, and a message is sent only once all the rest is saved.
pub open spec fn in_order(decision: Decision) -> Seq<Action> {
    let set = if decision.set is Some {
        Some(Action::SetTimer { timer: (decision.set->0).0, due_ms: (decision.set->0).1 })
    } else { None };
    let save = if decision.save is Some && decision.alert is Some {
        Some(Action::Save { alert: decision.alert->0, entry: (decision.save->0).0, at: (decision.save->0).1 })
    } else { None };
    let remove = if decision.remove is Some { Some(Action::RemoveTimer(decision.remove->0)) } else { None };
    let contact = if decision.contact is Some { Some(Action::Contact(decision.contact->0)) } else { None };
    listed(set) + listed(save) + listed(remove) + listed(contact)
}

fn add(actions: &mut Vec<Action>, action: Option<Action>)
    ensures
        final(actions)@ == old(actions)@ + listed(action),
{
    if let Some(action) = action {
        actions.push(action);
    }
    assert(actions@ =~= old(actions)@ + listed(action));
}

impl Decision {
    /// What to do, in order: the new timer, then the alert, then the old timer, then the message.
    #[must_use]
    pub fn actions(&self) -> (actions: Vec<Action>)
        ensures
            actions@ == in_order(*self),
    {
        let mut set = None;
        if let Some((timer, due_ms)) = self.set {
            set = Some(Action::SetTimer { timer, due_ms });
        }
        let save = match (self.save, self.alert) {
            (Some((entry, at)), Some(alert)) => Some(Action::Save { alert, entry, at }),
            _ => None,
        };
        let mut remove = None;
        if let Some(timer) = self.remove {
            remove = Some(Action::RemoveTimer(timer));
        }
        let mut contact = None;
        if let Some(place) = self.contact {
            contact = Some(Action::Contact(place));
        }
        let mut actions = Vec::new();
        add(&mut actions, set);
        assert(actions@ =~= listed(set));
        add(&mut actions, save);
        add(&mut actions, remove);
        add(&mut actions, contact);
        actions
    }
}

/// Whether there is an alert, and it is saved.
pub open spec fn is_saved(decision: Decision) -> bool {
    decision.alert is Some && decision.save is Some
}

/// ENG-4: only an open alert contacts anyone, only for its own step, and only if that wasn't done.
pub open spec fn contacts_rightly(decision: Decision) -> bool {
    decision.contact is Some ==> {
        &&& waits(decision.alert, decision.contact->0)
        &&& !decision.alert->0.sent && !decision.alert->0.refused
    }
}

/// ENG-1 and ENG-4: an alert is never lost, nothing changes without being saved, and nobody is contacted wrongly.
pub open spec fn keeps_promises(saved: Option<Alert>, decision: Decision) -> bool {
    &&& saved is Some ==> decision.alert is Some
    &&& decision.alert != saved ==> is_saved(decision)
    &&& contacts_rightly(decision)
}

fn carry_out(plan: &Plan, alert: Alert, save: (Entry, Place), remove: Option<Timer>, now_ms: u64) -> (decision: Decision)
    ensures
        decision == change(*plan, alert, save, remove, now_ms),
        !(alert.status is Open && (alert.sent || alert.refused)) ==> is_saved(decision) && contacts_rightly(decision),
{
    let step = alert.place.step as usize;
    let mut set = None;
    match (alert.status, plan.return_after_ms) {
        (Status::Open, _) => if let Some(wait_ms) = plan.waits_ms.as_slice().get(step) {
            set = Some((Timer::Step(alert.place), now_ms.saturating_add(*wait_ms)));
        },
        (Status::Acknowledged, Some(wait_ms)) => {
            set = Some((Timer::Return { round: alert.place.round }, now_ms.saturating_add(wait_ms)));
        },
        _ => {},
    }
    let contact = if matches!(alert.status, Status::Open) { Some(alert.place) } else { None };
    Decision { alert: Some(alert), set, save: Some(save), remove, contact }
}

fn open(plan: &Plan, round: u64, remove: Option<Timer>, now_ms: u64) -> (decision: Decision)
    ensures
        decision == change(*plan, opened(*plan, round), (Entry::Opened, Place { round, step: 0 }), remove, now_ms),
        is_saved(decision) && contacts_rightly(decision),
{
    let place = Place { round, step: 0 };
    let status = if plan.waits_ms.is_empty() { Status::Unanswered } else { Status::Open };
    let alert = Alert { status, place, sent: false, refused: false, returns: false };
    carry_out(plan, alert, (Entry::Opened, place), remove, now_ms)
}

fn advance(plan: &Plan, alert: Alert, entry: Entry, now_ms: u64) -> (decision: Decision)
    ensures
        decision == change(
            *plan, advanced(*plan, alert), (entry, alert.place), Some(Timer::Step(alert.place)), now_ms),
        is_saved(decision) && contacts_rightly(decision),
{
    let next = match alert.place.step.checked_add(1) {
        Some(step) if (step as usize) < plan.waits_ms.len() => {
            Alert { place: Place { round: alert.place.round, step }, sent: false, refused: false, ..alert }
        },
        _ => Alert { status: Status::Unanswered, ..alert },
    };
    carry_out(plan, next, (entry, alert.place), Some(Timer::Step(alert.place)), now_ms)
}

/// What a refused message leads to. Before the plan repeats, the step waits as long as it would for an answer,
/// so that a short failure can't use up the whole plan.
pub open spec fn after_refusal(plan: Plan, alert: Alert, now_ms: u64) -> Decision {
    if !ends_pass(plan, alert.place.step) {
        change(plan, advanced(plan, alert), (Entry::Refused, alert.place), Some(Timer::Step(alert.place)), now_ms)
    } else if alert.refused {
        unchanged(Some(alert))
    } else {
        Decision {
            save: Some((Entry::Refused, alert.place)),
            ..unchanged(Some(Alert { refused: true, ..alert }))
        }
    }
}

fn refuse(plan: &Plan, alert: Alert, now_ms: u64) -> (decision: Decision)
    ensures
        decision == after_refusal(*plan, alert, now_ms),
        keeps_promises(Some(alert), decision),
{
    let goes_on = match alert.place.step.checked_add(1) {
        Some(next) => {
            (next as usize) < plan.waits_ms.len() && !matches!(next.checked_rem(plan.steps_per_pass), Some(0))
        },
        None => false,
    };
    if goes_on {
        return advance(plan, alert, Entry::Refused, now_ms);
    }
    let save = if alert.refused { None } else { Some((Entry::Refused, alert.place)) };
    Decision { alert: Some(Alert { refused: true, ..alert }), set: None, save, remove: None, contact: None }
}

fn same(left: Place, right: Place) -> (same: bool)
    ensures
        same == (left == right),
{
    left.round == right.round && left.step == right.step
}

fn fired(plan: &Plan, alert: Alert, timer: Timer, now_ms: u64) -> (decision: Decision)
    ensures
        decision == if timer is Step && waits(Some(alert), timer->Step_0) {
            let entry = if alert.sent { Entry::TimedOut } else { Entry::Missed };
            change(*plan, advanced(*plan, alert), (entry, alert.place), Some(timer), now_ms)
        } else if comes_back(Some(alert), timer) {
            let round = next_round(alert.place.round);
            change(*plan, opened(*plan, round), (Entry::Opened, Place { round, step: 0 }), Some(timer),
                now_ms)
        } else {
            Decision { remove: Some(timer), ..unchanged(Some(alert)) }
        },
        keeps_promises(Some(alert), decision),
{
    match timer {
        Timer::Step(place) if matches!(alert.status, Status::Open) && same(place, alert.place) => {
            advance(plan, alert, if alert.sent { Entry::TimedOut } else { Entry::Missed }, now_ms)
        },
        Timer::Return { round }
            if matches!(alert.status, Status::Acknowledged) && alert.returns && round == alert.place.round => {
            open(plan, round.saturating_add(1), Some(timer), now_ms)
        },
        _ => Decision { alert: Some(alert), set: None, save: None, remove: Some(timer), contact: None },
    }
}

fn answer_from(plan: &Plan, alert: Alert, round: u64, answer: Answer, now_ms: u64) -> (decision: Decision)
    ensures
        decision == if counts(Some(alert), round, answer) {
            let entry = if answer is Resolve { Entry::Resolved } else { Entry::Acknowledged };
            change(*plan, answered(*plan, alert, answer), (entry, alert.place), None, now_ms)
        } else {
            unchanged(Some(alert))
        },
        keeps_promises(Some(alert), decision),
{
    let unchanged = Decision { alert: Some(alert), set: None, save: None, remove: None, contact: None };
    if round != alert.place.round {
        return unchanged;
    }
    match (answer, alert.status) {
        (Answer::Acknowledge, Status::Open) => {
            let next = Alert { status: Status::Acknowledged, returns: plan.return_after_ms.is_some(), ..alert };
            carry_out(plan, next, (Entry::Acknowledged, alert.place), None, now_ms)
        },
        (Answer::Resolve, Status::Open | Status::Acknowledged) => {
            let next = Alert { status: Status::Resolved, returns: false, ..alert };
            carry_out(plan, next, (Entry::Resolved, alert.place), None, now_ms)
        },
        _ => unchanged,
    }
}

/// Decides what follows from an event. It never performs an action itself.
#[must_use]
pub fn decide(plan: &Plan, saved: Option<Alert>, event: Event) -> (decision: Decision)
    ensures
        keeps_promises(saved, decision),
        // ENG-7: the key of an open alert joins it. Any other starts a round.
        event is Received ==> decision == if saved is Some && saved->0.status is Open {
            unchanged(saved)
        } else {
            let round = if saved is Some { next_round(saved->0.place.round) } else { 0 };
            change(*plan, opened(*plan, round), (Entry::Opened, Place { round, step: 0 }), None, event->Received_now_ms)
        },
        // ENG-3, ENG-6: a step ends only when its own time runs out, or its own message is refused and the plan
        // doesn't repeat or end there.
        event is Refused ==> decision == if waits(saved, event->Refused_place) {
            after_refusal(*plan, saved->0, event->Refused_now_ms)
        } else {
            unchanged(saved)
        },
        // ENG-5: a step whose message was never taken is saved as missed. An old timer is only removed.
        event is Fired ==> decision == if event->timer is Step && waits(saved, event->timer->Step_0) {
            let entry = if saved->0.sent { Entry::TimedOut } else { Entry::Missed };
            change(*plan, advanced(*plan, saved->0), (entry, saved->0.place), Some(event->timer), event->Fired_now_ms)
        } else if comes_back(saved, event->timer) {
            let round = next_round(saved->0.place.round);
            change(*plan, opened(*plan, round), (Entry::Opened, Place { round, step: 0 }), Some(event->timer),
                event->Fired_now_ms)
        } else {
            Decision { remove: Some(event->timer), ..unchanged(saved) }
        },
        event is Taken ==> decision == if waits(saved, event->Taken_0) && !saved->0.sent {
            Decision {
                save: Some((Entry::Taken, saved->0.place)),
                ..unchanged(Some(Alert { sent: true, ..saved->0 }))
            }
        } else {
            unchanged(saved)
        },
        event is Answered ==> decision == if counts(saved, event->round, event->answer) {
            let entry = if event->answer is Resolve { Entry::Resolved } else { Entry::Acknowledged };
            change(*plan, answered(*plan, saved->0, event->answer), (entry, saved->0.place), None,
                event->Answered_now_ms)
        } else {
            unchanged(saved)
        },
        // A message that was forgotten in a crash is sent again.
        event is Restarted ==> decision == if saved is Some && saved->0.status is Open && !saved->0.sent
            && !saved->0.refused {
            Decision { contact: Some(saved->0.place), ..unchanged(saved) }
        } else {
            unchanged(saved)
        },
{
    let same_as_before = Decision { alert: saved, set: None, save: None, remove: None, contact: None };
    let Some(alert) = saved else {
        return match event {
            Event::Received { now_ms } => open(plan, 0, None, now_ms),
            Event::Fired { timer, .. } => Decision { remove: Some(timer), ..same_as_before },
            _ => same_as_before,
        };
    };
    let is_open = matches!(alert.status, Status::Open);
    match event {
        Event::Received { now_ms } if !is_open => open(plan, alert.place.round.saturating_add(1), None, now_ms),
        Event::Refused { place, now_ms } if is_open && same(place, alert.place) => refuse(plan, alert, now_ms),
        Event::Fired { timer, now_ms } => fired(plan, alert, timer, now_ms),
        Event::Taken(place) if is_open && !alert.sent && same(place, alert.place) => {
            let alert = Some(Alert { sent: true, ..alert });
            Decision { alert, save: Some((Entry::Taken, place)), ..same_as_before }
        },
        Event::Answered { round, answer, now_ms } => answer_from(plan, alert, round, answer, now_ms),
        Event::Restarted if is_open && !alert.sent && !alert.refused => {
            Decision { contact: Some(alert.place), ..same_as_before }
        },
        _ => same_as_before,
    }
}

} // verus!
#[cfg(test)]
mod tests {
    use super::{decide, Action, Alert, Answer, Decision, Entry, Event, Place, Plan, Status, Timer};
    use alloc::{vec, vec::Vec};

    const NOW: u64 = 1_000;

    fn plan() -> Plan {
        Plan {
            waits_ms: vec![10, 20],
            steps_per_pass: 0,
            return_after_ms: Some(50),
        }
    }

    fn at(round: u64, step: u32) -> Place {
        Place { round, step }
    }

    fn alert(status: Status, place: Place) -> Alert {
        Alert {
            status,
            place,
            sent: false,
            refused: false,
            returns: false,
        }
    }

    fn fired(timer: Timer) -> Event {
        Event::Fired { timer, now_ms: NOW }
    }

    fn answered(round: u64, answer: Answer) -> Event {
        Event::Answered {
            round,
            answer,
            now_ms: NOW,
        }
    }

    fn nothing(saved: Option<Alert>) -> Decision {
        Decision {
            alert: saved,
            set: None,
            save: None,
            remove: None,
            contact: None,
        }
    }

    #[test]
    fn a_new_alert_is_saved_after_its_timer_and_before_its_message() {
        let open = alert(Status::Open, at(0, 0));
        let decision = decide(&plan(), None, Event::Received { now_ms: NOW });
        assert_eq!(decision.alert, Some(open));
        assert_eq!(
            decision.actions(),
            vec![
                Action::SetTimer {
                    timer: Timer::Step(at(0, 0)),
                    due_ms: NOW + 10
                },
                Action::Save {
                    alert: open,
                    entry: Entry::Opened,
                    at: at(0, 0)
                },
                Action::Contact(at(0, 0)),
            ]
        );
    }

    #[test]
    fn the_key_of_an_open_alert_joins_it_and_any_other_starts_a_round() {
        let received = Event::Received { now_ms: NOW };
        let open = Some(alert(Status::Open, at(3, 1)));
        assert_eq!(decide(&plan(), open, received), nothing(open));
        for status in [Status::Acknowledged, Status::Resolved, Status::Unanswered] {
            let decision = decide(&plan(), Some(alert(status, at(3, 1))), received);
            assert_eq!(decision.alert, Some(alert(Status::Open, at(4, 0))));
        }
    }

    #[test]
    fn a_step_without_an_answer_leads_to_the_next_and_the_last_to_unanswered() {
        let mut open = alert(Status::Open, at(0, 0));
        open.sent = true;
        let next = decide(&plan(), Some(open), fired(Timer::Step(at(0, 0))));
        assert_eq!(next.alert, Some(alert(Status::Open, at(0, 1))));
        assert_eq!(next.set, Some((Timer::Step(at(0, 1)), NOW + 20)));
        assert_eq!(next.save, Some((Entry::TimedOut, at(0, 0))));
        assert_eq!(next.remove, Some(Timer::Step(at(0, 0))));
        assert_eq!(next.contact, Some(at(0, 1)));

        let last = decide(&plan(), next.alert, fired(Timer::Step(at(0, 1))));
        assert_eq!(last.alert, Some(alert(Status::Unanswered, at(0, 1))));
        assert_eq!(last.save, Some((Entry::Missed, at(0, 1))));
        assert_eq!((last.set, last.contact), (None, None));
        assert_eq!(last.actions().len(), 2);
    }

    #[test]
    fn a_refused_message_leads_to_the_next_step_at_once() {
        let open = Some(alert(Status::Open, at(0, 0)));
        let refused = |place| Event::Refused { place, now_ms: NOW };
        let next = decide(&plan(), open, refused(at(0, 0)));
        assert_eq!(next.save, Some((Entry::Refused, at(0, 0))));
        assert_eq!(next.contact, Some(at(0, 1)));
        let last = decide(&plan(), next.alert, refused(at(0, 1)));
        assert_eq!(
            last.alert.map(|alert| alert.status),
            Some(Status::Open),
            "the last step waits"
        );
    }

    #[test]
    fn before_the_plan_repeats_or_ends_a_refused_message_waits_first() {
        let twice = Plan {
            waits_ms: vec![10; 4],
            steps_per_pass: 2,
            return_after_ms: None,
        };
        for (step, waits) in [(0, false), (1, true), (2, false), (3, true)] {
            let open = alert(Status::Open, at(0, step));
            let refused = Event::Refused {
                place: at(0, step),
                now_ms: NOW,
            };
            let once = decide(&twice, Some(open), refused);
            assert_eq!(once.save, Some((Entry::Refused, at(0, step))));
            assert_eq!(once.contact.is_none(), waits, "step {step}");
            if waits {
                assert_eq!(once.alert, Some(Alert { refused: true, ..open }));
                assert_eq!((once.set, once.remove), (None, None), "its timer stays");
                assert_eq!(decide(&twice, once.alert, refused), nothing(once.alert));
                assert_eq!(decide(&twice, once.alert, Event::Restarted), nothing(once.alert));
            }
        }
        let mut waiting = alert(Status::Open, at(0, 1));
        waiting.refused = true;
        let next = decide(&twice, Some(waiting), fired(Timer::Step(at(0, 1))));
        assert_eq!(next.alert, Some(alert(Status::Open, at(0, 2))));
        assert_eq!(next.save, Some((Entry::Missed, at(0, 1))));
    }

    #[test]
    fn a_message_that_was_taken_is_saved_once() {
        let open = alert(Status::Open, at(0, 0));
        let taken = decide(&plan(), Some(open), Event::Taken(at(0, 0)));
        assert_eq!(taken.alert, Some(Alert { sent: true, ..open }));
        assert_eq!(taken.save, Some((Entry::Taken, at(0, 0))));
        assert_eq!(
            decide(&plan(), taken.alert, Event::Taken(at(0, 0))),
            nothing(taken.alert)
        );
    }

    #[test]
    fn whatever_belongs_to_another_step_or_round_changes_nothing() {
        let open = Some(alert(Status::Open, at(2, 1)));
        for place in [at(1, 1), at(2, 0)] {
            let refused = Event::Refused { place, now_ms: NOW };
            assert_eq!(decide(&plan(), open, refused), nothing(open));
            assert_eq!(decide(&plan(), open, Event::Taken(place)), nothing(open));
            let timer = Timer::Step(place);
            let removed = Decision {
                remove: Some(timer),
                ..nothing(open)
            };
            assert_eq!(decide(&plan(), open, fired(timer)), removed);
        }
        for answer in [Answer::Acknowledge, Answer::Resolve] {
            assert_eq!(decide(&plan(), open, answered(1, answer)), nothing(open));
        }
    }

    #[test]
    fn an_answer_ends_the_contacts_and_only_resolving_follows_it() {
        let open = alert(Status::Open, at(0, 1));
        let once = decide(&plan(), Some(open), answered(0, Answer::Acknowledge));
        let expected = Alert {
            status: Status::Acknowledged,
            returns: true,
            ..open
        };
        assert_eq!(once.alert, Some(expected));
        assert_eq!(once.set, Some((Timer::Return { round: 0 }, NOW + 50)));
        assert_eq!((once.save, once.contact), (Some((Entry::Acknowledged, at(0, 1))), None));
        assert_eq!(
            decide(&plan(), once.alert, answered(0, Answer::Acknowledge)),
            nothing(once.alert)
        );

        for saved in [once.alert, Some(open)] {
            let over = decide(&plan(), saved, answered(0, Answer::Resolve));
            assert_eq!(over.alert, Some(alert(Status::Resolved, at(0, 1))));
            assert_eq!((over.set, over.save), (None, Some((Entry::Resolved, at(0, 1)))));
            assert_eq!(
                decide(&plan(), over.alert, answered(0, Answer::Resolve)),
                nothing(over.alert)
            );
        }
    }

    #[test]
    fn an_acknowledged_alert_comes_back_only_if_the_plan_says_so() {
        let timer = Timer::Return { round: 0 };
        let mut quiet = alert(Status::Acknowledged, at(0, 1));
        let removed = |saved| Decision {
            remove: Some(timer),
            ..nothing(saved)
        };
        assert_eq!(decide(&plan(), Some(quiet), fired(timer)), removed(Some(quiet)));
        quiet.returns = true;
        let back = decide(&plan(), Some(quiet), fired(timer));
        assert_eq!(back.alert, Some(alert(Status::Open, at(1, 0))));
        assert_eq!(back.remove, Some(timer));
        quiet.place.round = 1;
        assert_eq!(decide(&plan(), Some(quiet), fired(timer)), removed(Some(quiet)));
        quiet.place.round = 0;
        quiet.status = Status::Resolved;
        assert_eq!(decide(&plan(), Some(quiet), fired(timer)), removed(Some(quiet)));

        let mut forever = plan();
        forever.return_after_ms = None;
        let open = Some(alert(Status::Open, at(0, 0)));
        let answer = decide(&forever, open, answered(0, Answer::Acknowledge));
        assert_eq!(answer.alert, Some(alert(Status::Acknowledged, at(0, 0))));
        assert_eq!(answer.set, None);
    }

    #[test]
    fn after_a_restart_only_a_message_that_was_not_taken_is_sent_again() {
        let mut open = alert(Status::Open, at(0, 1));
        let again = decide(&plan(), Some(open), Event::Restarted);
        assert_eq!(again.contact, Some(at(0, 1)));
        assert_eq!(again.actions(), vec![Action::Contact(at(0, 1))]);
        open.sent = true;
        assert_eq!(decide(&plan(), Some(open), Event::Restarted), nothing(Some(open)));
        let over = Some(alert(Status::Resolved, at(0, 1)));
        assert_eq!(decide(&plan(), over, Event::Restarted), nothing(over));
    }

    #[test]
    fn without_an_alert_only_its_key_starts_one() {
        let timer = Timer::Step(at(0, 0));
        let removed = Decision {
            remove: Some(timer),
            ..nothing(None)
        };
        assert_eq!(decide(&plan(), None, fired(timer)), removed);
        for event in [Event::Restarted, Event::Taken(at(0, 0)), answered(0, Answer::Resolve)] {
            assert_eq!(decide(&plan(), None, event), nothing(None));
        }
    }

    #[test]
    fn a_plan_without_steps_is_unanswered_at_once() {
        let empty = Plan {
            waits_ms: Vec::new(),
            steps_per_pass: 0,
            return_after_ms: None,
        };
        let decision = decide(&empty, None, Event::Received { now_ms: NOW });
        assert_eq!(decision.alert, Some(alert(Status::Unanswered, at(0, 0))));
        assert_eq!((decision.set, decision.contact), (None, None));
    }
}
