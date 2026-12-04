use super::*;

const TREE: &str = r#"
[[lane]]
name = "ui"
paths = ["crates/ui/"]

[[lane]]
name = "ui-web"
parent = "ui"
paths = ["crates/ui/web/"]

[[lane]]
name = "rest"
backlog = 4
"#;

fn refused(text: &str) -> String {
    match Topology::parse(text) {
        Err(TopologyError::Invalid(said)) => said,
        other => panic!("{text} should be refused, got {other:?}"),
    }
}

#[test]
fn a_file_of_lanes_reads_as_a_tree_under_the_target() {
    let topology = Topology::parse(TREE).unwrap().unwrap();
    let names: Vec<&str> = topology.leaves().map(|lane| lane.name.as_str()).collect();
    assert_eq!(names, ["ui-web", "rest"], "ui takes only its child's tips");
    assert_eq!(topology.depth("ui-web"), Some(2));
    assert_eq!(topology.depth("rest"), Some(1));
    let web = topology.get("ui-web").unwrap();
    assert_eq!(topology.parent_branch(web, "main"), "aura-lane/ui");
    let rest = topology.get("rest").unwrap();
    assert_eq!(topology.parent_branch(rest, "main"), "main");
    assert_eq!(rest.backlog(), 4);
    assert_eq!(web.backlog(), crate::tree::BACKLOG);
}

#[test]
fn no_lanes_named_is_no_lanes() {
    assert_eq!(Topology::parse("").unwrap(), None);
    assert!(matches!(
        Topology::parse("[[lane]]\nname = 3"),
        Err(TopologyError::Parse(_))
    ));
    assert!(matches!(
        Topology::parse("[[lane]]\nname = \"a\"\nwidth = 3"),
        Err(TopologyError::Parse(_))
    ));
}

#[test]
fn lanes_that_cant_be_branches_or_a_tree_are_refused() {
    assert!(refused("[[lane]]\nname = \"UI\"").contains("must be"));
    assert!(refused("[[lane]]\nname = \"-ui\"").contains("must be"));
    assert!(refused("[[lane]]\nname = \"a/b\"").contains("must be"));
    let twice = "[[lane]]\nname = \"a\"\n[[lane]]\nname = \"a\"";
    assert!(refused(twice).contains("two lanes"));
    assert!(refused("[[lane]]\nname = \"a\"\nparent = \"b\"").contains("no lane"));
    let looped = "[[lane]]\nname = \"a\"\nparent = \"b\"\n[[lane]]\nname = \"b\"\nparent = \"a\"";
    assert!(refused(looped).contains("own ancestor"));
    let mut deep = String::from("[[lane]]\nname = \"l0\"\n");
    for depth in 1..=MAX_DEPTH {
        deep.push_str(&format!(
            "[[lane]]\nname = \"l{depth}\"\nparent = \"l{}\"\n",
            depth - 1
        ));
    }
    assert!(refused(&deep).contains("more than"));
}
