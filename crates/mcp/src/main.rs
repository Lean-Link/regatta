//! `regatta-mcp`: speaks the Model Context Protocol on standard input and output.

use regatta_mcp::Server;
use std::io::{BufRead, Write};

fn main() {
    if std::env::args().nth(1).is_some() {
        // Not the protocol: somebody is trying the program by hand.
        println!(
            "regatta-mcp {}\nAn MCP server for Regatta plans. It takes no arguments: an MCP client \
             starts it and talks to it over standard input and output.",
            env!("CARGO_PKG_VERSION")
        );
        return;
    }
    let mut server = Server::new(std::env::temp_dir().join("regatta-mcp"));
    let mut out = std::io::stdout().lock();
    // The client closing our input is how it says goodbye.
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if let Some(answer) = server.handle_line(&line) {
            if writeln!(out, "{answer}").and_then(|()| out.flush()).is_err() {
                break;
            }
        }
    }
}
