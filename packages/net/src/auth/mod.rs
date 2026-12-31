use pirap_application::ports::{Credentials, SendError};

use crate::wire::Unsigned;

pub struct Moment {
    pub unix_millis: i64,
    pub random: [u8; 32],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Done,
    SendAgain { on_the_same_connection: bool },
}

pub struct Signer {
    credentials: Credentials,
}

impl Signer {
    pub fn new(credentials: Credentials) -> Self {
        Self { credentials }
    }

    pub fn sign(&mut self, request: &mut Unsigned<'_>, moment: &Moment) -> Result<(), SendError> {
        let _ = (&self.credentials, request, moment);
        Ok(())
    }

    pub fn answer(&mut self, status: u16, headers: &[(String, String)]) -> Result<Next, SendError> {
        let _ = (status, headers);
        Ok(Next::Done)
    }
}
