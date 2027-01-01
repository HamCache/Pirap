#![expect(clippy::unwrap_used, reason = "a failed step of a test should stop it")]

mod common;

use std::io::Write;
use std::sync::mpsc;

use common::{LONGEST_WAIT, http, listen, order, read_request};
use pirap_application::ports::{Download, SendError, Sender as _, StopSwitch};

const MOST: u64 = 300_000;

#[test]
fn a_download_tells_what_arrived_and_ends_as_soon_as_it_is_too_much() {
    let (tell_sent, sent) = mpsc::channel();
    let address = listen(move |mut stream, _| {
        let request = read_request(&mut stream, &mut Vec::new(), 0).unwrap();
        let is_endless = format!("{request:?}").contains("endless");
        let head = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n";
        stream.write_all(head.as_bytes()).unwrap();
        let mut written = 0;
        while (is_endless || written < MOST) && stream.write_all(&[7; 1_000]).is_ok() {
            written += 1_000;
        }
        tell_sent.send(written).unwrap();
    });
    let (tell, told) = mpsc::channel();
    let download = || {
        let tell = tell.clone();
        Download::new(MOST, move |arrived| tell.send(arrived).unwrap())
    };
    let (http, stop) = (http(), StopSwitch::default());
    let fits = download();
    let whole = order("GET", format!("http://{address}/whole"));
    let answer = http.download(&whole, &fits, &stop).unwrap();
    assert_eq!((answer.body_size, fits.is_too_large()), (MOST, false));
    assert_eq!(sent.recv_timeout(LONGEST_WAIT), Ok(MOST));
    let arrived: Vec<u64> = told.try_iter().collect();
    assert!(arrived.len() > 1 && arrived.is_sorted(), "{arrived:?}");
    assert_eq!(arrived.last(), Some(&MOST));

    let too_large = download();
    let endless = order("GET", format!("http://{address}/endless"));
    let refused = http.download(&endless, &too_large, &stop);
    assert!(
        matches!(refused, Err(SendError::BadAnswer(_))),
        "{refused:?}"
    );
    assert!(too_large.is_too_large());
    sent.recv_timeout(LONGEST_WAIT).unwrap();
    assert!(told.try_iter().all(|arrived| arrived <= MOST));
}
