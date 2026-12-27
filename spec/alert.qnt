// The journey of one fake alert. A crash can come before the alert is saved, and before its timer is removed.
// A crash between saving and answering is covered by crates/cloudflare/tests/simulation.rs.
// The Rust code replays these steps in crates/cloudflare/tests/model.rs.
module alert {
  /// Whether the sender was told that the alert is safe.
  var accepted: bool
  /// Whether the alert is stored, how often it was counted, and whether its timer was handled.
  var saved: bool
  var count: int
  var counted: bool
  /// Whether a timer is waiting.
  var timer: bool

  action init = all {
    accepted' = false,
    saved' = false,
    count' = 0,
    counted' = false,
    timer' = false,
  }

  /// The alert arrives and is saved. Arriving again changes nothing.
  action receive = all {
    accepted' = true,
    saved' = true,
    count' = count,
    counted' = counted,
    timer' = if (saved) timer else true,
  }

  /// The timer is set, and then the program stops before it saves the alert.
  action receiveThenCrash = all {
    not(saved),
    accepted' = accepted,
    saved' = saved,
    count' = count,
    counted' = counted,
    timer' = true,
  }

  /// The timer fires, and the alert is counted unless that was done before.
  action fire = all {
    timer,
    accepted' = accepted,
    saved' = saved,
    count' = if (saved and not(counted)) count + 1 else count,
    counted' = saved,
    timer' = false,
  }

  /// The timer fires, and the program stops before it removes the timer. The timer will repeat.
  action fireThenCrash = all {
    timer,
    accepted' = accepted,
    saved' = saved,
    count' = if (saved and not(counted)) count + 1 else count,
    counted' = saved,
    timer' = timer,
  }

  action step = any {
    receive,
    receiveThenCrash,
    fire,
    fireThenCrash,
  }

  /// An alert that was accepted is never lost.
  val acceptedIsSaved = accepted implies saved

  /// However often the timer repeats, the alert is counted once.
  val countedOnce = count == (if (counted) 1 else 0)

  /// An alert that is not counted yet always has a timer waiting.
  val waitingHasTimer = (saved and not(counted)) implies timer

  val safe = acceptedIsSaved and countedOnce and waitingHasTimer

  /// Every action at least once, including each crash and each repeat.
  run everyActionTest = init
    .then(receiveThenCrash)
    .then(fireThenCrash)
    .then(receive)
    .then(fireThenCrash)
    .then(receive)
    .then(fire)
    .expect(safe and count == 1 and not(timer))
}
