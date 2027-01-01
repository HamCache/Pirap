#![cfg(feature = "testing")]

#[cfg(test)]
mod carried;
#[cfg(test)]
mod deleting;
#[cfg(test)]
mod editing;
#[cfg(test)]
mod example;
#[cfg(test)]
mod following;
#[cfg(test)]
mod kept;
#[cfg(test)]
#[path = "../session/lab.rs"]
#[allow(dead_code, reason = "the tests of the session use the rest")]
mod lab;
#[cfg(test)]
mod left_secrets;
#[cfg(test)]
mod moving;
#[cfg(test)]
mod same_values;
#[cfg(test)]
mod shop;
#[cfg(test)]
mod showing;
#[cfg(test)]
mod typed_late;
#[cfg(test)]
mod undoing;
