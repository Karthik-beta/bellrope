// Several events at once in the object of one alert. engine.qnt says what one event does to the alert. This says
// what else can happen while the code waits. Each action is what runs between two waits, so nothing comes between
// its parts. The rules are Cloudflare's:
//
// 1. While storage is read or changed, no other event runs ("input gate").
//    https://developers.cloudflare.com/durable-objects/reference/glossary/
// 2. While the code waits for anything else, such as another object or Telegram, other events run.
//    https://developers.cloudflare.com/durable-objects/best-practices/rules-of-durable-objects/
// 3. storage.sync() isn't covered by rule 1. The documentation doesn't say so, but the runtime takes no lock for it.
//    https://github.com/cloudflare/workerd/blob/main/src/workerd/api/actor-state.c++ (DurableObjectStorage::sync)
// 4. Messages leave only once the changes before them are stored ("output gate", same glossary). So a crash that
//    loses a change also loses everything that followed from it, and is the same as a crash before the change.
// 5. An object has one alarm, and only one alarm handler runs at a time. Setting the alarm replaces the one that is
//    set. While the handler runs, none is set until someone sets one. A handler that fails or is stopped is repeated.
//    https://developers.cloudflare.com/durable-objects/api/alarms/
// 6. Calls to another object keep no order, because each has a stub of its own.
//    https://developers.cloudflare.com/durable-objects/api/stub/
//
// Clocks are left out: a timer may be due at any moment. So are the texts, the plan and the limit of messages in one run.
module overlap {
  /// The last contact of the plan, counted from 0. The plan doesn't repeat here, which engine.qnt covers.
  const LAST: int
  /// How often the key can start over.
  const MAX_ROUND: int
  /// Runs that send messages, and requests from senders and people, which can overlap.
  const RUNS: Set[int]
  const REQUESTS: Set[int]
  /// How many crashes, lost alarms and slow calls to other objects are tried.
  const MAX_FAULTS: int
  /// Whether an acknowledged alert can come back.
  const RETURNS: bool
  /// Repairs and rules that are taken away, to see whether the model notices (SIM-2). Empty in the real check.
  const WITHOUT: Set[str]

  type Place = (int, int)
  pure val NOWHERE: Place = (-1, -1)
  pure val BACK = LAST + 1
  pure val PEOPLE = 0.to(LAST)

  /// What is stored for the alert.
  type Saved = {
    status: str,
    round: int,
    step: int,
    sent: bool,
    refused: bool,
    returns: bool,
    timers: Set[Place],
    // How long the history is, and what it says about each step.
    lines: int,
    history: Set[(Place, str)],
    // Whether the last message to everyone is due, and who has it.
    lastDue: bool,
    told: Set[int],
    // Whether earlier messages still have to show an answer.
    answer: bool,
  }

  /// A run or a request, and what it waits for. `place` and `call` are what it remembers meanwhile.
  type Task = {
    at: str,
    place: Place,
    // Started by the alarm, and not by the check each minute.
    alarm: bool,
    // Whether it has asked for the list of people already. It asks once.
    known: bool,
    call: { on: bool, version: int },
    // When to wake again: "none", "later" for a timer, or "soon" for now or within 30 seconds.
    next: str,
  }

  type World = {
    saved: Saved,
    // The one alarm: "none", "later" or "soon".
    alarm: str,
    // Whether the last sign of life is less than 30 seconds old. Only in memory.
    alive: bool,
    runs: int -> Task,
    requests: int -> Task,
    // The entry in the list of open alerts, and calls to it whose caller is gone.
    list: { on: bool, version: int },
    lost: Set[{ on: bool, version: int }],
  }

  /// What really happened. The code can't see this, and only the promises use it.
  type Seen = {
    // The newest round that the key started. An acknowledged alert can also come back by itself.
    started: int,
    // The newest round that a sender was told is safe, and the newest that was deleted after it ended.
    accepted: int,
    deleted: int,
    taken: Place -> int,
    outcomes: Set[(Place, str)],
    crashes: int,
    slow: int,
    lostAlarm: bool,
    // Something was sent that should not have been.
    contactAfterAnswer: bool,
    lastAboutOpen: bool,
    // A request to resolve ended a round that began after it was sent.
    endedNewer: bool,
  }

  var world: World
  var seen: Seen

  pure val IDLE: Task =
    { at: "off", place: NOWHERE, alarm: false, known: false, call: { on: false, version: 0 }, next: "none" }

  pure def here(a: Saved): Place = (a.round, a.step)
  pure def unsent(a: Saved): bool = a.status == "open" and not(a.sent) and not(a.refused)
  pure def current(a: Saved, place: Place): bool = a.status == "open" and here(a) == place
  pure def needed(a: Saved): Set[Place] =
    if (a.status == "open") Set(here(a))
    else if (a.status == "acknowledged" and a.returns) Set((a.round, BACK))
    else Set()

  pure def sooner(one: str, other: str): str =
    if (one == "soon" or other == "soon") "soon" else if (one == "later" or other == "later") "later" else "none"

  pure def keepRun(w: World, id: int, task: Task): World = { ...w, runs: w.runs.set(id, task) }
  pure def keepRequest(w: World, id: int, task: Task): World = { ...w, requests: w.requests.set(id, task) }

  /// Adds a line to the history, in the same change as `a`.
  pure def line(a: Saved, place: Place, what: str): Saved =
    { ...a, lines: a.lines + 1, history: a.history.union(Set((place, what))) }

  /// Saves a change to the alert: first the alarm and the new timer, then the alert.
  pure def save(w: World, a: Saved, wake: str): World =
    { ...w, saved: { ...a, timers: a.timers.union(needed(a)) }, alarm: sooner(w.alarm, wake) }

  pure def opened(a: Saved, round: int): Saved = line(
    { ...a, status: "open", round: round, step: 0, sent: false, refused: false, returns: false,
      lastDue: if (WITHOUT.contains("a new round drops the last message")) a.lastDue else false },
    (round, 0), "opened")

  /// The alert after its step ran out of time or was refused.
  pure def advanced(a: Saved, what: str): Saved = {
    val ended = line(a, here(a), what)
    if (a.step == LAST) { ...ended, status: "unanswered", lastDue: true, told: Set() }
    else { ...ended, step: a.step + 1, sent: false, refused: false }
  }

  /// What the alert tells the list, and when it has something to do.
  pure def wakeAt(a: Saved): str =
    if (unsent(a)) "soon" else if (a.timers != Set() or a.lastDue) "later" else "none"
  pure def report(w: World, task: Task): Task =
    { ...task, at: "list", call: { on: wakeAt(w.saved) != "none", version: w.saved.lines }, next: wakeAt(w.saved) }

  /// The list gets a call. An older one can't take an alert off it (SIM-1).
  pure def listed(w: World, call: { on: bool, version: int }): World =
    if (call.version >= w.list.version or not(w.list.on) or WITHOUT.contains("the list knows which call is newer"))
      { ...w, list: if (call.on) call else { on: false, version: 0 } }
    else w

  /// A run gives a message to Telegram.
  pure def tells(w: World, id: int, task: Task): World = { ...keepRun(w, id, task), alive: true }

  /// `contact`: the list of people comes first, and then the message.
  pure def contact(w: World, id: int, place: Place): World = {
    val task = w.runs.get(id)
    if (task.known) tells(w, id, { ...task, at: "telegram", place: place })
    else keepRun(w, id, { ...task, at: "people", place: place })
  }

  /// The end of a run: earlier messages show the answer, then comes the last message, and then the list is told.
  pure def finish(w: World, id: int): World = {
    val task = w.runs.get(id)
    if (w.saved.answer) tells({ ...w, saved: { ...w.saved, answer: false } }, id, { ...task, at: "answers" })
    else lastMessages(w, id)
  }
  pure def lastMessages(w: World, id: int): World = {
    val task = w.runs.get(id)
    if (not(w.saved.lastDue)) keepRun(w, id, report(w, { ...IDLE, alarm: task.alarm }))
    else if (task.known) tellNext(w, id, 0, false)
    else keepRun(w, id, { ...task, at: "people", place: NOWHERE })
  }
  /// The last message goes to the next person who doesn't have it. After everyone, it is done or tried again later.
  pure def tellNext(w: World, id: int, from: int, givenUp: bool): World = {
    val task = w.runs.get(id)
    val over = not(w.saved.lastDue) and not(WITHOUT.contains("the alert is read again before a message"))
    val left = if (over) Set() else PEOPLE.filter(person => person >= from and not(w.saved.told.contains(person)))
    if (left != Set()) {
      val person = left.fold(LAST, (one, other) => if (one < other) one else other)
      tells(w, id, { ...task, at: "last", place: (w.saved.round, person) })
    } else {
      val done = givenUp or w.saved.told == PEOPLE
      val after = if (done) { ...w, saved: { ...w.saved, lastDue: false } } else w
      keepRun(after, id, report(after, { ...IDLE, alarm: task.alarm }))
    }
  }

  /// The main part of a run, until it waits again. `due` says which timers have run out by now: "none", those that
  /// the alert no longer needs, or all.
  pure def goOn(w: World, id: int, due: str): World = {
    val a = w.saved
    val task = w.runs.get(id)
    if (unsent(a)) contact(w, id, here(a))
    else {
      val left = if (due == "none") a.timers else a.timers.intersect(needed(a))
      val tidy = { ...a, timers: left }
      if (due == "all" and a.status == "open") {
        val after = advanced(tidy, if (a.sent) "timed out" else "missed")
        keepRun(save(w, after, if (after.status == "open") "soon" else "none"), id, { ...task, at: "sync", place: here(a) })
      } else if (due == "all" and needed(a) != Set() and a.round < MAX_ROUND)
        keepRun(save(w, opened(tidy, a.round + 1), "soon"), id, { ...task, at: "sync", place: (a.round, BACK) })
      else finish({ ...w, saved: tidy }, id)
    }
  }

  action init = all {
    world' = {
      saved: { status: "none", round: 0, step: 0, sent: false, refused: false, returns: false, timers: Set(),
        lines: 0, history: Set(), lastDue: false, told: Set(), answer: false },
      alarm: "none",
      alive: false,
      runs: RUNS.mapBy(_ => IDLE),
      requests: REQUESTS.mapBy(_ => IDLE),
      list: { on: false, version: 0 },
      lost: Set(),
    },
    seen' = {
      started: -1,
      accepted: -1,
      deleted: -1,
      taken: tuples(0.to(MAX_ROUND), PEOPLE).mapBy(_ => 0),
      outcomes: Set(),
      crashes: 0,
      slow: 0,
      lostAlarm: false,
      contactAfterAnswer: false,
      lastAboutOpen: false,
      endedNewer: false,
    },
  }

  pure val DUE = Set("none", "old", "all")
  pure def faults(s: Seen): int = s.crashes + s.slow + (if (s.lostAlarm) 1 else 0)

  /// Moves to `after`, and notes what a run just gave to Telegram.
  action becomes(after: World, s: Seen, id: int): bool = {
    val task = after.runs.get(id)
    val now = task != world.runs.get(id)
    all {
      world' = after,
      seen' = {
        ...s,
        contactAfterAnswer:
          s.contactAfterAnswer or (now and task.at == "telegram" and not(current(after.saved, task.place))),
        lastAboutOpen: s.lastAboutOpen or (now and task.at == "last" and after.saved.status != "unanswered"),
      },
    }
  }

  /// Which free one is taken makes no difference, so it is always the first.
  pure def isFree(tasks: int -> Task, id: int): bool =
    tasks.get(id).at == "off" and tasks.keys().forall(other => other < id implies tasks.get(other).at != "off")

  // --- Requests ---

  /// The senders wait for one request before they send another that could overtake it. Nothing makes them do that.
  def senderWaits(at: str): bool = or {
    WITHOUT.contains("senders wait for an answer"),
    REQUESTS.forall(other => world.requests.get(other).at != at),
  }

  /// A sender sends the key. For an alert that isn't open, the list of people is asked first.
  action receive = {
    nondet id = REQUESTS.oneOf()
    all {
      world.requests.isFree(id),
      senderWaits("resolving"),
      world' = keepRequest(world, id,
        if (world.saved.status == "open") report(world, { ...IDLE, place: here(world.saved) })
        else { ...IDLE, at: "people" }),
      seen' = seen,
    }
  }

  /// Someone in the plan is connected, so a new round starts, unless another request started one meanwhile.
  action start = {
    nondet id = REQUESTS.oneOf()
    val a = world.saved
    val round = if (a.status == "none") seen.deleted + 1 else a.round + 1
    all {
      world.requests.get(id).at == "people",
      if (a.status == "open") all {
        world' = keepRequest(world, id, report(world, { ...IDLE, place: here(a) })),
        seen' = seen,
      } else all {
        round <= MAX_ROUND,
        world' = keepRequest(save(world, opened(a, round), "soon"), id, { ...IDLE, at: "sync", place: (round, 0) }),
        seen' = { ...seen, started: round },
      },
    }
  }

  /// A person's button, or a sender's request to resolve. Before a press, the object asks for the list of people and
  /// reads the alert only afterwards. So that is the same as a press that comes later.
  action answer = {
    nondet id = REQUESTS.oneOf()
    nondet round = 0.to(MAX_ROUND).oneOf()
    nondet status = Set("acknowledged", "resolved").oneOf()
    nondet returns = Set(false, RETURNS).oneOf()
    all {
      world.requests.isFree(id),
      counts(world.saved, round, status),
      returns implies status == "acknowledged",
      world' = answered(world, id, status, returns),
      seen' = seen,
    }
  }
  pure def counts(a: Saved, round: int, status: str): bool =
    a.round == round and (a.status == "open" or (a.status == "acknowledged" and status == "resolved"))
  pure def answered(w: World, id: int, status: str, returns: bool): World = {
    val after = line({ ...w.saved, status: status, returns: returns, answer: true }, here(w.saved), status)
    keepRequest(save(w, after, "soon"), id, { ...IDLE, at: "sync" })
  }

  /// A sender's request to resolve is on its way. It names no round. `place` is what the sender means.
  action askToResolve = {
    nondet id = REQUESTS.oneOf()
    all {
      world.requests.isFree(id),
      seen.accepted >= 0,
      senderWaits("people"),
      world.saved.status == "open",
      world' = keepRequest(world, id, { ...IDLE, at: "resolving", place: here(world.saved) }),
      seen' = seen,
    }
  }
  action resolve = {
    nondet id = REQUESTS.oneOf()
    val a = world.saved
    val counted = counts(a, a.round, "resolved")
    all {
      world.requests.get(id).at == "resolving",
      world' = if (counted) answered(world, id, "resolved", false) else keepRequest(world, id, IDLE),
      seen' = { ...seen, endedNewer: seen.endedNewer or (counted and seen.started > world.requests.get(id).place._1) },
    }
  }

  /// The change is stored, and the list is told before the answer (KEEP-2).
  action requestSaved = {
    nondet id = REQUESTS.oneOf()
    all {
      world.requests.get(id).at == "sync",
      world' = keepRequest(world, id, report(world, world.requests.get(id))),
      seen' = seen,
    }
  }
  action requestDone = {
    nondet id = REQUESTS.oneOf()
    val task = world.requests.get(id)
    all {
      task.at == "list",
      world' = keepRequest(listed(world, task.call), id, IDLE),
      seen' = if (task.place._1 > seen.accepted) { ...seen, accepted: task.place._1 } else seen,
    }
  }

  // --- Runs ---

  /// The alarm goes off, or the check each minute wakes the alert. The check may come at any moment, which also
  /// covers an alarm that is repeated. If another run is alive, this one only looks again later.
  action wake = {
    nondet id = RUNS.oneOf()
    nondet alarm = Set(true, false).oneOf()
    nondet due = DUE.oneOf()
    nondet retries = Set(true, false).oneOf()
    val rung = if (alarm) { ...world, alarm: "none" } else world
    val begun = { ...keepRun(rung, id, { ...IDLE, alarm: alarm }), alive: true }
    val a = world.saved
    all {
      world.runs.isFree(id),
      alarm implies (world.alarm != "none" and RUNS.forall(other => not(world.runs.get(other).alarm))),
      a.status != "none",
      retries implies (a.status == "open" and a.refused and not(a.sent)),
      if (world.alive and not(WITHOUT.contains("one run sends at a time"))) all {
        world' = { ...rung, alarm: "soon" },
        seen' = seen,
      } else becomes(if (retries) contact(begun, id, here(a)) else goOn(begun, id, due), seen, id),
    }
  }

  /// The list of people arrives. The message goes out, unless the alert has moved on meanwhile.
  action peopleKnown = {
    nondet id = RUNS.oneOf()
    nondet due = DUE.oneOf()
    val task = { ...world.runs.get(id), known: true }
    val informed = keepRun(world, id, task)
    all {
      task.at == "people",
      becomes(
        if (task.place == NOWHERE) tellNext(informed, id, 0, false)
        else if (current(world.saved, task.place) or WITHOUT.contains("the alert is read again before a message"))
          contact(informed, id, task.place)
        else goOn(informed, id, due),
        seen, id),
    }
  }

  /// Telegram took the message of a step or refused it. If the alert has moved on, only the history changes.
  action telegramAnswers = {
    nondet id = RUNS.oneOf()
    nondet taken = Set(true, false).oneOf()
    nondet due = DUE.oneOf()
    val task = world.runs.get(id)
    val a = world.saved
    val place = task.place
    val what = if (taken) "taken" else "refused"
    val s = {
      ...seen,
      taken: if (taken) seen.taken.setBy(place, n => n + 1) else seen.taken,
      outcomes: if (a.status == "none") seen.outcomes else seen.outcomes.union(Set((place, what))),
    }
    val synced = { ...task, at: "sync", place: NOWHERE }
    all {
      task.at == "telegram",
      if (not(current(a, place)))
        val noted = if (WITHOUT.contains("a late result is noted") or a.status == "none") a else line(a, place, what)
        becomes(goOn({ ...world, saved: noted }, id, due), s, id)
      else if (taken and a.sent) becomes(goOn(world, id, due), s, id)
      else if (taken) becomes(keepRun(save(world, line({ ...a, sent: true }, place, what), "none"), id, synced), s, id)
      // Tried again while its step waits, and refused again. That is only in the log.
      else if (a.refused) becomes(goOn(world, id, due), s, id)
      else if (a.step == LAST)
        becomes(keepRun(save(world, line({ ...a, refused: true }, place, what), "none"), id, synced), s, id)
      else becomes(keepRun(save(world, advanced(a, what), "soon"), id, { ...synced, place: place }), s, id),
    }
  }

  /// A change is stored. The timer that it handled goes away, and the run goes on.
  action runSaved = {
    nondet id = RUNS.oneOf()
    nondet due = DUE.oneOf()
    val task = world.runs.get(id)
    val tidy = { ...world, saved: { ...world.saved, timers: world.saved.timers.exclude(Set(task.place)) } }
    all {
      task.at == "sync",
      becomes(goOn(tidy, id, due), seen, id),
    }
  }

  action answersShown = {
    nondet id = RUNS.oneOf()
    all {
      world.runs.get(id).at == "answers",
      becomes(lastMessages(world, id), seen, id),
    }
  }

  /// Telegram took the last message for one person or refused it. After an hour it is given up. In the code, two runs at
  /// once can overwrite each other's note of who has it. That only repeats it, which no promise here rules out.
  action lastAnswered = {
    nondet id = RUNS.oneOf()
    nondet taken = Set(true, false).oneOf()
    nondet givenUp = Set(true, false).oneOf()
    val person = world.runs.get(id).place._2
    val a = world.saved
    val after = if (taken) { ...world, saved: { ...a, told: a.told.union(Set(person)) } } else world
    all {
      world.runs.get(id).at == "last",
      becomes(tellNext(after, id, person + 1, givenUp), seen, id),
    }
  }

  /// The list has answered, and the run ends. An alert that ended 30 days ago is deleted.
  action runDone = {
    nondet id = RUNS.oneOf()
    nondet old = Set(true, false).oneOf()
    val task = world.runs.get(id)
    val a = world.saved
    val told = { ...keepRun(listed(world, task.call), id, IDLE), alive: false }
    val ended = a.status != "none" and a.status != "open" and not(a.returns)
    val deletes = old and ended and task.next == "none"
    val left = if (task.next != "none" and not(task.alarm) and WITHOUT.contains("the check keeps the alarm")) "none"
      else world.alarm
    all {
      task.at == "list",
      world' =
        if (deletes) {
          ...told,
          alarm: "none",
          saved: { ...a, status: "none", step: 0, sent: false, refused: false, timers: Set(), history: Set(),
            lastDue: false, told: Set(), answer: false },
        } else { ...told, alarm: sooner(left, task.next) },
      seen' = if (deletes) { ...seen, deleted: a.round, outcomes: Set() } else seen,
    }
  }

  // --- What goes wrong ---

  /// The object stops. Messages may have arrived, and calls to the list may still come.
  action crash = {
    val called = RUNS.map(id => world.runs.get(id)).union(REQUESTS.map(id => world.requests.get(id)))
      .filter(task => task.at == "list").map(task => task.call)
    nondet still = called.powerset().oneOf()
    all {
      faults(seen) < MAX_FAULTS,
      world' = {
        ...world,
        alive: false,
        alarm: if (RUNS.exists(id => world.runs.get(id).alarm)) "soon" else world.alarm,
        runs: RUNS.mapBy(_ => IDLE),
        requests: REQUESTS.mapBy(_ => IDLE),
        lost: world.lost.union(still),
      },
      seen' = { ...seen, crashes: seen.crashes + 1 },
    }
  }
  action lostCallArrives = {
    nondet call = world.lost.oneOf()
    all {
      world' = { ...listed(world, call), lost: world.lost.exclude(Set(call)) },
      seen' = seen,
    }
  }

  /// Cloudflare never runs the alarm.
  action loseAlarm = all {
    faults(seen) < MAX_FAULTS,
    world.alarm != "none",
    world' = { ...world, alarm: "none" },
    seen' = { ...seen, lostAlarm: true },
  }

  /// A run gives no sign of life for 30 seconds. Telegram gets 10 seconds for each message, so this happens only
  /// while a run waits for another object or for storage, which have no limit.
  action silent = {
    val telegram = RUNS.exists(id => Set("telegram", "answers", "last").contains(world.runs.get(id).at))
    all {
      world.alive,
      if (telegram) WITHOUT.contains("Telegram has 10 seconds") else faults(seen) < MAX_FAULTS,
      world' = { ...world, alive: false },
      seen' = if (telegram) seen else { ...seen, slow: seen.slow + 1 },
    }
  }

  action step = any {
    receive,
    start,
    answer,
    askToResolve,
    resolve,
    requestSaved,
    requestDone,
    wake,
    peopleKnown,
    telegramAnswers,
    runSaved,
    answersShown,
    lastAnswered,
    runDone,
    crash,
    lostCallArrives,
    loseAlarm,
    silent,
  }

  // --- Promises ---

  /// ENG-1: an accepted alert is never lost, and is deleted only after it ended.
  val acceptedIsSaved =
    seen.accepted > seen.deleted implies (world.saved.status != "none" and world.saved.round >= seen.accepted)

  /// ENG-2: whatever is still to happen has a timer.
  val waitingHasTimer = needed(world.saved).subseteq(world.saved.timers)

  /// ENG-2: and an alarm, unless a run is on its way or Cloudflare lost it. Work for now doesn't wait for a timer.
  val waitingHasAlarm = {
    val busy = RUNS.exists(id => world.runs.get(id).at != "off")
    (not(busy) and not(seen.lostAlarm)) implies all {
      (needed(world.saved) != Set() or world.saved.lastDue) implies world.alarm != "none",
      (unsent(world.saved) or world.saved.answer) implies world.alarm == "soon",
    }
  }

  /// ENG-3: a step starts only after the one before it ran out of time or was refused.
  val nobodyIsSkipped = {
    val a = world.saved
    val until = if (a.status == "unanswered") LAST + 1 else a.step
    0.to(LAST).forall(at => (a.status != "none" and at < until) implies
      Set("timed out", "missed", "refused").exists(what => a.history.contains(((a.round, at), what))))
  }

  /// ENG-4: after an answer, no message starts.
  val quietAfterAnswer = not(seen.contactAfterAnswer)

  /// ENG-5: only a crash, or a run that was silent for too long, gives someone the same message again.
  val repeatsNeedReason = seen.taken.keys().forall(place => seen.taken.get(place) <= 1 + seen.crashes + seen.slow)

  /// ENG-8: what Telegram said about each message is in the history.
  val historyIsWhole = seen.outcomes.subseteq(world.saved.history)

  /// ENG-10, SIM-1: an open alert that was accepted is on the list, so the check each minute finds it.
  val acceptedIsListed =
    (world.saved.status == "open" and world.saved.round == seen.accepted) implies world.list.on

  /// PLAN-5: "nobody answered" is only said about an alert that nobody answered.
  val lastMessageIsTrue = not(seen.lastAboutOpen)

  /// A request to resolve ends the alert that its sender meant.
  val resolveEndsItsRound = not(seen.endedNewer)

  val safe = all {
    acceptedIsSaved,
    waitingHasTimer,
    waitingHasAlarm,
    nobodyIsSkipped,
    quietAfterAnswer,
    repeatsNeedReason,
    historyIsWhole,
    acceptedIsListed,
    lastMessageIsTrue,
    resolveEndsItsRound,
  }
}

/// Small enough to visit every state: one round, in which two runs can overlap after a slow call.
module small {
  import overlap(
    LAST = 0, MAX_ROUND = 0, RUNS = Set(1, 2), REQUESTS = Set(1), MAX_FAULTS = 1, RETURNS = false, WITHOUT = Set()
  ).*
}

/// Also small enough: two rounds, in which the key can start again at any point of a run. Without faults.
module restarts {
  import overlap(
    LAST = 0, MAX_ROUND = 1, RUNS = Set(1), REQUESTS = Set(1), MAX_FAULTS = 0, RETURNS = false, WITHOUT = Set()
  ).*
}

/// Too large for that. It is checked with many random histories.
module large {
  import overlap(
    LAST = 1, MAX_ROUND = 2, RUNS = Set(1, 2, 3), REQUESTS = Set(1, 2), MAX_FAULTS = 2, RETURNS = true, WITHOUT = Set()
  ).*
}

// Each of these lacks one repair or rule. The random search must find what that breaks, so it would also have found the
// bug (SIM-2). PROOFS.md says which bugs it can't find.

/// #78: breaks repeatsNeedReason.
module withoutOneRun {
  import overlap(
    LAST = 1, MAX_ROUND = 1, RUNS = Set(1, 2), REQUESTS = Set(1, 2), MAX_FAULTS = 1, RETURNS = false,
    WITHOUT = Set("one run sends at a time")
  ).*
}

/// #78: breaks historyIsWhole.
module withoutNote {
  import overlap(
    LAST = 1, MAX_ROUND = 1, RUNS = Set(1, 2), REQUESTS = Set(1, 2), MAX_FAULTS = 1, RETURNS = false,
    WITHOUT = Set("a late result is noted")
  ).*
}

/// #78: breaks waitingHasAlarm.
module withoutKeptAlarm {
  import overlap(
    LAST = 1, MAX_ROUND = 1, RUNS = Set(1, 2), REQUESTS = Set(1, 2), MAX_FAULTS = 1, RETURNS = false,
    WITHOUT = Set("the check keeps the alarm")
  ).*
}

/// #73: breaks lastMessageIsTrue.
module withoutDrop {
  import overlap(
    LAST = 1, MAX_ROUND = 1, RUNS = Set(1, 2), REQUESTS = Set(1, 2), MAX_FAULTS = 1, RETURNS = false,
    WITHOUT = Set("a new round drops the last message")
  ).*
}

/// SIM-1: breaks acceptedIsListed.
module withoutVersion {
  import overlap(
    LAST = 1, MAX_ROUND = 1, RUNS = Set(1, 2), REQUESTS = Set(1, 2), MAX_FAULTS = 1, RETURNS = false,
    WITHOUT = Set("the list knows which call is newer")
  ).*
}

/// found with this model: breaks quietAfterAnswer.
module withoutSecondLook {
  import overlap(
    LAST = 1, MAX_ROUND = 1, RUNS = Set(1, 2), REQUESTS = Set(1, 2), MAX_FAULTS = 1, RETURNS = false,
    WITHOUT = Set("the alert is read again before a message")
  ).*
}

/// TEL-4: breaks repeatsNeedReason.
module withoutTelegramLimit {
  import overlap(
    LAST = 1, MAX_ROUND = 1, RUNS = Set(1, 2), REQUESTS = Set(1, 2), MAX_FAULTS = 1, RETURNS = false,
    WITHOUT = Set("Telegram has 10 seconds")
  ).*
}

/// a known gap, FAIL-11: breaks resolveEndsItsRound.
module withoutPatience {
  import overlap(
    LAST = 1, MAX_ROUND = 1, RUNS = Set(1, 2), REQUESTS = Set(1, 2), MAX_FAULTS = 1, RETURNS = false,
    WITHOUT = Set("senders wait for an answer")
  ).*
}
