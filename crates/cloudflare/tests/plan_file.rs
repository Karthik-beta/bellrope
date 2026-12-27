//! A plan is read as it was written, and each rule refuses its broken example with the line and a reason (PLAN-1).

use bellrope_cloudflare::plan_file::{good_name, name_at, read, PlanFile};
use bellrope_core::engine::Plan;
use std::process::Command;

const EXAMPLE: &str = include_str!("../plan.example.txt");

fn good(text: &str) -> PlanFile {
    read(text).unwrap_or_else(|problems| panic!("{text:?} was refused: {problems:?}"))
}

/// The problems as a person sees them.
fn refused(text: &str) -> Vec<String> {
    let problems = read(text).expect_err(text);
    problems.iter().map(ToString::to_string).collect()
}

#[test]
fn the_example_is_written_out_for_every_repeat() {
    let file = good(EXAMPLE);
    let (alex, sam) = (300_000, 600_000);
    let expected = Plan {
        waits_ms: vec![alex, sam, alex, sam, alex, sam],
        steps_per_pass: 2,
        return_after_ms: Some(14_400_000),
    };
    assert_eq!(file.plan, expected);
    let names: Vec<_> = (0..6).map(|step| file.name(step)).collect();
    assert_eq!(names, ["alex", "sam", "alex", "sam", "alex", "sam"]);
}

#[test]
fn a_plan_without_options_runs_once_and_never_returns() {
    let file = good("\r\n  step\ton-call-2   10s # the shortest wait\r\nstep b 24h");
    assert_eq!(file.names, ["on-call-2", "b"]);
    let expected = Plan {
        waits_ms: vec![10_000, 86_400_000],
        steps_per_pass: 2,
        return_after_ms: None,
    };
    assert_eq!(file.plan, expected);
}

#[test]
fn one_run_can_be_written_out() {
    assert_eq!(good("step a 5m\nrepeat 1").plan, good("step a 5m").plan);
}

#[test]
fn the_largest_plan_is_accepted() {
    let file = good(&format!("{}repeat 3\n", "step alex 1m\n".repeat(40)));
    assert_eq!((file.plan.waits_ms.len(), file.plan.steps_per_pass), (120, 40));
    let long = format!("step alex 1m\n#{}", "x".repeat(5000 - 14));
    assert_eq!(long.len(), 5000);
    good(&long);
}

#[test]
fn every_rule_refuses_its_broken_example_with_the_line() {
    let step = "write a step as: step NAME WAIT, for example: step alex 5m";
    let name = "a name has only lower-case letters, digits and hyphens";
    let wait = "write a wait as a whole number and s, m or h, for example: 5m";
    let range = "a wait is at least 10s and at most 24h";
    let repeat = "write how many times the steps run in all, 1 to 3, for example: repeat 3";
    let back = "write when an acknowledged alert comes back as: return after WAIT, for example: return after 4h";
    let unknown = "a line starts with step, repeat or return after, in lower case";
    let examples = [
        ("alex 5m", unknown),
        ("Step alex 5m", unknown),
        ("step alex", step),
        ("step alex smith 5m", step),
        ("step Alex 5m", name),
        ("step al_ex 5m", name),
        ("step zoë 5m", name),
        ("step alex 5", wait),
        ("step alex 5d", wait),
        ("step alex m", wait),
        ("step alex +5m", wait),
        ("step alex 1.5h", wait),
        ("step alex 5é", wait),
        ("step alex 9s", range),
        ("step alex 0m", range),
        ("step alex 86401s", range),
        ("step alex 25h", range),
        ("step alex 99999999999999999999h", range),
        ("step alex 18446744073709551615h", range),
        ("repeat", repeat),
        ("repeat 0", repeat),
        ("repeat 4", repeat),
        ("repeat twice", repeat),
        ("repeat 2 3", repeat),
        ("return 4h", back),
        ("return after", back),
        ("return after 4h 5m", back),
        ("return after 4", wait),
        ("return after 25h", range),
    ];
    for (line, reason) in examples {
        let text = format!("# made up\nstep sam 5m\n\n{line}\n");
        assert_eq!(refused(&text), [format!("line 4: {reason}")], "{line}");
    }
}

#[test]
fn a_rule_about_the_whole_file_names_a_line_too() {
    for text in ["", "# nobody\n", "repeat 2\n"] {
        assert_eq!(
            refused(text),
            ["line 1: the plan has no step, so nobody would be contacted"]
        );
    }
    let twice = "step a 5m\nrepeat 2\nrepeat 2\nreturn after 1h\nreturn after 1h";
    assert_eq!(
        refused(twice),
        [
            "line 3: repeat is already given above",
            "line 5: return after is already given above"
        ]
    );
    // Only the first step too many is reported.
    assert_eq!(
        refused(&"step a 5m\n".repeat(42)),
        ["line 41: a plan has at most 40 steps"]
    );
    let long = format!("step a 5m\n#{}\n# the end", "x".repeat(5000 - 12));
    assert_eq!(refused(&long), ["line 3: the file is longer than 5000 bytes"]);
}

#[test]
fn every_problem_is_reported_at_once() {
    let text = "step Alex 5\nrepeat 9\nstep sam 5m\nstop";
    let lines: Vec<_> = refused(text).iter().map(|problem| problem[..6].to_owned()).collect();
    assert_eq!(lines, ["line 1", "line 1", "line 2", "line 4"]);
}

/// The names in a plan are private, and problems end up in the log.
#[test]
fn a_problem_never_repeats_the_file() {
    let text = "zebedee 5m\nstep Zebedee 5m\nstep a zebedee\nrepeat zebedee\nreturn zebedee";
    assert!(!refused(text).concat().to_lowercase().contains("zebedee"));
}

#[test]
fn the_check_before_a_deploy_fails_for_a_bad_file() {
    let check = |file: &str| {
        let run = Command::new(env!("CARGO_BIN_EXE_plan")).arg(file).output().expect(file);
        (run.status.success(), String::from_utf8_lossy(&run.stderr).into_owned())
    };
    assert_eq!(check("plan.example.txt"), (true, String::new()));
    let (accepted, problems) = check("Cargo.toml");
    assert!(!accepted);
    assert!(
        problems.starts_with("Cargo.toml, line 1: a line starts with"),
        "{problems}"
    );
    let (accepted, problems) = check("missing.txt");
    assert!(!accepted);
    assert!(problems.starts_with("missing.txt can't be read: "), "{problems}");
}

#[test]
fn a_step_of_a_saved_plan_has_a_name_unless_none_were_saved() {
    let names = ["alex", "sam"].map(String::from);
    let found = [0, 1, 2, 5].map(|step| name_at(&names, step));
    assert_eq!(found, [Some("alex"), Some("sam"), Some("alex"), Some("sam")]);
    assert_eq!(name_at(&[], 0), None);
}

#[test]
fn a_name_that_no_plan_can_have_is_not_good() {
    assert!(["a", "alex-2"].iter().all(|name| good_name(name)));
    assert!(["", "Alex", "al ex", "zoë"].iter().all(|name| !good_name(name)));
}
