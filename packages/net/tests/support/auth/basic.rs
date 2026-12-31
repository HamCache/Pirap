use super::{Received, Verdict, base64_bytes, same};

pub fn check(received: &Received, username: &str, password: &str) -> Verdict {
    let login = base64_bytes(received.login("Basic")?)?;
    let login = String::from_utf8_lossy(&login);
    let (sent_name, sent_password) = login.split_once(':').ok_or("no colon")?;
    same("username", sent_name, username)?;
    same("password", sent_password, password)
}
