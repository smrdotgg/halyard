//! Halyard's engine: how it finds, signs in to and talks to a T3 Code server, and the live
//! model it keeps of what that server says. Nothing here draws anything.

pub mod api;
pub mod config;
pub mod conn;
pub mod json;
pub mod link;
pub mod store;
pub mod time;
pub mod tunnel;

/// A random version 4 UUID.
pub fn uuid() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("the system has a random source");
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}
