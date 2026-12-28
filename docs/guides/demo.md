# See Bellrope work

One command runs three made-up alerts on your computer and prints what happens. It needs no account, no phone and no secret. Nothing is deployed, and no message goes to the real Telegram.

## Run it

You need Linux, or a container tool that can open the folder `.devcontainer/`. It has also run on Windows, where [the setup is less tried](install.md#what-you-need). Install [mise](https://mise.jdx.dev) and Git first, and get a copy of this repository. In its folder, run:

```sh
mise run setup
mise run demo
```

`mise run setup` installs every pinned tool of the project, also the ones that the demo doesn't use, so the first time takes a while.

The first demo builds Bellrope. On a laptop with four cores that took about a minute and a half. Then the stories take less than a minute. If the build takes longer than five minutes, the demo stops and says `The local runtime did not start`. Run it again: the build goes on from what is already done.

## What it shows

The plan is to contact Alex and wait 10 seconds, then to contact Sam and wait 10 seconds.

| Story | How it ends |
| --- | --- |
| Alex answers | Acknowledged. Sam is never contacted |
| Alex doesn't react | Sam is contacted, and resolves the alert |
| Nobody answers, and Bellrope is killed while it waits for Alex | It is started again and goes on with the saved alert. Both get a last message, and the alert is unanswered |

The last story looks like this. The seconds count from the start of the alert:

```text
Story 3 of 3: nobody answers, and Bellrope itself is killed

    0 s  A program reports: "The disk of the database is full". Bellrope saves the alert.
    0 s  Alex gets a message with two buttons, Acknowledge and Resolve.
    0 s  Bellrope is killed without a warning. Nothing of it runs any more.
    8 s  Bellrope is started again, and reads what it had saved.
   10 s  Alex hasn't answered within 10 seconds.
   10 s  Sam gets a message with two buttons, Acknowledge and Resolve.
   20 s  Sam hasn't answered within 10 seconds.
   20 s  Alex and Sam both get a last message: "Nobody answered". The alert ends.
```

If the restart takes longer than 10 seconds, Sam's turn comes that much later.

At the end, the demo compares each saved alert and each message with its story. It prints `All three stories ended as told`, or every difference. Its exit code is 0 only if there is none. It removes what it saved, also when you stop it with Ctrl+C.

## What is real, and what isn't

- **Real:** the Worker, its storage and its timers, in Cloudflare's own runtime on your computer. The times come from the saved history.
- **Pretend:** Alex, Sam, the alerts and Telegram. The demo presses the buttons itself, through a small program that answers like Telegram.
- **Built for tests:** this build has switches that make alerts with certain keys fail on purpose. The demo uses none of those keys. The build also repeats a refused last message sooner than the real one. Here none is refused.

## What it doesn't show

- That a message reaches a phone, or wakes anyone.
- That Bellrope works in Cloudflare's network. [The status](../status.md) says what was tried there.
- Useful waits. Ten seconds is the shortest that [a plan](plan.md) allows, and real plans wait for minutes.
- Every way to fail. [What the engine promises](../engine.md#promises) lists the promises, and [PROOFS.md](../../PROOFS.md) says what is proven and what is only tested.

CI runs the demo as part of the check `journey`.
