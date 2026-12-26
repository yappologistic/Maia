use super::*;

const NOW: i64 = 1_791_792_001;

#[test]
fn a_copy_is_named_after_its_day() {
    let day = time::format(NOW, "%Y-%m-%d");
    let named = |path: &str, at| copy_name(Path::new(path), at).into_string().unwrap();
    assert_eq!(
        named("/x/report.txt", Some(NOW)),
        format!("report (from {day}).txt")
    );
    assert_eq!(named("/x/Makefile", None), "Makefile (from a snapshot)");
    assert_eq!(named("/x/.profile", None), ".profile (from a snapshot)");
}

#[test]
fn what_only_an_administrator_can_read_is_said() {
    let mut found = Found::default();
    assert_eq!(found.locked_note(), None);
    found.lock(Keeper::Snapper);
    found.lock(Keeper::Snapper);
    let one = "Snapper's snapshots here can only be read by an administrator.";
    assert_eq!(found.empty_note(), one);
    found.lock(Keeper::Timeshift);
    let both = "The snapshots here can only be read by an administrator.";
    assert_eq!(found.locked_note().as_deref(), Some(both));
}
