// Try the client from the command line:
// cargo run -p estela-net --example fetch -- https://example.org

use std::env;

fn main() {
    let url = env::args().nth(1).expect("usage: fetch <url>");
    match estela_net::fetch(&url) {
        Ok(response) => {
            println!("{} — {} bytes", response.status, response.body.len());
            println!("{}", response.text());
        }
        Err(err) => {
            eprintln!("fetch failed: {err}");
            std::process::exit(1);
        }
    }
}
