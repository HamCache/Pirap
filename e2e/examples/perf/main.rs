#![expect(
    clippy::unwrap_used,
    reason = "a measurement that cannot be made should stop the run"
)]

mod fixture;
mod rows;
mod sending;
#[path = "../../tests/support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::path::Path;

use fixture::Fixture;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match arguments[..] {
        ["make", folder] => Fixture::make(Path::new(folder)),
        ["measure", folder] => measure(&Fixture::at(Path::new(folder)), |_| true),
        ["measure", folder, only] => measure(&Fixture::at(Path::new(folder)), |id| id == only),
        [rows::HOLD, folder] => println!("{}", rows::memory_of_a_session(folder)),
        _ => {
            eprintln!("usage: perf make <folder> | perf measure <folder> [row]");
            std::process::exit(2);
        }
    }
}

fn measure(fixture: &Fixture, is_wanted: impl Fn(&str) -> bool) {
    let measured: BTreeMap<&str, Vec<f64>> = rows::ROWS
        .iter()
        .filter(|(id, _)| is_wanted(id))
        .map(|(id, measure)| {
            eprintln!("perf: measuring {id}");
            (*id, measure(fixture))
        })
        .collect();
    println!("{}", serde_json::to_string(&measured).unwrap());
}
