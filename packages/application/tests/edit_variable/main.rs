#![cfg(feature = "testing")]

#[cfg(test)]
mod edits;
#[cfg(test)]
#[path = "../session/lab.rs"]
#[expect(dead_code, reason = "the tests of the session use the rest")]
mod lab;
