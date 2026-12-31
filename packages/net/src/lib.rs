#![forbid(unsafe_code)]
#![expect(dead_code, reason = "the signers in src/auth will read these fields")]

mod auth;
mod body;
mod connect;
mod decode;
mod exchange;
mod h1;
mod h2;
mod headers;
mod http;
mod pool;
mod proxy;
mod run;
mod system;
mod tls;
mod url;
mod watch;
mod wire;

pub use crate::headers::{AddedHeader, AddedState, AddedValue, added_headers};
pub use crate::http::Http;
pub use crate::proxy::SystemProxies;
pub use crate::system::{Mac, System};
