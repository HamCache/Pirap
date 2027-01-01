#![forbid(unsafe_code)]

mod auth;
mod body;
mod callback;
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

pub use crate::callback::{CallbackWords, Callbacks};
pub use crate::headers::{AddedHeader, AddedState, AddedValue, added_headers};
pub use crate::http::Http;
pub use crate::proxy::SystemProxies;
pub use crate::system::{Mac, System, check_like_macos};
