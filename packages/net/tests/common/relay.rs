use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;

use super::listen;

#[derive(Clone, Default)]
struct Switches {
    drops_what_the_client_says: Arc<AtomicBool>,
    drops_what_the_server_says: Arc<AtomicBool>,
    connections: Arc<AtomicUsize>,
}

pub struct Relay {
    pub address: SocketAddr,
    switches: Switches,
}

fn pass_on(mut from: TcpStream, mut to: TcpStream, is_dropped: impl Fn() -> bool) {
    let mut block = [0; 65536];
    while let Ok(read @ 1..) = from.read(&mut block) {
        if !is_dropped() && to.write_all(&block[..read]).is_err() {
            break;
        }
    }
    let _ = to.shutdown(Shutdown::Write);
}

impl Relay {
    pub fn to(server: impl Fn(usize) -> SocketAddr + Send + Sync + 'static) -> Self {
        let switches = Switches::default();
        let shared = switches.clone();
        let address = listen(move |client, index| {
            shared.connections.fetch_add(1, Ordering::SeqCst);
            let server = TcpStream::connect(server(index)).unwrap();
            let is_first = index == 0;
            let (from, to) = (client.try_clone().unwrap(), server.try_clone().unwrap());
            let is_dropped = Arc::clone(&shared.drops_what_the_client_says);
            thread::spawn(move || {
                pass_on(from, to, || is_first && is_dropped.load(Ordering::SeqCst));
            });
            let is_dropped = &shared.drops_what_the_server_says;
            pass_on(server, client, || {
                is_first && is_dropped.load(Ordering::SeqCst)
            });
        });
        Self { address, switches }
    }

    pub fn lose_what_the_client_says_on_the_first_connection(&self) {
        let switch = &self.switches.drops_what_the_client_says;
        switch.store(true, Ordering::SeqCst);
    }

    pub fn lose_everything_on_the_first_connection(&self) {
        self.lose_what_the_client_says_on_the_first_connection();
        let switch = &self.switches.drops_what_the_server_says;
        switch.store(true, Ordering::SeqCst);
    }

    pub fn connections(&self) -> usize {
        self.switches.connections.load(Ordering::SeqCst)
    }
}
