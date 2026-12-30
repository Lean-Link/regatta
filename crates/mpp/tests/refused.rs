//! Files that cannot be opened say why, in words that tell what to do. `testdata/mpp-other` was saved by
//! Microsoft Project.

use mpp::MppError;
use std::io::{Cursor, Write};

fn read(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/../../testdata/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}
fn refusal(bytes: &[u8]) -> MppError {
    match mpp::from_mpp(bytes) {
        Ok(_) => panic!("opened"),
        Err(e) => e,
    }
}

#[test]
fn a_plan_with_a_password_says_how_to_take_it_off() {
    let e = refusal(&read("mpp-other/opx-password.mpp"));
    assert!(matches!(e, MppError::Protected), "{e}");
    assert!(e.to_string().contains("password"));
}

/// A password that only guards against saving over the file does not stand in the way of reading it, nor
/// does it in Microsoft Project.
#[test]
fn a_plan_with_a_password_for_writing_opens() {
    let plan = mpp::from_mpp(&read("mpp-other/opx-write-password.mpp")).unwrap().project;
    assert_eq!((plan.tasks.len(), plan.tasks[0].name.as_str(), plan.tasks[0].duration.minutes), (1, "Dig", 960));
}

#[test]
fn a_plan_from_before_2010_says_so() {
    let e = refusal(&read("mpp-other/opx-2007.mpp"));
    assert!(matches!(e, MppError::TooOld), "{e}");
    assert!(e.to_string().contains("before 2010"));
}

#[test]
fn what_is_no_plan_says_so() {
    for bytes in [&b""[..], b"PK\x03\x04", b"<Project/>", &[0xd0, 0xcf]] {
        assert!(matches!(refusal(bytes), MppError::NotAnMpp));
    }
    // A compound file of another program, such as an old Word document.
    let mut other = cfb::CompoundFile::create(Cursor::new(vec![])).unwrap();
    other.create_stream("/WordDocument").unwrap().write_all(b"text").unwrap();
    let e = refusal(&other.into_inner().into_inner());
    assert!(matches!(e, MppError::Unknown), "{e}");
}

#[test]
fn a_file_cut_short_is_damaged() {
    let good = read("mpp/opx-house.mpp");
    let e = refusal(&good[..good.len() / 3]);
    assert!(matches!(e, MppError::Damaged(_)), "{e}");
    assert!(e.to_string().contains("damaged"));
}
