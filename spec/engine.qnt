// The life of one alert, from docs/engine.md. An adapter carries out each change in this order: set the new
// timer, save the alert, remove the old timer. A crash can come between any two of these, and around each message.
// Clocks are left out: a timer may fire at any moment, which covers every early, late and repeated one.
module engine {
  /// The last contact of the plan. Steps and repeats are counted together, so 2 stands for three contacts.
  const LAST: int
  /// How often the same key can start over, and how many crashes are tried. Both only limit the search.
  const MAX_ROUND: int
  const MAX_CRASHES: int
  /// The place of the timer that brings an acknowledged alert back.
  pure val BACK = LAST + 1

  /// A place in the plan: which round, and which contact in it.
  type Place = (int, int)

  type Alert = {
    // none, open, acknowledged, resolved or unanswered.
    status: str,
    // Goes up each time the key starts over, so that old timers and buttons don't touch the new round.
    round: int,
    step: int,
    // Whether the channel took the message of this step.
    sent: bool,
    // Whether an acknowledged alert comes back if nobody resolves it.
    returns: bool,
  }

  /// What is saved, which timers wait, and which messages are on their way.
  var alert: Alert
  var timers: Set[Place]
  var sending: Set[Place]

  /// What really happened. The engine can't see this, and only the promises below use it.
  var seen: {
    accepted: bool,
    starts: Place -> int,
    delivered: Set[Place],
    failed: Set[Place],
    finished: Set[Place],
    startedLate: bool,
    crashes: int,
  }

  pure val PLACES = tuples(0.to(MAX_ROUND), 0.to(LAST))

  pure def here(a: Alert): Place = (a.round, a.step)

  pure def opened(round: int): Alert =
    { status: "open", round: round, step: 0, sent: false, returns: false }

  /// The alert after a step ran out of time or was refused.
  pure def advanced(a: Alert): Alert =
    if (a.step == LAST) { ...a, status: "unanswered" } else { ...a, step: a.step + 1, sent: false }

  /// The timers that an alert needs.
  pure def needed(a: Alert): Set[Place] =
    if (a.status == "open") Set(here(a))
    else if (a.status == "acknowledged" and a.returns) Set((a.round, BACK))
    else Set()

  action init = all {
    alert' = { status: "none", round: 0, step: 0, sent: false, returns: false },
    timers' = Set(),
    sending' = Set(),
    seen' = {
      accepted: false,
      starts: PLACES.mapBy(_ => 0),
      delivered: Set(),
      failed: Set(),
      finished: Set(),
      startedLate: false,
      crashes: 0,
    },
  }

  /// Carries out a change without a crash.
  action change(target: Alert, old: Set[Place]): bool = all {
    timers' = timers.exclude(old).union(needed(target)),
    alert' = target,
  }

  /// The program stops after the new timer is set, or after the alert is saved. Messages on their way are forgotten.
  action changeThenCrash(target: Alert): bool = all {
    seen.crashes < MAX_CRASHES,
    timers' = timers.union(needed(target)),
    any { alert' = alert, alert' = target },
    sending' = Set(),
  }

  pure def ended(a: Alert): bool = Set("acknowledged", "resolved", "unanswered").contains(a.status)

  /// The key arrives. An open alert takes it in, and nothing changes. Otherwise a new round starts.
  action receive = any {
    all {
      alert.status == "open",
      alert' = alert,
      timers' = timers,
      sending' = sending,
      seen' = { ...seen, accepted: true },
    },
    all {
      alert.status == "none" or (ended(alert) and alert.round < MAX_ROUND),
      val target = opened(if (alert.status == "none") 0 else alert.round + 1)
      any {
        all { change(target, Set()), sending' = sending, seen' = { ...seen, accepted: true } },
        all { changeThenCrash(target), seen' = { ...seen, crashes: seen.crashes + 1 } },
      },
    },
  }

  /// The engine starts to send the message of this step.
  action startSending = all {
    alert.status == "open",
    not(alert.sent),
    not(sending.contains(here(alert))),
    seen.starts.get(here(alert)) <= MAX_CRASHES,
    sending' = sending.union(Set(here(alert))),
    seen' = {
      ...seen,
      starts: seen.starts.setBy(here(alert), n => n + 1),
      startedLate: seen.startedLate or alert.status != "open",
    },
    alert' = alert,
    timers' = timers,
  }

  /// The channel took a message. By now the alert may have moved on or ended.
  action delivered = all {
    nondet place = sending.oneOf()
    all {
      sending' = sending.exclude(Set(place)),
      seen' = { ...seen, delivered: seen.delivered.union(Set(place)) },
      alert' = if (alert.status == "open" and place == here(alert)) { ...alert, sent: true } else alert,
    },
    timers' = timers,
  }

  /// The channel refused a message. The next step starts at once.
  action refused = all {
    nondet place = sending.oneOf()
    if (alert.status == "open" and place == here(alert)) all {
      change(advanced(alert), Set(place)),
      sending' = sending.exclude(Set(place)),
      seen' = {
        ...seen,
        failed: seen.failed.union(Set(place)),
        finished: seen.finished.union(Set(place)),
      },
    } else all {
      sending' = sending.exclude(Set(place)),
      alert' = alert,
      timers' = timers,
      seen' = seen,
    },
  }

  /// The program stops while messages are on their way. Each may have arrived or not.
  action crash = all {
    seen.crashes < MAX_CRASHES,
    nondet arrived = sending.powerset().oneOf()
    seen' = { ...seen, delivered: seen.delivered.union(arrived), crashes: seen.crashes + 1 },
    sending' = Set(),
    alert' = alert,
    timers' = timers,
  }

  /// A timer fires. One that belongs to another step or round is only removed.
  action fire = all {
    nondet place = timers.oneOf()
    if (alert.status == "open" and place == here(alert)) {
      // A step that ran out before its message was taken is saved as failed.
      val after = {
        ...seen,
        failed: if (alert.sent) seen.failed else seen.failed.union(Set(place)),
        finished: seen.finished.union(Set(place)),
      }
      any {
        all { change(advanced(alert), Set(place)), sending' = sending, seen' = after },
        // Nothing was saved, so the step isn't over.
        all {
          seen.crashes < MAX_CRASHES,
          timers' = timers.union(needed(advanced(alert))),
          alert' = alert,
          sending' = Set(),
          seen' = { ...seen, crashes: seen.crashes + 1 },
        },
        all {
          seen.crashes < MAX_CRASHES,
          timers' = timers.union(needed(advanced(alert))),
          alert' = advanced(alert),
          sending' = Set(),
          seen' = { ...after, crashes: seen.crashes + 1 },
        },
      }
    } else if (alert.status == "acknowledged" and alert.returns and place == (alert.round, BACK)) any {
      all { change(opened(alert.round + 1), Set(place)), sending' = sending, seen' = seen },
      all { changeThenCrash(opened(alert.round + 1)), seen' = { ...seen, crashes: seen.crashes + 1 } },
    } else all {
      timers' = timers.exclude(Set(place)),
      alert' = alert,
      sending' = sending,
      seen' = seen,
    },
  }

  /// A person answers with a button from some round, or the sender resolves the alert. An old button changes nothing.
  action answer = all {
    nondet round = 0.to(MAX_ROUND).oneOf()
    nondet status = Set("acknowledged", "resolved").oneOf()
    nondet returns = Set(true, false).oneOf()
    all {
      round == alert.round,
      alert.status == "open" or (alert.status == "acknowledged" and status == "resolved"),
      returns implies (status == "acknowledged" and alert.round < MAX_ROUND),
      val target = { ...alert, status: status, returns: returns }
      any {
        all { change(target, Set()), sending' = sending, seen' = seen },
        all { changeThenCrash(target), seen' = { ...seen, crashes: seen.crashes + 1 } },
      },
    },
  }

  action step = any {
    receive,
    startSending,
    delivered,
    refused,
    crash,
    fire,
    answer,
  }

  /// ENG-1: an accepted alert is never lost.
  val acceptedIsSaved = seen.accepted implies alert.status != "none"

  /// ENG-2: whatever is still to happen has a timer. Each such timer moves the alert on, so it always ends.
  val waitingHasTimer = needed(alert).subseteq(timers)
  val unansweredWasTried =
    alert.status == "unanswered" implies 0.to(LAST).forall(at => seen.finished.contains((alert.round, at)))

  /// ENG-3: a step starts only when the one before it ran out of time or was refused.
  val nobodyIsSkipped = PLACES.forall(place =>
    (seen.starts.get(place) > 0 and place._2 > 0) implies seen.finished.contains((place._1, place._2 - 1)))

  /// ENG-4: after an answer, no new contact starts. A message already on its way can still arrive.
  val quietAfterAnswer = not(seen.startedLate)

  /// ENG-5: a finished step has a message that arrived, or a saved failure.
  val noSilentMiss = seen.finished.forall(place => seen.delivered.contains(place) or seen.failed.contains(place))
  val sentIsTrue = (alert.status == "open" and alert.sent) implies seen.delivered.contains(here(alert))

  /// ENG-5 and ENG-7: only a crash makes a second message for the same step.
  val repeatsNeedCrash = PLACES.forall(place => seen.starts.get(place) <= 1 + seen.crashes)

  val safe = all {
    acceptedIsSaved,
    waitingHasTimer,
    unansweredWasTried,
    nobodyIsSkipped,
    quietAfterAnswer,
    noSilentMiss,
    sentIsTrue,
    repeatsNeedCrash,
  }
}

/// Small enough to visit every state.
module small {
  import engine(LAST = 1, MAX_ROUND = 1, MAX_CRASHES = 1).*
}

/// Too large for that. It is checked with many random histories.
module large {
  import engine(LAST = 2, MAX_ROUND = 1, MAX_CRASHES = 2).*
}

/// Without crashes, so each history has one outcome.
module examples {
  import engine(LAST = 1, MAX_ROUND = 1, MAX_CRASHES = 0).*

  /// Nobody answers: the first step runs out of time, and the second is refused.
  run unansweredTest = init
    .then(receive)
    .then(startSending)
    .then(delivered)
    .then(fire)
    .then(startSending)
    .then(refused)
    .expect(safe and alert.status == "unanswered" and timers == Set())
}
