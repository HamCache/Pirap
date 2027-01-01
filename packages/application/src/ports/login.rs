use pirap_domain::Address;

use super::StopSwitch;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CallbackError {
    #[error("the user stopped the login")]
    Stopped,
    #[error("another program uses the port {0}")]
    PortTaken(u16),
    #[error("waiting for the browser failed: {0}")]
    Failed(std::io::ErrorKind),
}

pub trait CallbackListener: Send + Sync {
    fn listen(
        &self,
        callback: &Address,
        state: &str,
    ) -> Result<Box<dyn WaitingCallback>, CallbackError>;
}

pub trait WaitingCallback: Send {
    fn wait(self: Box<Self>, stop: &StopSwitch) -> Result<Vec<(String, String)>, CallbackError>;
}

pub trait Randomness: Send + Sync {
    fn bytes(&self) -> [u8; 32];
}
