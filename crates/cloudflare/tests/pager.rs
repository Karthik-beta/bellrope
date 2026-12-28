//! One alert from start to end, in memory and without real waiting, with a crash after every change.

mod pocket;

use bellrope_cloudflare::pager::{
    alarm_at, busy, first_alarm_at, handle, report, retry_at, wake, KEEP_MS, LAST_MESSAGE_EVERY_MS, MOST_MESSAGES,
    RETRY_MS,
};
use bellrope_core::engine::{Alert, Answer, Entry, Event, Place, Plan, Status, Timer};
use pocket::{now, Crash, Pocket};

fn plan(waits_ms: &[u64], return_after_ms: Option<u64>) -> Plan {
    Plan {
        waits_ms: waits_ms.to_vec(),
        steps_per_pass: 0,
        return_after_ms,
    }
}

fn receive(host: &Pocket, plan: &Plan) -> Result<Option<Alert>, Crash> {
    let now_ms = host.now_ms.get();
    let alert = now(handle(host, Some(plan), Event::Received { now_ms }))?;
    now(report(host))?;
    Ok(alert)
}

fn answer(host: &Pocket, answer: Answer) -> Result<Option<Alert>, Crash> {
    let round = host.alert().map_or(0, |alert| alert.place.round);
    let now_ms = host.now_ms.get();
    let alert = now(handle(host, None, Event::Answered { round, answer, now_ms }))?;
    now(report(host))?;
    Ok(alert)
}

/// Runs the program whenever its alarm is due, until `until_ms`. A crash starts it again, as Cloudflare does.
fn run(host: &Pocket, until_ms: u64) {
    for _ in 0..200 {
        let Some(alarm_ms) = host.alarm_ms.get().filter(|alarm_ms| *alarm_ms <= until_ms) else {
            host.now_ms.set(until_ms);
            return;
        };
        host.now_ms.set(host.now_ms.get().max(alarm_ms));
        host.alarm_ms.set(None);
        if let Ok(next) = now(wake(host)) {
            // A request can have asked for an earlier wake in the meantime.
            let next = next.into_iter().chain(host.alarm_ms.get()).min();
            host.alarm_ms.set(next);
        } else {
            host.changes_left.set(None);
            host.alarm_ms.set(Some(host.now_ms.get()));
        }
    }
    unreachable!("the program never comes to rest");
}

fn steps(host: &Pocket) -> Vec<u32> {
    host.messages.borrow().iter().map(|place| place.step).collect()
}

fn status(host: &Pocket) -> Option<Status> {
    host.alert().map(|alert| alert.status)
}

#[test]
fn everyone_is_contacted_in_order_and_then_told_that_nobody_answered() {
    let host = Pocket::default();
    receive(&host, &plan(&[10, 20], None)).unwrap();
    assert!(steps(&host).is_empty(), "the sender doesn't wait for the message");
    run(&host, 9);
    assert_eq!(steps(&host), [0]);
    run(&host, 29);
    assert_eq!((steps(&host), status(&host)), (vec![0, 1], Some(Status::Open)));
    run(&host, 100);
    assert_eq!(status(&host), Some(Status::Unanswered));
    assert_eq!((steps(&host).len(), host.last_messages.get()), (2, 1));
    assert!(host.timers.borrow().is_empty());
    assert_eq!(host.alarm_ms.get(), Some(30 + LAST_MESSAGE_EVERY_MS));
    run(&host, 30 + LAST_MESSAGE_EVERY_MS);
    assert_eq!(host.alarm_ms.get(), Some(30 + KEEP_MS), "only its deletion is left");
    assert_eq!((steps(&host).len(), host.last_messages.get()), (2, 1));
    let place = |step| Place { round: 0, step };
    assert_eq!(
        *host.history.borrow(),
        [
            (Entry::Opened, place(0)),
            (Entry::Taken, place(0)),
            (Entry::TimedOut, place(0)),
            (Entry::Taken, place(1)),
            (Entry::TimedOut, place(1)),
        ]
    );
}

#[test]
fn a_refused_message_leads_to_the_next_person_without_waiting() {
    let host = Pocket::default();
    host.refuses.borrow_mut().extend([0, 1]);
    receive(&host, &plan(&[1_000, 1_000, 1_000], None)).unwrap();
    run(&host, 0);
    assert_eq!(steps(&host), [0, 1, 2]);
}

/// Two people, and the plan runs three times. A channel that refuses everything can't use it up early.
#[test]
fn a_channel_that_refuses_everything_takes_as_long_as_the_plan_waits() {
    let host = Pocket::default();
    host.refuses.borrow_mut().extend(0..4);
    let mut plan = plan(&[10; 6], None);
    plan.steps_per_pass = 2;
    receive(&host, &plan).unwrap();
    run(&host, 9);
    assert_eq!(steps(&host), [0, 1], "the second person is reached at once");
    run(&host, 19);
    assert_eq!(
        steps(&host),
        [0, 1, 1, 2, 3],
        "then the plan waits before it repeats, and tries again"
    );
    run(&host, 20);
    assert_eq!(steps(&host), [0, 1, 1, 2, 3, 3, 4]);
    host.refuses.borrow_mut().insert(5);
    run(&host, 39);
    assert_eq!((steps(&host).len(), status(&host)), (8, Some(Status::Open)));
    run(&host, 40);
    assert_eq!((status(&host), host.last_messages.get()), (Some(Status::Unanswered), 1));
}

/// One person, and a channel that refuses the first message. A short failure must not cost the only contact.
#[test]
fn a_refused_message_is_tried_again_while_its_step_waits() {
    const SECOND: u64 = 1_000;
    let host = Pocket::default();
    host.refuses.borrow_mut().insert(0);
    receive(&host, &plan(&[600 * SECOND], None)).unwrap();
    let mut tries = Vec::new();
    for second in 0..=600 {
        let before = steps(&host).len();
        run(&host, second * SECOND);
        tries.extend((before..steps(&host).len()).map(|_| second));
    }
    assert_eq!(tries, [0, 30, 120, 480, 600]);
    assert_eq!(status(&host), Some(Status::Unanswered));

    receive(&host, &plan(&[600 * SECOND], None)).unwrap();
    run(&host, 640 * SECOND);
    host.refuses.take();
    run(&host, 720 * SECOND);
    let last = |host: &Pocket| host.history.borrow().last().map(|(entry, _)| *entry);
    assert_eq!(last(&host), Some(Entry::Taken));
    let sent = steps(&host).len();
    run(&host, 1_319 * SECOND);
    assert_eq!(
        (status(&host), steps(&host).len()),
        (Some(Status::Open), sent),
        "the person has the whole ten minutes, and gets it once"
    );
    run(&host, 1_320 * SECOND);
    assert_eq!(
        (status(&host), last(&host)),
        (Some(Status::Unanswered), Some(Entry::TimedOut))
    );
}

#[test]
fn a_message_that_goes_out_late_still_leaves_time_to_answer() {
    const MINUTE: u64 = 60_000;
    let host = Pocket::default();
    receive(&host, &plan(&[5 * MINUTE, 5 * MINUTE], None)).unwrap();
    // Nothing ran for an hour.
    host.now_ms.set(60 * MINUTE);
    run(&host, 65 * MINUTE - 1);
    assert_eq!((steps(&host), status(&host)), (vec![0], Some(Status::Open)));
    run(&host, 70 * MINUTE - 1);
    assert_eq!((steps(&host), status(&host)), (vec![0, 1], Some(Status::Open)));
}

#[test]
fn the_wait_starts_again_only_after_a_minute_or_half_of_it() {
    const MINUTE: u64 = 60_000;
    for (wait_ms, limit_ms) in [(5 * MINUTE, MINUTE), (MINUTE, MINUTE / 2)] {
        for (late_ms, due_ms) in [(limit_ms, wait_ms), (limit_ms + 1, limit_ms + 1 + wait_ms)] {
            let host = Pocket::default();
            receive(&host, &plan(&[wait_ms], None)).unwrap();
            host.now_ms.set(late_ms);
            assert_eq!(
                now(wake(&host)),
                Ok(Some(due_ms)),
                "{late_ms} ms late with a wait of {wait_ms} ms"
            );
        }
    }
}

#[test]
fn a_new_round_drops_the_last_message_of_the_one_before() {
    let host = Pocket::default();
    host.refuses_last.set(true);
    receive(&host, &plan(&[10], None)).unwrap();
    run(&host, 20);
    assert_eq!((status(&host), host.last_messages.get()), (Some(Status::Unanswered), 1));
    receive(&host, &plan(&[KEEP_MS], None)).unwrap();
    run(&host, KEEP_MS / 2);
    assert_eq!((status(&host), host.last_messages.get()), (Some(Status::Open), 1));
}

#[test]
fn the_last_message_is_tried_until_the_channel_takes_it() {
    const MINUTE: u64 = 60_000;
    let host = Pocket::default();
    host.refuses_last.set(true);
    receive(&host, &plan(&[10], None)).unwrap();
    run(&host, 10);
    assert_eq!((status(&host), host.last_messages.get()), (Some(Status::Unanswered), 1));
    assert_eq!(
        host.listed_ms.get(),
        Some(10 + 5 * MINUTE),
        "the check each minute knows of it"
    );
    run(&host, 9 * MINUTE);
    assert_eq!(host.last_messages.get(), 2);
    host.refuses_last.set(false);
    run(&host, 100 * MINUTE);
    assert_eq!((host.last_messages.get(), host.listed_ms.get()), (3, None));
}

/// Cloudflare's free plan allows 50 requests in one run.
#[test]
fn a_run_that_sent_all_it_may_goes_on_in_the_next_one() {
    let host = Pocket::default();
    host.refuses.borrow_mut().extend(0..45);
    receive(&host, &plan(&[1_000; 50], None)).unwrap();
    assert_eq!(now(wake(&host)), Ok(Some(0)));
    assert_eq!(host.messages.borrow().len(), MOST_MESSAGES as usize);
    assert_eq!(host.listed_ms.get(), Some(0), "the check each minute knows of the rest");
    assert_eq!(now(wake(&host)), Ok(Some(1_000)));
    assert_eq!(steps(&host), (0..46).collect::<Vec<_>>());
}

#[test]
fn an_answer_is_shown_in_the_earlier_messages_at_once_and_within_the_limit() {
    for reply in [Answer::Acknowledge, Answer::Resolve] {
        let host = Pocket::default();
        receive(&host, &plan(&[1_000], None)).unwrap();
        run(&host, 5);
        host.unshown.set(100);
        answer(&host, reply).unwrap();
        assert_eq!(
            (host.alarm_ms.get(), host.shown.get()),
            (Some(5), 0),
            "whoever answered doesn't wait"
        );
        let shown = [(); 4].map(|()| {
            now(wake(&host)).unwrap();
            host.shown.get()
        });
        assert_eq!(shown, [MOST_MESSAGES, 2 * MOST_MESSAGES, 100, 100]);
    }
}

#[test]
fn the_last_message_gets_a_run_of_its_own() {
    let host = Pocket::default();
    host.refuses.borrow_mut().insert(0);
    receive(&host, &plan(&[10], None)).unwrap();
    assert_eq!(now(wake(&host)), Ok(Some(10)));
    // The refused message is tried once more, and then the step's time is over.
    host.now_ms.set(50);
    assert_eq!(now(wake(&host)), Ok(Some(50)));
    assert_eq!((steps(&host), host.last_messages.get()), (vec![0, 0], 0));
    assert_eq!(
        (status(&host), host.listed_ms.get()),
        (Some(Status::Unanswered), Some(50))
    );
    assert_eq!(now(wake(&host)), Ok(Some(50 + KEEP_MS)));
    assert_eq!((host.last_messages.get(), host.listed_ms.get()), (1, None));
}

#[test]
fn the_last_message_is_given_up_after_an_hour() {
    const HOUR: u64 = 60 * 60_000;
    let host = Pocket::default();
    host.refuses_last.set(true);
    receive(&host, &plan(&[10], None)).unwrap();
    run(&host, HOUR + 9);
    assert_eq!((host.last_messages.get(), host.listed_ms.get()), (12, Some(HOUR + 10)));
    run(&host, 9 * HOUR);
    assert_eq!((host.last_messages.get(), host.listed_ms.get()), (13, None));
}

#[test]
fn after_an_answer_nobody_else_is_contacted() {
    for reply in [Answer::Acknowledge, Answer::Resolve] {
        let host = Pocket::default();
        receive(&host, &plan(&[10, 10], None)).unwrap();
        run(&host, 5);
        answer(&host, reply).unwrap();
        run(&host, 1_000);
        assert_eq!((steps(&host), host.last_messages.get()), (vec![0], 0));
        assert!(host.timers.borrow().is_empty());
    }
}

/// ENG-8: the message was sent, so the history says so, although it changes nothing any more.
#[test]
fn a_message_that_was_on_its_way_during_the_answer_is_in_the_history() {
    for (refused, entry) in [(false, Entry::Taken), (true, Entry::Refused)] {
        let host = Pocket::default();
        host.refuses.borrow_mut().extend(refused.then_some(0));
        receive(&host, &plan(&[10, 10], None)).unwrap();
        host.resolved_meanwhile.set(true);
        run(&host, 100);
        let place = Place { round: 0, step: 0 };
        assert_eq!(*host.history.borrow(), [(Entry::Opened, place), (entry, place)]);
        assert_eq!((steps(&host), status(&host)), (vec![0], Some(Status::Resolved)));
        assert_eq!(host.changed_ms.get(), Some(0), "it is deleted 30 days after it ended");
    }
}

#[test]
fn an_answer_before_the_first_message_stops_it() {
    let host = Pocket::default();
    receive(&host, &plan(&[10], None)).unwrap();
    answer(&host, Answer::Resolve).unwrap();
    run(&host, 1_000);
    assert_eq!(steps(&host), [0; 0]);
}

#[test]
fn an_acknowledged_alert_comes_back_and_a_resolved_one_does_not() {
    let host = Pocket::default();
    receive(&host, &plan(&[10], Some(50))).unwrap();
    run(&host, 5);
    answer(&host, Answer::Acknowledge).unwrap();
    run(&host, 54);
    assert_eq!(status(&host), Some(Status::Acknowledged));
    run(&host, 55);
    assert_eq!((status(&host), steps(&host).len()), (Some(Status::Open), 2));
    answer(&host, Answer::Resolve).unwrap();
    run(&host, 1_000);
    assert_eq!((status(&host), steps(&host).len()), (Some(Status::Resolved), 2));
}

#[test]
fn an_open_alert_keeps_its_plan_and_a_new_round_takes_the_new_one() {
    let host = Pocket::default();
    receive(&host, &plan(&[10], None)).unwrap();
    receive(&host, &plan(&[10, 10, 10], None)).unwrap();
    run(&host, 10);
    assert_eq!((steps(&host).len(), status(&host)), (1, Some(Status::Unanswered)));
    receive(&host, &plan(&[10, 10, 10], None)).unwrap();
    run(&host, 1_000);
    assert_eq!(steps(&host).len(), 4);
}

/// Where the crash comes: after this many changes, counted from the start of the alert.
#[test]
fn a_crash_after_any_change_loses_no_alert_and_skips_nobody() {
    for return_after_ms in [None, Some(5)] {
        for changes in 0..40 {
            let host = Pocket::default();
            let plan = plan(&[10, 10, 10], return_after_ms);
            host.refuses.borrow_mut().extend([1, 2]);
            host.changes_left.set(Some(changes));
            if receive(&host, &plan).is_err() {
                // The sender got no "accepted", so it sends again.
                host.changes_left.set(None);
                receive(&host, &plan).unwrap();
            }
            run(&host, 1_000);
            assert_eq!(status(&host), Some(Status::Unanswered), "crash after {changes} changes");
            let mut reached = steps(&host);
            reached.dedup();
            assert_eq!(reached, [0, 1, 2], "crash after {changes} changes");
            assert!(
                (1..=2).contains(&host.last_messages.get()),
                "crash after {changes} changes"
            );
            assert!(host.timers.borrow().is_empty(), "crash after {changes} changes");
            assert_eq!(host.listed_ms.get(), None, "crash after {changes} changes");
        }
    }
}

#[test]
fn a_crash_while_answering_keeps_the_alert_until_the_answer_is_repeated() {
    for changes in 0..5 {
        let host = Pocket::default();
        receive(&host, &plan(&[10, 10], Some(50))).unwrap();
        run(&host, 5);
        host.changes_left.set(Some(changes));
        let crashed = answer(&host, Answer::Acknowledge).is_err();
        host.changes_left.set(None);
        if crashed && status(&host) == Some(Status::Open) {
            run(&host, 15);
            assert_eq!(steps(&host), [0, 1], "the next person is still contacted");
        } else {
            run(&host, 54);
            assert_eq!((status(&host), steps(&host)), (Some(Status::Acknowledged), vec![0]));
        }
    }
}

#[test]
fn a_timer_left_behind_by_an_alert_that_was_never_saved_goes_away() {
    for changes in 0..3 {
        let host = Pocket::default();
        host.changes_left.set(Some(changes));
        assert_eq!(receive(&host, &plan(&[10], None)), Err(Crash));
        host.changes_left.set(None);
        run(&host, 1_000);
        assert_eq!((status(&host), steps(&host)), (None, vec![]));
        assert_eq!(*host.timers.borrow(), []);
        assert_eq!(host.alarm_ms.get(), None);
    }
}

#[test]
fn the_list_of_open_alerts_knows_when_each_one_is_due() {
    let host = Pocket::default();
    host.now_ms.set(100);
    receive(&host, &plan(&[10], Some(50))).unwrap();
    assert_eq!(host.listed_ms.get(), Some(100), "its message is due now");
    run(&host, 101);
    assert_eq!(host.listed_ms.get(), Some(110), "its step ends then");
    answer(&host, Answer::Acknowledge).unwrap();
    run(&host, 110);
    assert_eq!(host.listed_ms.get(), Some(151), "it comes back then");
    answer(&host, Answer::Resolve).unwrap();
    run(&host, 200);
    assert_eq!(host.listed_ms.get(), None);
}

/// Calls between two objects can overtake each other (SIM-1). `end` brings the alert from one round to the next.
fn told_in_any_order(return_after_ms: Option<u64>, end: impl Fn(&Pocket)) {
    let host = Pocket::default();
    host.now_ms.set(100);
    host.held.replace(Some(Vec::new()));
    receive(&host, &plan(&[10], return_after_ms)).unwrap();
    end(&host);
    receive(&host, &plan(&[10], return_after_ms)).unwrap();
    let due_ms = host.now_ms.get();
    let told = host.held.take().unwrap();
    assert!((3..=6).contains(&told.len()), "{told:?}");
    // Each call goes into every place between the ones before it, which gives every order.
    let mut orders = vec![Vec::new()];
    for call in told {
        let longer = |order: &Vec<_>| -> Vec<Vec<_>> {
            let with = |at| [&order[..at], &[call][..], &order[at..]].concat();
            (0..=order.len()).map(with).collect()
        };
        orders = orders.iter().flat_map(longer).collect();
    }
    for order in orders {
        host.listed_ms.set(None);
        host.listed_version.set(0);
        for call in &order {
            host.deliver(*call);
        }
        let listed_ms = host.listed_ms.get();
        assert!(
            listed_ms.is_some_and(|listed_ms| listed_ms <= due_ms),
            "{listed_ms:?} after {order:?}"
        );
    }
    // An entry that came too late wakes the alert once more, and then goes away.
    answer(&host, Answer::Resolve).unwrap();
    host.now_ms.set(due_ms + 2_000_000);
    host.deliver((Some(due_ms), 1));
    now(wake(&host)).unwrap();
    assert_eq!(host.listed_ms.get(), None);
}

#[test]
fn an_open_alert_stays_on_the_list_when_calls_arrive_in_the_wrong_order() {
    // The run that takes the ended alert off the list is overtaken by the next round.
    told_in_any_order(None, |host| {
        answer(host, Answer::Resolve).unwrap();
        host.now_ms.set(200);
        now(wake(host)).unwrap();
        assert_eq!(host.held.borrow().as_ref().unwrap().last().unwrap().0, None);
    });
    // The time at which an acknowledged alert would come back is much later than that of the new round.
    told_in_any_order(Some(1_000_000), |host| {
        answer(host, Answer::Acknowledge).unwrap();
        answer(host, Answer::Resolve).unwrap();
    });
    // Deleted, so that nothing of the earlier round is known any more.
    told_in_any_order(None, |host| {
        answer(host, Answer::Resolve).unwrap();
        host.now_ms.set(200 + KEEP_MS);
        now(wake(host)).unwrap();
        assert_eq!(status(host), None);
        now(wake(host)).unwrap();
    });
}

/// The alarm is lost each time, and only the check each minute, which reads the list, is left (ENG-10).
#[test]
fn an_alert_whose_alarm_is_always_lost_still_reaches_everyone() {
    for changes in 0..40 {
        let host = Pocket::default();
        receive(&host, &plan(&[10, 10], None)).unwrap();
        host.changes_left.set(Some(changes));
        while let Some(due_ms) = host.listed_ms.get() {
            host.alarm_ms.set(None);
            host.now_ms.set(due_ms.max(host.now_ms.get()) + 60);
            if now(wake(&host)).is_err() {
                host.changes_left.set(None);
            }
        }
        let mut reached = steps(&host);
        reached.dedup();
        assert_eq!((reached, status(&host)), (vec![0, 1], Some(Status::Unanswered)));
        assert!(host.last_messages.get() >= 1);
    }
}

fn is_empty(host: &Pocket) -> bool {
    host.saved.borrow().is_none()
        && host.timers.borrow().is_empty()
        && host.history.borrow().is_empty()
        && host.last_message_until_ms.get().is_none()
        && host.alarm_ms.get().is_none()
        && host.listed_ms.get().is_none()
}

/// Each way to end, and a crash after each change on the way there and while it is deleted (KEEP-4).
#[test]
fn an_alert_that_ended_is_deleted_after_30_days_and_not_before() {
    for reply in [None, Some(Answer::Acknowledge), Some(Answer::Resolve)] {
        for changes in 0..30 {
            let host = Pocket::default();
            host.now_ms.set(1_000);
            receive(&host, &plan(&[10], None)).unwrap();
            run(&host, 1_005);
            host.changes_left.set(Some(changes));
            if let Some(reply) = reply {
                if answer(&host, reply).is_err() {
                    host.changes_left.set(None);
                    answer(&host, reply).unwrap();
                }
            }
            let ended_ms = if reply.is_some() { 1_005 } else { 1_010 };
            run(&host, ended_ms + KEEP_MS - 1);
            assert!(host.alert().is_some(), "{reply:?}, crash after {changes} changes");
            assert!(!host.history.borrow().is_empty());
            run(&host, ended_ms + KEEP_MS);
            assert!(is_empty(&host), "{reply:?}, crash after {changes} changes");
        }
        // Here the crash comes during the deletion itself.
        for changes in 0..3 {
            let host = Pocket::default();
            receive(&host, &plan(&[10], None)).unwrap();
            run(&host, 5);
            if let Some(reply) = reply {
                answer(&host, reply).unwrap();
            }
            run(&host, KEEP_MS);
            host.changes_left.set(Some(changes));
            run(&host, 2 * KEEP_MS);
            assert!(is_empty(&host), "{reply:?}, crash after {changes} changes");
        }
    }
}

#[test]
fn an_alert_that_still_has_something_to_do_is_never_deleted() {
    let host = Pocket::default();
    receive(&host, &plan(&[3 * KEEP_MS], None)).unwrap();
    run(&host, 2 * KEEP_MS);
    assert_eq!(status(&host), Some(Status::Open));

    let host = Pocket::default();
    receive(&host, &plan(&[10], Some(3 * KEEP_MS))).unwrap();
    run(&host, 5);
    answer(&host, Answer::Acknowledge).unwrap();
    run(&host, 2 * KEEP_MS);
    assert_eq!(status(&host), Some(Status::Acknowledged));
    // Not even when the timer that brings it back is lost.
    host.timers.take();
    now(wake(&host)).unwrap();
    assert_eq!(status(&host), Some(Status::Acknowledged));

    // Nothing ran for 30 days, and the last message still goes out before the alert is deleted.
    let host = Pocket::default();
    receive(&host, &plan(&[10], None)).unwrap();
    run(&host, 5);
    host.now_ms.set(10);
    let timer = Timer::Step(Place { round: 0, step: 0 });
    now(handle(&host, None, Event::Fired { timer, now_ms: 10 })).unwrap();
    host.now_ms.set(2 * KEEP_MS);
    now(wake(&host)).unwrap();
    assert_eq!((host.last_messages.get(), status(&host)), (1, None));
}

#[test]
fn an_alert_that_starts_again_is_not_deleted_at_the_old_time() {
    let host = Pocket::default();
    let long = plan(&[KEEP_MS], None);
    receive(&host, &long).unwrap();
    answer(&host, Answer::Resolve).unwrap();
    run(&host, KEEP_MS - 1);
    receive(&host, &long).unwrap();
    run(&host, KEEP_MS + 10);
    assert_eq!(status(&host), Some(Status::Open));
    answer(&host, Answer::Resolve).unwrap();
    run(&host, 2 * KEEP_MS + 9);
    assert_eq!(status(&host), Some(Status::Resolved), "the 30 days start again");
    run(&host, 2 * KEEP_MS + 10);
    assert!(is_empty(&host));
}

/// Its messages stay in the channel, and their buttons name the old round (TEL-2).
#[test]
fn a_button_of_a_deleted_alert_does_not_answer_a_new_one_with_the_same_key() {
    let host = Pocket::default();
    host.now_ms.set(1_000);
    receive(&host, &plan(&[10], None)).unwrap();
    let old = host.alert().unwrap().place;
    run(&host, 2 * KEEP_MS);
    assert!(is_empty(&host));
    receive(&host, &plan(&[10], None)).unwrap();
    let new = host.alert().unwrap();
    assert!(new.place.round > old.round);
    let now_ms = host.now_ms.get();
    let timer = Timer::Step(old);
    for reply in [Answer::Acknowledge, Answer::Resolve] {
        let (round, answer) = (old.round, reply);
        now(handle(&host, None, Event::Answered { round, answer, now_ms })).unwrap();
    }
    now(handle(&host, None, Event::Taken(old))).unwrap();
    now(handle(&host, None, Event::Fired { timer, now_ms })).unwrap();
    assert_eq!(host.alert(), Some(new));
}

/// The first try left a timer for a round that was never saved.
#[test]
fn a_repeated_request_after_a_crash_leaves_no_timer_behind() {
    for changes in 0..3 {
        let host = Pocket::default();
        host.now_ms.set(1_000);
        host.changes_left.set(Some(changes));
        assert_eq!(receive(&host, &plan(&[10], None)), Err(Crash));
        host.changes_left.set(None);
        host.now_ms.set(1_005);
        receive(&host, &plan(&[10], None)).unwrap();
        run(&host, 1_100);
        assert_eq!((steps(&host), status(&host)), (vec![0], Some(Status::Unanswered)));
        assert!(host.timers.borrow().is_empty());
    }
}

/// F-17: the usual wait must not make a step late that ends before it.
#[test]
fn after_a_failed_run_a_timer_that_is_due_sooner_still_fires_in_time() {
    let host = Pocket::default();
    receive(&host, &plan(&[10, RETRY_MS * 2], None)).unwrap();
    host.changes_left.set(Some(0));
    assert_eq!(now(wake(&host)), Err(Crash));
    assert_eq!(now(retry_at(&host)), 10);
    host.now_ms.set(10);
    assert_eq!(
        now(retry_at(&host)),
        10 + RETRY_MS,
        "a late timer isn't tried without a pause"
    );
    host.changes_left.set(None);
    // The first message goes out late, so its step gets its ten milliseconds again.
    now(wake(&host)).unwrap();
    host.now_ms.set(20);
    now(wake(&host)).unwrap();
    assert_eq!(steps(&host), [0, 1], "nothing went out while no change was possible");
    assert_eq!(now(retry_at(&host)), 20 + RETRY_MS, "nothing is due sooner");
}

/// FAIL-8: storage refuses every change for a while.
#[test]
fn an_alert_that_keeps_failing_is_tried_again_until_it_works() {
    let host = Pocket::default();
    receive(&host, &plan(&[10, RETRY_MS], None)).unwrap();
    run(&host, 5);
    host.now_ms.set(10);
    host.changes_left.set(Some(0));
    for tries in 1..=8 {
        assert_eq!(now(wake(&host)), Err(Crash));
        assert_eq!(now(retry_at(&host)), 10 + tries * RETRY_MS);
        host.now_ms.set(10 + tries * RETRY_MS);
    }
    assert_eq!((steps(&host), status(&host)), (vec![0], Some(Status::Open)));
    host.changes_left.set(None);
    now(wake(&host)).unwrap();
    assert_eq!(steps(&host), [0, 1]);
}

/// KEEP-8: the store takes a few changes more, and then refuses all of them for an hour, wherever that begins.
#[test]
fn while_the_store_refuses_no_message_is_repeated_and_nobody_is_skipped() {
    // With a refusal, the last person's message is one that is tried again.
    for refuses in [None, Some(2)] {
        'begins: for changes in 0..40 {
            let host = Pocket::default();
            host.refuses.borrow_mut().extend(refuses);
            receive(&host, &plan(&[60_000; 3], None)).unwrap();
            host.changes_left.set(Some(changes));
            loop {
                if host.listed_ms.get().is_none() {
                    continue 'begins; // Everything was done before the store refused.
                }
                host.now_ms.set(host.alarm_ms.take().unwrap().max(host.now_ms.get()));
                let Ok(next) = now(wake(&host)) else { break };
                host.alarm_ms.set(next.into_iter().chain(host.alarm_ms.get()).min());
            }
            host.refuses.take();
            let sent = |host: &Pocket| (host.messages.borrow().len(), host.last_messages.get());
            let before = sent(&host);
            for _ in 0..120 {
                host.now_ms.set(host.now_ms.get() + RETRY_MS);
                assert_eq!(now(wake(&host)), Err(Crash));
            }
            assert_eq!(sent(&host), before, "refused after {changes} changes, {refuses:?}");

            host.changes_left.set(None);
            host.alarm_ms.set(Some(host.now_ms.get()));
            run(&host, host.now_ms.get() + 60 * 60_000);
            let mut reached = steps(&host);
            reached.dedup();
            assert_eq!(
                (reached, status(&host)),
                (vec![0, 1, 2], Some(Status::Unanswered)),
                "refused after {changes} changes, {refuses:?}"
            );
            let taken = host.taken.borrow();
            let most = (0..3).map(|step| taken.iter().filter(|place| place.step == step).count());
            assert!(most.max() <= Some(2), "refused after {changes} changes, {refuses:?}");
            assert!((1..=2).contains(&host.last_messages.get()));
        }
    }
}

/// The sender is told that it failed, and the alert is there all the same. Sending it again joins it (FAIL-4).
#[test]
fn an_alert_that_only_the_list_refused_goes_on_and_is_not_started_twice() {
    let host = Pocket::default();
    host.changes_left.set(Some(3));
    assert_eq!(receive(&host, &plan(&[10], None)), Err(Crash));
    host.changes_left.set(None);
    run(&host, 5);
    assert_eq!((steps(&host), status(&host)), (vec![0], Some(Status::Open)));
    receive(&host, &plan(&[10], None)).unwrap();
    run(&host, 9);
    assert_eq!(steps(&host), [0]);
}

/// How many minutes after a used-up limit is reset the last of `count` alerts goes on, at worst. Each alarm has been
/// given up, so only the check each minute is left. Their steps ended `overdue_ms` before the reset.
fn minutes_late(count: usize, overdue_ms: u64) -> u64 {
    const MINUTE: u64 = 60_000;
    // The next check comes a whole minute later, half a minute later, or at once.
    let lateness = [1, MINUTE / 2, MINUTE].map(|after_a_check| {
        let reset_ms = 180 * MINUTE + after_a_check;
        let alerts: Vec<_> = (0..count).map(|_| Pocket::default()).collect();
        for host in &alerts {
            receive(host, &plan(&[reset_ms - overdue_ms, MINUTE], None)).unwrap();
            run(host, MINUTE);
            host.unreadable.set(true);
            host.changes_left.set(Some(0));
            host.now_ms.set(reset_ms - 1);
            for _ in 0..7 {
                assert_eq!(now(wake(host)), Err(Crash));
            }
            host.alarm_ms.set(None);
            host.unreadable.set(false);
            host.changes_left.set(None);
        }
        let waiting = || alerts.iter().filter(|host| steps(host) == [0]);
        let mut check_ms = reset_ms.next_multiple_of(MINUTE);
        loop {
            // The same rule as in `open_alerts.rs`: a minute late, the oldest first, and 40 at once.
            let mut late: Vec<_> = alerts
                .iter()
                .filter(|host| host.listed_ms.get().is_some_and(|due_ms| due_ms + MINUTE <= check_ms))
                .collect();
            late.sort_by_key(|host| host.listed_ms.get());
            for host in late.into_iter().take(40) {
                host.now_ms.set(check_ms);
                now(wake(host)).unwrap();
            }
            if waiting().count() == 0 {
                return check_ms - reset_ms;
            }
            check_ms += MINUTE;
        }
    });
    lateness.into_iter().max().unwrap().div_ceil(MINUTE)
}

/// KEEP-8 and SIM-4: two minutes, and one more for every 40 alerts that are late.
#[test]
fn after_a_used_up_limit_every_alert_goes_on_within_minutes() {
    let counts = [1, 40, 41, 100];
    assert_eq!(counts.map(|count| minutes_late(count, 60 * 60_000)), [1, 1, 2, 3]);
    assert_eq!(counts.map(|count| minutes_late(count, 0)), [2, 2, 3, 4]);
}

#[test]
fn an_alarm_is_never_set_to_the_time_that_is_running() {
    let now_ms = 100_000;
    assert_eq!(alarm_at(None, now_ms, now_ms), Some(now_ms + 1));
    assert_eq!(alarm_at(None, 5, now_ms), Some(now_ms + 1), "late work runs at once");
    assert_eq!(alarm_at(None, now_ms + 9, now_ms), Some(now_ms + 9));
    assert_eq!(
        alarm_at(Some(now_ms + 5), now_ms + 9, now_ms),
        None,
        "it wakes sooner already"
    );
    assert_eq!(alarm_at(Some(now_ms + 9), now_ms + 9, now_ms), None);
    assert_eq!(alarm_at(Some(now_ms + 9), now_ms + 5, now_ms), Some(now_ms + 5));
}

/// KEEP-8: otherwise a run would send a message without knowing that the store takes changes.
#[test]
fn a_run_that_changed_nothing_yet_sets_even_the_same_alarm_again() {
    let now_ms = 100_000;
    assert_eq!(first_alarm_at(Some(now_ms + 5), now_ms + 9, now_ms), Some(now_ms + 5));
    assert_eq!(first_alarm_at(Some(now_ms - 5), now_ms + 9, now_ms), Some(now_ms + 1));
    assert_eq!(first_alarm_at(Some(now_ms + 9), now_ms + 5, now_ms), Some(now_ms + 5));
    assert_eq!(first_alarm_at(None, now_ms + 9, now_ms), Some(now_ms + 9));
}

#[test]
fn an_alarm_that_is_a_minute_late_is_set_again() {
    let now_ms = 100_000;
    assert_eq!(alarm_at(Some(40_000), now_ms + 9, now_ms), None, "it may still come");
    assert_eq!(alarm_at(Some(39_999), now_ms + 9, now_ms), Some(now_ms + 1));
}

#[test]
fn a_run_that_shows_no_sign_of_life_for_half_a_minute_is_over() {
    assert!(busy(100_000, 100_000) && busy(100_000, 129_999));
    assert!(!busy(100_000, 130_000) && !busy(0, 130_000));
}

#[test]
fn an_ended_alert_is_kept_for_thirty_days() {
    assert_eq!(KEEP_MS, 2_592_000_000);
}
